use super::*;
use std::sync::atomic::AtomicBool;
use tokio::sync::oneshot;

struct Delayed {
    dispatched: oneshot::Sender<()>,
    wake: oneshot::Receiver<()>,
    created: oneshot::Sender<Admission>,
}

#[derive(Default)]
struct Proxy {
    machines: Mutex<HashMap<String, String>>,
    delay: Mutex<Option<Delayed>>,
    streams: AtomicU64,
    moves: AtomicU64,
    hint: AtomicBool,
    start_on_helper: AtomicBool,
}

impl Proxy {
    async fn bind(self: &Arc<Self>) -> String {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let proxy = self.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let proxy = proxy.clone();
                tokio::spawn(async move {
                    let service = service_fn(|req| proxy.route(req));
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(socket), service)
                        .with_upgrades()
                        .await;
                });
            }
        });
        addr.to_string()
    }

    // Deliberately ignore preferences to exercise the released client's
    // path too. Keep the original body and Authorization across every hop.
    async fn route(
        &self,
        mut req: hyper::Request<Incoming>,
    ) -> std::result::Result<Response<Full<Bytes>>, Infallible> {
        let upgrade = req.method() == hyper::Method::GET;
        let client_upgrade = hyper::upgrade::on(&mut req);
        let (head, body) = req.into_parts();
        let bytes = body.collect().await.unwrap().to_bytes();
        let mut headers = head.headers;
        let mut id = format!(
            "{:014}",
            if self.start_on_helper.load(Ordering::Relaxed) {
                12
            } else {
                10
            }
        );
        let (client, _) = connection("127.0.0.1:1").unwrap();
        for _ in 0..4 {
            let addr = self.machines.lock().unwrap()[&id].clone();
            let res = client
                .request(head.method.clone(), format!("http://{addr}{}", head.uri))
                .headers(headers.clone())
                .body(bytes.clone())
                .send()
                .await
                .unwrap();
            if let Some(replay) = res.headers().get("fly-replay") {
                let replay = replay.to_str().unwrap();
                let dest = rollout::field(res.headers(), "fly-replay", "instance").unwrap();
                if !self.machines.lock().unwrap().contains_key(dest) {
                    assert!(replay.contains("fallback=force_self"));
                    headers.insert("fly-replay-failed", replay.parse().unwrap());
                    continue;
                }
                if upgrade {
                    self.streams.fetch_add(1, Ordering::Relaxed);
                    self.hint.store(
                        headers
                            .get("fly-prefer-instance-id")
                            .is_some_and(|h| h == dest),
                        Ordering::Relaxed,
                    );
                } else if bytes.windows(6).any(|w| w == br#""play""#) {
                    self.moves.fetch_add(1, Ordering::Relaxed);
                }
                let state = rollout::field(res.headers(), "fly-replay", "state").unwrap_or("");
                headers.insert(
                    "fly-replay-src",
                    format!("instance={id};state={state}").parse().unwrap(),
                );
                let delayed = self.delay.lock().unwrap().take();
                if let Some(delay) = delayed {
                    let addr = self.machines.lock().unwrap()[dest].clone();
                    // Fly can finish a cold replay after its caller disconnects.
                    tokio::spawn(async move {
                        delay.dispatched.send(()).unwrap();
                        delay.wake.await.unwrap();
                        let res = client
                            .post(format!("http://{addr}{PATH}"))
                            .headers(headers)
                            .body(bytes)
                            .send()
                            .await
                            .unwrap();
                        assert_eq!(res.status(), Status::OK);
                        let admission =
                            serde_json::from_slice(&res.bytes().await.unwrap()).unwrap();
                        assert!(delay.created.send(admission).is_ok());
                    });
                    return std::future::pending().await;
                }
                id = dest.to_owned();
                continue;
            }
            let mut response = Response::builder().status(res.status());
            *response.headers_mut().unwrap() = res.headers().clone();
            if res.status() == Status::SWITCHING_PROTOCOLS {
                tokio::spawn(async move {
                    let mut incoming = TokioIo::new(client_upgrade.await.unwrap());
                    let mut outgoing = res.upgrade().await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut incoming, &mut outgoing).await;
                });
                return Ok(response.body(Full::new(Bytes::new())).unwrap());
            }
            return Ok(response
                .body(Full::new(res.bytes().await.unwrap()))
                .unwrap());
        }
        panic!("replay loop")
    }
}

async fn open(slot: i32, sessions: bool) -> Server {
    let mut s = Server::public_packs()
        .unwrap()
        .with_sessions(sessions)
        .with_release(slot, format!("{slot:014}"))
        .unwrap();
    s.gate = Gate::Fixture(players());
    s.release.as_mut().unwrap().share = 1;
    open_postgres(s.limits(3, 64, 16)).await.unwrap()
}

pub(super) async fn exercise(sql: impl Fn(&str) -> std::result::Result<String, String> + Sync) {
    sql("select game.prepare_release(i) from generate_series(10,13) i;
        update game.deployments set machine=lpad(slot::text,14,'0'),
        front=case when slot in (11,12) then 10 end,asleep=slot in (11,12) where slot>=10;
        set role tcggym_referee; set tcggym.slot='10'; select game.pulse(); select game.destination(null);
        reset role; select game.promote(2,10)").unwrap();
    let proxy = Arc::new(Proxy::default());
    let addr = proxy.bind().await;
    let start = |slot, addr| {
        proxy
            .machines
            .lock()
            .unwrap()
            .insert(format!("{slot:014}"), addr)
    };
    let front = open(10, false).await;
    let (a, at) = listen(&front, 0).await;
    start(10, a);
    let game = &front
        .catalogs
        .iter()
        .find(|c| !c.game.decks.is_empty())
        .unwrap()
        .game;
    let deck = || {
        Deck::Registered(
            game.decks
                .iter()
                .find(|d| d.format.as_deref() == room_format(game))
                .unwrap()
                .id
                .clone(),
        )
    };
    let enter = |who, code| Seat::enter_deck(&addr, game, deck(), code, None, Some(who));
    let host = enter("fixture-0", None).await.unwrap();
    assert!(front.rooms.lock().await.contains_key(host.code()));
    let recovered = enter("fixture-0", None).await.unwrap();
    assert_eq!(recovered.code(), host.code());
    assert!(host.status().await.is_err());
    let host = recovered;
    host.status().await.unwrap();
    // No machine is listening. Fly returns this request to the front.
    assert_eq!(enter("fixture-0", None).await.err().unwrap(), QUEUED);
    assert_eq!(
        sql("select retry_at>now() from game.deployments where slot=11").unwrap(),
        "t"
    );

    // One original create survives cold start. Its first pulse cannot go
    // back to sleep while the reservation is outstanding.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    start(12, listener.local_addr().unwrap().to_string());
    let wake = async {
        let start = Instant::now();
        loop {
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "no reservation for waking helper"
            );
            if sql("select count(*) from game.reservations where slot=12").unwrap() == "1" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut helper = open(12, false).await;
        helper.release.as_mut().unwrap().sleep = Duration::ZERO;
        assert!(helper.woke_empty().await);
        let task = tokio::spawn(helper.clone().listen(listener));
        (helper, task)
    };
    let (created, (helper, task)) = tokio::join!(enter("fixture-0", None), wake);
    let lost = created.unwrap();
    let seat = enter("fixture-0", None).await.unwrap();
    assert_eq!(lost.code(), seat.code());
    assert!(lost.status().await.is_err());
    assert!(helper.rooms.lock().await.contains_key(seat.code()));
    let _late = enter("fixture-1", Some(seat.code().into())).await.unwrap();
    seat.ready(seat.status().await.unwrap().generation)
        .await
        .unwrap();
    // A missed confirmation rotates the invitation away from the room ID.
    helper
        .rooms
        .lock()
        .await
        .get_mut(seat.code())
        .unwrap()
        .meta
        .ready_until = Some(0);
    helper.tick().await.unwrap();
    let invite = seat.status().await.unwrap().invite.unwrap();
    assert_ne!(invite, seat.code());
    let peer = enter("fixture-1", Some(invite)).await.unwrap();
    assert_eq!(peer.code(), seat.code());
    let g = seat.status().await.unwrap().generation;
    seat.ready(g).await.unwrap();
    peer.ready(g).await.unwrap();
    let update = seat.events().wait().await.unwrap();
    assert!(update.position.is_some());
    assert_eq!(proxy.streams.load(Ordering::Relaxed), 1);
    assert!(proxy.hint.load(Ordering::Relaxed));
    let p = seat.read().await.unwrap().unwrap();
    let actor = if p.observation.view.decision_maker == Some(0) {
        &seat
    } else {
        &peer
    };
    let p = actor.read().await.unwrap().unwrap();
    actor
        .choose(p.revision, p.observation.view.legal_choices[0])
        .await
        .unwrap();
    assert_eq!(proxy.moves.load(Ordering::Relaxed), 1);
    let before = wire(&seat).await;

    // The helper can serve a seat even with no front door.
    at.abort();
    let _ = at.await;
    let direct = seat.endpoint.clone();
    let helper_addr = proxy.machines.lock().unwrap()[&format!("{:014}", 12)].clone();
    let mut seat = seat;
    seat.endpoint = format!("http://{helper_addr}{PATH}");
    assert_eq!(before, wire(&seat).await);
    seat.endpoint = direct;
    let (a, at) = listen(&front, 0).await;
    start(10, a);

    // Lose the helper, including its connections. The same slot replays
    // its own log. A second writer cannot acquire that slot.
    assert!(sql("select game.promote(10,13)").is_err());
    task.abort();
    let _ = task.await;
    drop(helper);
    tokio::task::yield_now().await;
    let helper = open(12, false).await;
    assert!(!helper.woke_empty().await);
    assert!(!front.woke_empty().await);
    let (h, ht) = listen(&helper, 0).await;
    start(12, h);
    assert_eq!(before, wire(&seat).await);
    let third = enter("fixture-0", None).await.unwrap();
    third.status().await.unwrap();
    assert!(
        enter("fixture-0", None)
            .await
            .err()
            .unwrap()
            .contains("Too many")
    );
    sql("select game.hold(10,true)").unwrap();
    assert_eq!(enter("fixture-1", None).await.err().unwrap(), QUEUED);
    assert_eq!(before, wire(&seat).await);
    third.leave_lobby().await.unwrap();
    host.leave_lobby().await.unwrap();
    assert_eq!(enter("fixture-1", None).await.err().unwrap(), QUEUED);
    sql("update game.deployments set hold_until=now()-interval '1 second' where slot=10 or front=10").unwrap();
    enter("fixture-1", None)
        .await
        .unwrap()
        .leave_lobby()
        .await
        .unwrap();
    sql("select game.hold(10,true)").unwrap();
    let candidate = open(13, false).await;
    candidate.pulse().await.unwrap();
    sql("select game.promote(10,13); update game.deployments set draining_since=now()-interval '2 minutes' where slot=10 or front=10").unwrap();
    assert_eq!(
        sql("select count(*) from game.deployments where hold_until is not null").unwrap(),
        "0"
    );
    assert!(!front.pulse().await.unwrap());
    assert_eq!(
        sql("select phase from game.deployments where slot=12").unwrap(),
        "draining"
    );
    assert_eq!(before, wire(&seat).await);
    sql("select game.promote(13,10)").unwrap();
    assert_eq!(
        sql("select phase from game.deployments where slot=12").unwrap(),
        "helper"
    );
    // A heartbeat holds its helper's row while the front counts vacancies.
    std::thread::scope(|scope| {
        let beat = scope.spawn(|| {
            sql("set role tcggym_referee; set tcggym.slot='11'; select game.pulse();
                 select pg_sleep(0.8); select game.report(0,true,false)")
        });
        std::thread::sleep(Duration::from_millis(400));
        sql("set role tcggym_referee; set tcggym.slot='10';
             select game.reserve('race','race',null,130,0,0,true)")
        .unwrap();
        beat.join().unwrap().unwrap();
    });
    sql("delete from game.reservations").unwrap();
    // One refusal answers everyone behind it without asking the database.
    let mut busy = front.clone();
    busy.release.as_mut().unwrap().share = 0;
    let full = busy.release.as_ref().unwrap().full.clone();
    *full.lock().unwrap() = Some((Instant::now(), 0));
    let place = async |who| {
        let (rooms, mut to) = (HashMap::new(), rollout::Delivery::default());
        busy.place(&rooms, Some(who), false, None, true, &mut to)
            .await
    };
    assert_eq!(place("line").await, Err(Status::TOO_EARLY));
    *full.lock().unwrap() = None;
    assert_eq!(place("line").await, Err(Status::TEMPORARY_REDIRECT));
    // A second try with a live ticket is refused, but others still get in.
    assert_eq!(place("line").await, Err(Status::TOO_EARLY));
    assert!(full.lock().unwrap().is_none());
    assert_eq!(place("next").await, Err(Status::TEMPORARY_REDIRECT));
    // Someone already sent to a helper is never answered from memory.
    sql("delete from game.reservations").unwrap();
    *full.lock().unwrap() = Some((Instant::now(), 0));
    assert_eq!(place("line").await, Err(Status::TEMPORARY_REDIRECT));
    drop(busy);
    sql("delete from game.reservations; update game.deployments set retry_at=null,
         heartbeat=null,accepting=false,asleep=true where slot=11")
    .unwrap();
    seat.concede(seat.read().await.unwrap().unwrap().revision)
        .await
        .unwrap();
    // The front cached this game before it finished.
    assert!(peer.read().await.unwrap().unwrap().finished());
    let hint = |s: &Seat| {
        affinity::prefer(s.client.post(&s.endpoint), &s.endpoint, s.code())
            .build()
            .unwrap()
            .headers()
            .contains_key("fly-prefer-instance-id")
    };
    assert!(!hint(&seat));
    assert!(!hint(&peer));
    peer.status().await.unwrap();
    assert!(!hint(&peer));
    let keep = enter("fixture-2", None).await.unwrap();
    assert!(!helper.pulse().await.unwrap());
    let lost = seat.rematch(Some("fixture-0")).await.unwrap();
    assert!(seat.rematch(Some("fixture-1")).await.is_err());
    let a = seat.rematch(Some("fixture-0")).await.unwrap();
    assert_eq!(lost.code(), a.code());
    assert!(hint(&keep));
    keep.leave_lobby().await.unwrap();
    assert!(!hint(&keep));
    let lost = peer.rematch(Some("fixture-1")).await.unwrap();
    let b = peer.rematch(Some("fixture-1")).await.unwrap();
    assert_eq!(lost.code(), b.code());
    assert_eq!(a.code(), b.code());
    assert!(helper.rooms.lock().await.contains_key(a.code()));
    a.leave_lobby().await.unwrap();

    // Joining on a helper closes the front's invitation before its next
    // pulse. Neither a friend's join nor the creator's retry may revive it.
    let stale = enter("fixture-0", None).await.unwrap();
    let other = enter("fixture-1", None).await.unwrap();
    assert!(helper.rooms.lock().await.contains_key(other.code()));
    let joined = enter("fixture-0", Some(other.code().into())).await.unwrap();
    assert!(front.rooms.lock().await.contains_key(stale.code()));
    assert_eq!(
        enter("fixture-2", Some(stale.code().into()))
            .await
            .err()
            .unwrap(),
        NO_ROOM
    );
    let replacement = enter("fixture-0", None).await.unwrap();
    assert_ne!(replacement.code(), stale.code());
    assert!(!front.rooms.lock().await.contains_key(stale.code()));
    replacement.leave_lobby().await.unwrap();
    joined.leave_lobby().await.unwrap();
    other.leave_lobby().await.unwrap();

    // A request can land on the very helper that will ultimately own it.
    proxy.start_on_helper.store(true, Ordering::Relaxed);
    let occupied = enter("fixture-0", None).await.unwrap();
    let bounced = enter("fixture-1", None).await.unwrap();
    assert!(helper.rooms.lock().await.contains_key(bounced.code()));
    bounced.leave_lobby().await.unwrap();
    let program = Seat::enter_room(
        &addr,
        game,
        deck(),
        None,
        None,
        Some("fixture-2"),
        RoomOptions {
            has_program_seat: true,
            requested_program: Some("sample-4".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(front.rooms.lock().await.contains_key(program.code()));
    assert_eq!(
        Seat::program_invites(&addr, "fixture-3")
            .await
            .unwrap()
            .len(),
        1
    );
    occupied.leave_lobby().await.unwrap();
    proxy.start_on_helper.store(false, Ordering::Relaxed);
    // An absent head holds one vacancy, not a whole helper. A made-up
    // replay failure cannot enter the line or cool an unrelated machine.
    program.status().await.unwrap();
    let (client, url) = connection(&addr).unwrap();
    let bad = client
        .post(url)
        .bearer_auth("fixture-0")
        .header("Content-Type", "application/json")
        .header("fly-replay-failed", "instance=00000000000012")
        .body(
            serde_json::to_vec(&Request::Rematch {
                key: seat.admission.key.clone(),
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), FULL);
    assert_eq!(front.line.lock().unwrap().ahead("nobody", front.now()), 0);
    sql("select game.hold(10,true)").unwrap();
    assert_eq!(enter("fixture-2", None).await.err().unwrap(), QUEUED);
    assert_eq!(enter("fixture-1", None).await.err().unwrap(), QUEUED);
    sql("select game.hold(10,false)").unwrap();
    helper.pulse().await.unwrap();
    // The last refusal answers the line for one second.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let second = enter("fixture-1", None).await.unwrap();
    assert!(helper.rooms.lock().await.contains_key(second.code()));
    second.leave_lobby().await.unwrap();
    enter("fixture-2", None)
        .await
        .unwrap()
        .leave_lobby()
        .await
        .unwrap();

    // Fill two helpers between pulses. Confirm each key before requesting
    // another lobby from that account.
    let low = open(11, false).await;
    let (l, lt) = listen(&low, 0).await;
    start(11, l);
    assert!(!low.pulse().await.unwrap());
    assert!(!helper.pulse().await.unwrap());
    let mut lobbies = Vec::new();
    for who in ["fixture-0", "fixture-1"] {
        for _ in 0..3 {
            let lobby = enter(who, None).await.unwrap();
            lobby.status().await.unwrap();
            lobbies.push(lobby);
        }
    }
    for (i, lobby) in lobbies.iter().enumerate() {
        let expected = if i < 3 { &low } else { &helper };
        assert!(expected.rooms.lock().await.contains_key(lobby.code()));
    }
    assert_eq!(enter("fixture-2", None).await.err().unwrap(), QUEUED);
    for lobby in lobbies {
        lobby.leave_lobby().await.unwrap();
    }
    lt.abort();
    let _ = lt.await;
    drop(low);
    sql("update game.deployments set accepting=false,asleep=true,retry_at=now()+interval '55 seconds' where slot=11").unwrap();

    // Enable the shared session directory for a fresh pair of writers.
    let game = game.clone();
    at.abort();
    ht.abort();
    let _ = tokio::join!(at, ht);
    drop((front, helper, candidate));
    tokio::task::yield_now().await;
    let front = open(10, true).await;
    let helper = open(12, true).await;
    let (a, front_task) = listen(&front, 0).await;
    let (h, helper_task) = listen(&helper, 0).await;
    start(10, a);
    start(12, h);
    helper.pulse().await.unwrap();
    let deck = || {
        Deck::Registered(
            game.decks
                .iter()
                .find(|d| d.format.as_deref() == room_format(&game))
                .unwrap()
                .id
                .clone(),
        )
    };
    let session = |who, code| Seat::enter_session(&addr, &game, deck(), code, None, Some(who));
    // Free the front for a friend. The previous named invitation used its key.
    program.cancel_invite().await.unwrap();
    let friend = session("fixture-1", None).await.unwrap();
    let lost = session("fixture-0", None).await.unwrap();
    assert!(front.rooms.lock().await.contains_key(friend.code()));
    assert!(helper.rooms.lock().await.contains_key(lost.code()));
    let joined = session("fixture-0", Some(friend.code().into()))
        .await
        .unwrap();
    assert_eq!(joined.code(), friend.code());
    helper.pulse().await.unwrap();
    assert!(!helper.rooms.lock().await.contains_key(lost.code()));
    assert!(lost.status().await.is_err());
    let another = session("fixture-2", None).await.unwrap();
    // The creator never used the key, but already has an opponent.
    assert!(
        session("fixture-1", Some(another.code().into()))
            .await
            .err()
            .unwrap()
            .contains("open session")
    );
    assert_eq!(friend.status().await.unwrap().joined, [true, true]);
    friend.leave_lobby().await.unwrap();
    another.status().await.unwrap();
    let friend = session("fixture-1", None).await.unwrap();
    assert!(
        session("fixture-2", Some(friend.code().into()))
            .await
            .err()
            .unwrap()
            .contains("open session")
    );
    another.leave_lobby().await.unwrap();
    friend.leave_lobby().await.unwrap();

    // Registered programs may open independent, identical invitations.
    let create = || {
        Seat::enter_room(
            &addr,
            &game,
            deck(),
            None,
            Some(Program {
                program_name: "example".into(),
                level: "one".into(),
            }),
            Some("fixture-3"),
            RoomOptions::default(),
        )
    };
    let first = create().await.unwrap();
    let second = create().await.unwrap();
    assert_ne!(first.code(), second.code());
    first.status().await.unwrap();
    second.status().await.unwrap();

    // Cancel the HTTP call before the proxy delivers it to the helper.
    let (dispatched, started) = oneshot::channel();
    let (wake, asleep) = oneshot::channel();
    let (created, result) = oneshot::channel();
    *proxy.delay.lock().unwrap() = Some(Delayed {
        dispatched,
        wake: asleep,
        created,
    });
    tokio::select! {
        _=session("fixture-0",None)=>panic!("caller returned before commit"),
        sent=started=>sent.unwrap(),
    }
    wake.send(()).unwrap();
    let orphan = result.await.unwrap().key.code;
    assert!(helper.rooms.lock().await.contains_key(&orphan));
    let other = session("fixture-1", None).await.unwrap();
    assert_ne!(other.code(), orphan);
    other.leave_lobby().await.unwrap();
    let recovered = session("fixture-0", None).await.unwrap();
    assert_eq!(recovered.code(), orphan);
    let s = Seat::enter_session(
        &addr,
        &game,
        deck(),
        None,
        Some("New_name".into()),
        Some("fixture-0"),
    )
    .await
    .unwrap();
    assert_ne!(s.code(), orphan);
    assert_eq!(sql("select count(*) from game.matches where slot=12 and session_id is not null and abandoned_at is null").unwrap(),"1");
    s.session_read(&addr).await.unwrap();
    assert!(
        session("fixture-0", None)
            .await
            .err()
            .unwrap()
            .contains("open session")
    );
    let t = session("fixture-1", Some(s.code().into())).await.unwrap();
    assert!(helper.rooms.lock().await.contains_key(s.code()));
    let g = s.status().await.unwrap().generation;
    s.ready(g).await.unwrap();
    t.ready(g).await.unwrap();
    s.concede(0).await.unwrap();
    let setup = s.session_read(&addr).await.unwrap().setup;
    s.session_act(
        &addr,
        SessionAction::Offer {
            setup: setup.clone(),
            deck: deck(),
            program_deck: None,
            share_record: false,
        },
        Some("fixture-0"),
    )
    .await
    .unwrap();
    let offer = t.session_read(&addr).await.unwrap().offer.unwrap();
    t.session_act(
        &addr,
        SessionAction::Accept {
            offer: offer.id,
            deck: deck(),
        },
        Some("fixture-1"),
    )
    .await
    .unwrap();
    let next = s.session_read(&addr).await.unwrap().next.unwrap();
    let s = s
        .session_next(&addr, &next, setup.manifest, Some("fixture-0"))
        .await
        .unwrap();
    assert!(s.status().await.unwrap().started);
    assert!(helper.rooms.lock().await.contains_key(&next));
    s.concede(0).await.unwrap();
    let mut idle = helper.clone();
    idle.release.as_mut().unwrap().sleep = Duration::ZERO;
    assert!(idle.pulse().await.unwrap());
    assert_eq!(
        sql("select asleep and not accepting from game.deployments where slot=12").unwrap(),
        "t"
    );
    assert_eq!(sql("select count(*) from game.summaries where match_id in (select id from game.matches where slot=12)").unwrap(),"3");

    front_task.abort();
    helper_task.abort();
    let _ = tokio::join!(front_task, helper_task);
    drop((helper, idle));
    tokio::task::yield_now().await;
    cold_burst(front, &game, deck(), sql).await;
}

async fn cold_burst(
    mut front: Server,
    game: &Game,
    deck: Deck,
    sql: impl Fn(&str) -> std::result::Result<String, String>,
) {
    let people = sql("insert into auth.users(id) select md5('burst-'||n)::uuid from generate_series(1,201) n;
        select public_id from public.accounts where user_id in (select md5('burst-'||n)::uuid from generate_series(1,201) n)").unwrap();
    let hosted = |mut server: Server| {
        server.gate = Gate::Fixture(people.lines().map(str::to_owned).collect());
        server.hosted = true;
        server.limits(70, 512, 160)
    };
    front.release.as_mut().unwrap().share = 0;
    let front = hosted(front);
    sql("select game.prepare_release(14);
         update game.deployments set machine=lpad(slot::text,14,'0'),phase='helper',front=10,
         asleep=true,heartbeat=null,retry_at=null where slot in (11,12,14)")
    .unwrap();
    let mut helpers = HashMap::new();
    for slot in [11, 12, 14] {
        helpers.insert(format!("{slot:014}"), hosted(open(slot, true).await));
    }
    // Exercise the real request handler without 600 loopback connections.
    let body = Bytes::from(
        json(&Request::Enter {
            rewind: false,
            rewind_limit: None,
            app_version: None,
            requested_program: None,
            has_program_seat: false,
            post_game_reveal: None,
            manifest: Manifest::new(game),
            deck,
            program: None,
            code: None,
        })
        .unwrap(),
    );
    let request = |i| {
        hyper::Request::post(PATH)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer fixture-{i}"))
            .body(Full::new(body.clone()))
            .unwrap()
    };
    let dispatch = async |i| {
        let mut route = rollout::Delivery::default();
        match front.receive(request(i), &mut route).await {
            Err(Status::TEMPORARY_REDIRECT) => Ok(route.replay.unwrap()),
            other => Err(other.unwrap_err()),
        }
    };
    let deliver = async |(i, replay): (usize, String)| {
        let mut req = request(i);
        req.headers_mut()
            .insert("fly-replay-src", replay.parse().unwrap());
        let dest = rollout::field(req.headers(), "fly-replay-src", "instance").unwrap();
        helpers[dest]
            .receive(req, &mut rollout::Delivery::default())
            .await
    };
    use futures_util::future::join_all;
    let tickets = join_all((0..200).map(|i| dispatch(i))).await;
    assert_eq!(
        sql("select count(distinct slot) from game.reservations").unwrap(),
        "3"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    for helper in helpers.values() {
        helper.pulse().await.unwrap();
    }
    let burst = tickets
        .into_iter()
        .enumerate()
        .map(|(i, ticket)| deliver((i, ticket.unwrap())));
    for reply in join_all(burst).await {
        serde_json::from_slice::<Admission>(&reply.unwrap()).unwrap();
    }
    assert_eq!(sql("select count(*) from game.matches where slot in (11,12,14) and abandoned_at is null and finished_at is null").unwrap(), "200");
    let ticket = dispatch(200).await.unwrap();
    let held: Vec<_> = helpers
        .values()
        .map(|s| s.auth_slots.try_acquire_many(24).unwrap())
        .collect();
    assert_eq!(deliver((200, ticket)).await, Err(Status::TOO_EARLY));
    assert_eq!(sql("select count(*) from game.reservations").unwrap(), "0");
    drop(held);
    let held = front.auth_slots.try_acquire_many(24).unwrap();
    assert_eq!(dispatch(200).await, Err(FULL));
    assert_eq!(front.line.lock().unwrap().ahead("nobody", front.now()), 0);
    // Other signed requests also wait briefly for a slot.
    let mut history = request(200);
    *history.body_mut() = Full::new(Bytes::from(
        json(&Request::History { before: None }).unwrap(),
    ));
    let mut route = rollout::Delivery::default();
    let (response, ()) = tokio::join!(front.receive(history, &mut route), async {
        tokio::task::yield_now().await;
        drop(held);
    });
    response.unwrap();
    let ticket = dispatch(200).await.unwrap();
    assert_eq!(deliver((999, ticket)).await, Err(Status::UNAUTHORIZED));
    assert_eq!(sql("select count(*) from game.reservations").unwrap(), "0");
    deliver((200, dispatch(200).await.unwrap())).await.unwrap();
}
