use super::*;
use crate::record::CUSTOM_IDS;
use tokio::task::JoinHandle;

#[test]
fn invite_status_only_accepts_known_states_and_positive_positions() {
    let parse = |status| {
        serde_json::from_value::<Request>(serde_json::json!({
            "action": "set_invite_status", "code": "ABCDEFGHJKLM", "status": status
        }))
    };
    use serde_json::json;
    let clean = parse(json!({"state":"queued","message":"Hello\nworld","action":{"label":"Go\tthere","url":"https://example.com/"}})).unwrap();
    let clean = serde_json::to_value(clean).unwrap();
    assert_eq!(clean["status"]["message"], "Helloworld");
    assert_eq!(clean["status"]["action"]["label"], "Gothere");
    for value in [
        json!({"state":"queued","message":"Waiting for a seat."}),
        json!({"state":"queued","position":1,"message":"Waiting for a seat."}),
        json!({"state":"declined","reason":"not_invited","message":"Invitation needed."}),
        json!({"state":"declined","reason":"daily_limit","message":"Daily limit reached."}),
        json!({"state":"declined","reason":"at_capacity","message":"No tables free."}),
        json!({"state":"declined","reason":"unavailable"}),
        json!({"state":"declined","reason":"unsupported","message":"This format is not supported."}),
        json!({"state":"declined","reason":"update_required","message":"Update your game."}),
        json!({"state":"declined","reason":"update_required","message":"Update your cards.","component":"card_list"}),
    ] {
        assert!(parse(value).is_ok());
    }
    for value in [
        json!({"state":"queued"}),
        json!({"state":"queued","message":"  "}),
        json!({"state":"declined","reason":"not_invited"}),
        json!({"state":"declined","reason":"daily_limit"}),
        json!({"state":"declined","reason":"at_capacity"}),
        json!({"state":"declined","reason":"update_required"}),
        json!({"state":"declined","reason":"unsupported"}),
        json!({"state":"declined","reason":"daily_limit","component":"app","message":"Limit."}),
        json!({"state":"queued","message":"Wait","position":0}),
        json!({"state":"queued","message":"Wait","position":-1}),
        json!({"state":"queued","message":"Wait","position":1.5}),
        json!({"state":"queued","message":"x".repeat(201)}),
        json!({"state":"queued","message":"Wait","action":{"label":"x".repeat(31),"url":"https://example.com/"}}),
        json!({"state":"declined","message":"Closed","reason":"daily_limit","action":{"label":"Open","url":"http://example.com/"}}),
        json!({"state":"declined","message":"Closed","reason":"other"}),
        json!({"state":"declined","message":"Closed","reason":"update_required","component":"https://example.com/"}),
        json!({"state":"declined"}),
        json!({"state":"declined","message":"Closed","reason":"not_invited","url":"https://example.com/"}),
        json!({"state":"declined","message":"Closed","reason":"at_capacity","position":2}),
    ] {
        assert!(parse(value).is_err());
    }
}

pub(super) async fn listen(
    server: &Server,
    port: u16,
) -> (String, JoinHandle<std::io::Result<()>>) {
    *server.budget.lock().unwrap() = Budget {
        start: Instant::now(),
        left: 20000,
        limit: 20000,
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    (addr, tokio::spawn(server.clone().listen(listener)))
}

async fn pair(address: &str, pack: &Game, decks: [&str; 2]) -> [Seat; 2] {
    let host = Seat::enter(address, pack, decks[0].into(), None)
        .await
        .unwrap();
    assert!(host.read().await.unwrap().is_none());
    let guest = Seat::enter(address, pack, decks[1].into(), Some(host.code().into()))
        .await
        .unwrap();
    assert!(host.admission.key.token != guest.admission.key.token);
    let g = host.status().await.unwrap().generation;
    host.ready(g).await.unwrap();
    guest.ready(g).await.unwrap();
    [host, guest]
}

#[tokio::test]
async fn websocket_room_events_authenticate_and_wake_on_guest_join() {
    use futures_util::{SinkExt, StreamExt};
    use tokio::{net::TcpStream, time::timeout};
    use tokio_tungstenite::{
        client_async,
        tungstenite::{Message, client::IntoClientRequest},
    };
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let host = Seat::enter(&addr, game, "test-red".into(), None)
        .await
        .unwrap();
    let request = || {
        let mut request = format!("ws://{addr}/rooms/v2/events")
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert("x-tcggym-room", host.code().parse().unwrap());
        request
    };
    let mut browser = request();
    browser
        .headers_mut()
        .insert("origin", "https://example.invalid".parse().unwrap());
    assert!(
        client_async(browser, TcpStream::connect(&addr).await.unwrap())
            .await
            .is_err()
    );
    let (mut socket, _) = client_async(request(), TcpStream::connect(&addr).await.unwrap())
        .await
        .unwrap();
    socket
        .send(Message::Text(
            serde_json::to_string(&host.admission.key).unwrap().into(),
        ))
        .await
        .unwrap();
    let read_frame = |m: Message| {
        serde_json::from_str::<crate::events::SeatUpdate>(m.to_text().unwrap()).unwrap()
    };
    let first = read_frame(
        timeout(Duration::from_secs(1), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
    );
    assert_eq!(first.status.joined, [true, false]);
    assert!(first.position.is_none());
    let guest = Seat::enter(&addr, game, "test-green".into(), Some(host.code().into()))
        .await
        .unwrap();
    let paired = read_frame(
        timeout(Duration::from_secs(1), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
    );
    assert_eq!(paired.status.joined, [true, true]);
    let generation = host.status().await.unwrap().generation;
    host.ready(generation).await.unwrap();
    guest.ready(generation).await.unwrap();
    let actor = server.rooms.lock().await[host.code()]
        .state
        .as_ref()
        .unwrap()
        .decision_maker()
        .unwrap();
    let player = if actor == host.number() {
        &host
    } else {
        &guest
    };
    let events = player.events();
    let initial = events.wait().await.unwrap().position.unwrap();
    assert_eq!(initial, player.read().await.unwrap().unwrap());
    let action = initial.observation.view.legal_choices[0];
    let expected = player.choose(initial.revision, action).await.unwrap();
    let update = timeout(Duration::from_secs(1), events.wait())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(update.position.unwrap(), expected);
    assert_eq!(
        update.status.own_deck,
        player.status().await.unwrap().own_deck
    );
    server.rooms.lock().await[host.code()]
        .updates
        .send_replace(());
    assert!(
        timeout(Duration::from_millis(120), events.wait())
            .await
            .is_err()
    );

    let (mut denied, _) = client_async(request(), TcpStream::connect(&addr).await.unwrap())
        .await
        .unwrap();
    denied
        .send(Message::Text(
            serde_json::json!({"code":host.code(),"token":"00".repeat(32)})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert!(
        timeout(Duration::from_secs(2), denied.next())
            .await
            .unwrap()
            .is_none_or(|m| m.is_err() || m.unwrap().is_close())
    );
    task.abort();
    assert!(
        timeout(Duration::from_secs(2), events.wait())
            .await
            .unwrap()
            .is_none()
    );
}

/// A quiet game must not make a connected seat ask for anything: the stream
/// repeats the clock before the desktop's 2.3 second limit. Older desktops get
/// the whole update they already read, newer ones just the clock.
#[tokio::test]
async fn a_quiet_stream_repeats_the_clock_for_old_and_new_clients() {
    use futures_util::{SinkExt, StreamExt};
    use tokio::{net::TcpStream, time::timeout};
    use tokio_tungstenite::{
        client_async,
        tungstenite::{Message, client::IntoClientRequest},
    };
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let seats = pair(&addr, game, ["test-red", "test-green"]).await;
    let actor = server.rooms.lock().await[seats[0].code()]
        .state
        .as_ref()
        .unwrap()
        .decision_maker()
        .unwrap();
    for (seat, header) in [(actor, "0"), (1 - actor, "1")] {
        let seat = &seats[seat];
        let mut request = format!("ws://{addr}/rooms/v2/events")
            .into_client_request()
            .unwrap();
        for (name, value) in [("x-tcggym-room", seat.code()), (wire::HEADER, header)] {
            request.headers_mut().insert(name, value.parse().unwrap());
        }
        let (mut socket, _) = client_async(request, TcpStream::connect(&addr).await.unwrap())
            .await
            .unwrap();
        let key = serde_json::to_string(&seat.admission.key).unwrap();
        socket.send(Message::Text(key.into())).await.unwrap();
        let mut frames = Vec::new();
        while frames.len() < 3 {
            let next = timeout(Duration::from_millis(2300), socket.next()).await;
            let message = next.unwrap().unwrap().unwrap();
            if !message.is_ping() {
                frames.push(message);
            }
        }
        let full = |m: &Message| {
            serde_json::from_str::<crate::events::SeatUpdate>(m.to_text().unwrap()).unwrap()
        };
        let first = if header == "1" {
            let Message::Binary(data) = &frames[0] else {
                panic!("expected a compressed view")
            };
            let change: wire::Change<Position> =
                serde_json::from_slice(&wire::Codec::default().decode(data).unwrap()).unwrap();
            assert_eq!((change.seq, change.from), (0, 0));
            crate::events::SeatUpdate {
                position: change.position,
                status: change.status,
            }
        } else {
            full(&frames[0])
        };
        for (i, message) in frames.iter().enumerate().skip(1) {
            let clock = if header == "1" {
                let text = message.to_text().unwrap();
                assert!(text.len() < 400);
                let beat: wire::Beat = serde_json::from_str(text).unwrap();
                assert_eq!(beat.seq, i as u64);
                beat.beat.clock
            } else {
                let again = full(message);
                assert_eq!(again.position, first.position);
                assert_eq!(again.status.match_log, first.status.match_log);
                again.status.clock
            };
            // The time now, not when either seat last did something.
            let now = {
                let room = &server.rooms.lock().await[seat.code()];
                room.meta.clock.view.elapsed_ms + server.now() - room.meta.clock.now()
            };
            let ago = now - clock.elapsed_ms;
            assert!(ago < 300 || i == 1 && ago > 1500, "{ago}");
            assert!(clock.elapsed_ms > first.status.clock.elapsed_ms);
        }
        // A seat may reconnect before its dropped streams are noticed, not more.
        let room = &server.rooms.lock().await[seat.code()];
        assert_eq!(room.listeners[seat.number()].available_permits(), 2);
        assert_eq!(room.listeners[1 - seat.number()].available_permits(), 3);
    }
    // The client library hides the difference.
    let events = seats[actor].events();
    let first = events.wait().await.unwrap();
    let again = timeout(Duration::from_millis(2300), events.wait())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.position, again.position);
    assert_eq!(first.status.own_deck, again.status.own_deck);
    assert!(again.status.clock.elapsed_ms > first.status.clock.elapsed_ms);
    assert!(seats[actor].validate_update(&events, again).is_some());
    task.abort();
}

/// The referee no longer saves a running clock every second. A crash at any
/// moment must still restore the clock the players were looking at.
#[test]
fn a_clock_saved_only_at_the_last_move_restores_what_players_saw() {
    let server = Server::public_packs().unwrap();
    let game = Arc::new(server.game("onepiece-ruleset").unwrap().clone());
    let state = State::new(game, 7, &["test-red", "test-green"]).unwrap();
    let actor = state.decision_maker().unwrap();
    let reload = |clock: &Clock| -> Clock {
        serde_json::from_slice(&serde_json::to_vec(clock).unwrap()).unwrap()
    };
    for timer in [Timer::Off, Timer::Custom { minutes: 1 }] {
        // Both players present: nothing to save, and nothing is lost.
        let mut live = Clock::new(timer, 0);
        let saved = reload(&live);
        for now in (1000..=50_000).step_by(1000) {
            live.contact(0, now, Some(actor));
            live.contact(1, now, Some(actor));
            assert!(live.advance(&state, now).is_none());
            assert!(!live.take_unsaved(now));
            let mut restored = reload(&saved);
            restored.resume(now);
            assert!(restored.advance(&state, now).is_none());
            assert_eq!(restored.view, live.view, "at {now}");
        }
        // The player to move disappears. Grace is spent, so the clock is saved
        // often enough to lose at most a few seconds of it.
        let mut saved = reload(&live);
        let mut saves = 0;
        for now in (51_000..=90_000).step_by(1000) {
            live.contact(1 - actor, now, Some(actor));
            assert!(live.advance(&state, now).is_none());
            if live.take_unsaved(now) {
                saved = reload(&live);
                saves += 1;
            }
            let mut restored = reload(&saved);
            restored.resume(now);
            assert!(restored.advance(&state, now).is_none());
            let extra = restored.view.elapsed_ms - live.view.elapsed_ms;
            assert!(extra <= 5000, "charged {extra} ms more at {now}");
        }
        assert!((5..=9).contains(&saves), "{saves} saves");
    }
    // Overtime starts at a turn that a later restart could not work out.
    let mut live = Clock::new(Timer::Custom { minutes: 1 }, 0);
    for now in (1000..=61_000).step_by(1000) {
        live.contact(0, now, Some(actor));
        live.contact(1, now, Some(actor));
        assert!(live.advance(&state, now).is_none());
        assert_eq!(live.take_unsaved(now), now == 60_000, "at {now}");
    }
}

async fn post(seat: &Seat, bytes: Vec<u8>) -> reqwest::Response {
    seat.client
        .post(&seat.endpoint)
        .header(FINAL_ZONES_HEADER, "1")
        .header("Content-Type", "application/json")
        .body(bytes)
        .send()
        .await
        .unwrap()
}

async fn wire(seat: &Seat) -> Bytes {
    let req = Request::Read {
        key: seat.admission.key.clone(),
    };
    let reply = post(seat, serde_json::to_vec(&req).unwrap()).await;
    assert_eq!(reply.status(), Status::OK);
    reply.bytes().await.unwrap()
}

fn expected_reveal(state: &State, viewer: usize) -> PostGameReveal {
    let other = 1 - viewer;
    let game = state.game();
    let recipe = game
        .decks
        .iter()
        .find(|d| d.id == state.deck_names()[other])
        .unwrap();
    let mut deck = recipe
        .cards
        .iter()
        .map(|&i| game.cards[i].id.clone())
        .collect::<Vec<_>>();
    let mut zones = tcggym_app::dto::FinalZones::from_finished(state).remove(other);
    deck.sort();
    zones.hand.sort();
    zones.life.sort();
    PostGameReveal {
        deck,
        hand: zones.hand,
        life: zones.life,
    }
}

fn assert_no_deal(bytes: &[u8]) {
    let text = std::str::from_utf8(bytes).unwrap();
    for field in ["seed", "rng", "commands", "card_ids"] {
        assert!(!text.contains(&format!(r#""{field}":"#)), "leaked {field}");
    }
}

// Compare actual live and replay responses against an independent history
// built by varying only the other seat's hidden cards at every transition.
async fn check_view(
    server: &Server,
    seat: &Seat,
    twin: &mut Stream,
    state: &State,
    acted: bool,
    conceded: Option<usize>,
) -> Position {
    let viewer = seat.number();
    let before = wire(seat).await;
    let pos: Position = serde_json::from_slice(&before).unwrap();
    assert_eq!(before.as_ref(), serde_json::to_vec(&pos).unwrap());
    assert_eq!(pos.observation.decks[1 - viewer], None);
    assert_eq!(pos.observation.view.viewer, viewer);
    let alt = tcggym_engine::view::vary_opponent_hidden(state, viewer);
    assert_no_deal(&before);
    let mut meta = server.rooms.lock().await[seat.code()].meta.clone();
    assert_eq!(meta.conceded_by, conceded);
    assert!(meta.post_game_reveal);
    meta.post_game_reveal = false;
    twin.record(&alt, viewer, acted, &meta, None);
    // Only the independently computed, permitted final lists can differ.
    if state.is_over() || conceded.is_some() {
        let frame = Arc::get_mut(twin.frames.last_mut().unwrap()).unwrap();
        frame.post_game_reveal = Some(expected_reveal(state, viewer));
        frame.final_zones = Some(tcggym_engine::save::FinalZones::from_finished(state));
    } else {
        assert!(pos.post_game_reveal.is_none() && pos.final_zones.is_none());
    }
    assert_eq!(pos.revision as usize + 1, twin.frames.len());
    let swap = |stream: &mut Stream| {
        let mut rooms = server.rooms.try_lock().unwrap();
        std::mem::swap(
            stream,
            &mut rooms.get_mut(seat.code()).unwrap().streams[viewer],
        );
    };
    swap(twin);
    let after = wire(seat).await;
    swap(twin);
    assert_eq!(before.len(), after.len());
    assert_eq!(
        before, after,
        "hidden card leak to {viewer} at {}",
        pos.revision
    );
    if pos.finished() {
        assert_eq!(pos.revision as usize + 1, twin.frames.len());
        for frame in &twin.frames {
            let req = Request::Frame {
                key: seat.admission.key.clone(),
                revision: frame.revision,
            };
            let reply = post(seat, serde_json::to_vec(&req).unwrap()).await;
            assert_eq!(
                reply.bytes().await.unwrap().as_ref(),
                serde_json::to_vec(frame.as_ref()).unwrap()
            );
        }
    }
    pos
}

// Replace every unseen opposing card (including hidden handles) before
// and after each recorded decision. Neither the words nor the recipient's
// timeline may distinguish the two deals.
#[tokio::test]
async fn match_history_depends_only_on_each_viewers_visible_cards() {
    use tcggym_engine::view::vary_opponent_hidden;
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let decks = ["test-red", "test-green"];
    let seats = pair(&addr, server.game("onepiece-ruleset").unwrap(), decks).await;
    let base = server.rooms.lock().await[seats[0].code()].clone();
    let mut actions = [false; 3];
    for seed in [7, 19, 71, 311, 842] {
        let mut room = base.clone();
        room.streams = Default::default();
        room.deal(seed).unwrap();
        let mut twins = room.streams.clone();
        let mut rng = Rng::new(seed);
        while !room.ended() {
            let before = room.state.as_ref().unwrap().clone();
            let actor = before.decision_maker().unwrap();
            let frame = room.streams[actor].frames.last().unwrap();
            let choices = &frame.observation.view.legal_choices;
            let i = rng.below(choices.len() as u64) as usize;
            let choice = before.legal_choices()[i];
            match choice {
                Choice::Play { .. } => actions[0] = true,
                Choice::Attack { .. } => actions[1] = true,
                Choice::Attach { .. } => actions[2] = true,
                _ => {}
            }
            let command = Command {
                id: room.meta.private_revision + 1,
                revision: frame.revision,
                decision: Decision::Choose(choices[i]),
            };
            room.play(actor, command, 0, None).unwrap();
            let mut copy = before.clone();
            let shuffled = copy.apply_tracking_shuffles(choice).unwrap();
            for (viewer, twin) in twins.iter_mut().enumerate() {
                let alt = vary_opponent_hidden(&before, viewer);
                let played = Played {
                    actor,
                    choice,
                    decision: before.public_decision(),
                    before: std::array::from_fn(|seat| alt.observe(seat)),
                    // Keep the actual transfer between zones. Rotating the
                    // staging handle independently would change which card
                    // was just turned face up by the public Trigger.
                    places: (before.public_decision() == Some("taken"))
                        .then(|| before.card_places()),
                };
                twin.refs.forget(&shuffled);
                twin.record(
                    &vary_opponent_hidden(&copy, viewer),
                    viewer,
                    viewer == actor,
                    &room.meta,
                    Some(&played),
                );
                let lines = room.status(viewer).match_log.unwrap();
                assert_eq!(lines, twin.match_log(false), "seat {viewer}, deal {seed}");
                let last = room.streams[viewer].frames.last().unwrap().revision;
                assert!(lines.iter().all(|line| line.revision <= last));
            }
            assert!(room.meta.private_revision < 5000);
        }
        for (viewer, stream) in room.streams.iter().enumerate() {
            let local = tcggym_app::rebuild_log(room.state.as_ref().unwrap(), viewer, &[]).unwrap();
            for (step, line) in stream
                .lines
                .iter()
                .map(Arc::as_ref)
                .filter(|(_, l)| !l.text.starts_with("Turn ") && !l.text.contains(" revealed "))
            {
                assert_eq!(line.text, local[*step as usize - 1].text);
            }
        }
    }
    assert_eq!(actions, [true; 3]);
}

#[tokio::test]
async fn both_seats_every_step_over_http() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    for (pack, decks) in [("onepiece-ruleset", ["test-red", "test-green"])] {
        let seats = pair(&addr, server.game(pack).unwrap(), decks).await;
        let game = server.catalogs[0].game.clone();
        let mut state = State::new(game.clone(), 71, &decks).unwrap();
        {
            let mut rooms = server.rooms.lock().await;
            let room = rooms.get_mut(seats[0].code()).unwrap();
            room.state = Some(state.clone());
            room.streams = Default::default();
            room.record(None);
        }
        let mut twins = [Stream::default(), Stream::default()];
        let mut rng = Rng::new(19);
        let mut last = None;
        loop {
            let mut due = None;
            for seat in &seats {
                let pos = check_view(
                    &server,
                    seat,
                    &mut twins[seat.number()],
                    &state,
                    last == Some(seat.number()),
                    None,
                )
                .await;
                if state.decision_maker() != Some(seat.number()) {
                    assert!(pos.observation.view.legal_choices.is_empty());
                    assert!(pos.observation.view.prompt.is_none());
                } else {
                    due = Some((seat, pos.revision, pos.observation.view.legal_choices));
                }
            }
            if state.is_over() {
                break;
            }
            let (seat, revision, menu) = due.unwrap();
            let legal = state.legal_choices();
            assert_eq!(menu.len(), legal.len());
            let i = rng.below(legal.len() as u64) as usize;
            let next = seat.choose(revision, menu[i]).await.unwrap();
            let shuffled = state.apply_tracking_shuffles(legal[i]).unwrap();
            for twin in &mut twins {
                twin.refs.forget(&shuffled);
            }
            last = Some(seat.number());
            assert_eq!(next.revision, revision + 1);
            assert_eq!(next.observation.view.turn, state.turn());
            assert_eq!(next.finished(), state.is_over());
            assert!(state.history().len() < 5000);
        }
        let rooms = server.rooms.lock().await;
        let replay = rooms[seats[0].code()].state.as_ref().unwrap().replay();
        assert_eq!(replay.run(game).unwrap().state_hash(), state.state_hash());
        println!("{pack} finished after {} choices", state.history().len());
    }
}

#[tokio::test]
async fn abandonment_reveals_only_final_lists_and_legacy_rooms_remain_private() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let seats = pair(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        ["test-red", "test-green"],
    )
    .await;
    for seat in &seats {
        assert!(seat.status().await.unwrap().post_game_reveal);
    }
    // Advance past setup so each player has both a hand and remaining life.
    for _ in 0..6 {
        let p = seats[0].read().await.unwrap().unwrap();
        let actor = &seats[p.observation.view.decision_maker.unwrap()];
        let p = actor.read().await.unwrap().unwrap();
        let next = actor
            .choose(p.revision, p.observation.view.legal_choices[0])
            .await
            .unwrap();
        assert!(next.post_game_reveal.is_none());
    }
    let rev = seats[0].read().await.unwrap().unwrap().revision;
    let end = seats[0].abandon(rev).await.unwrap();
    assert!(end.post_game_reveal.is_some());
    let mut room = server.rooms.lock().await[seats[0].code()].clone();
    for seat in &seats {
        let pos = seat.read().await.unwrap().unwrap();
        let expected = expected_reveal(room.state.as_ref().unwrap(), seat.number());
        assert!(!expected.life.is_empty() && !expected.hand.is_empty());
        // The same seat can still read the finished position from an older client.
        let bytes = seat.client.post(&seat.endpoint)
            .header("Content-Type", "application/json")
            .body(serde_json::to_vec(&Request::Read { key: seat.admission.key.clone() }).unwrap())
            .send().await.unwrap().bytes().await.unwrap();
        assert_no_deal(&bytes);
        let legacy: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(legacy.get("final_zones").is_none());
        assert_eq!(legacy["post_game_reveal"], serde_json::to_value(&expected).unwrap());
        let zones = pos.final_zones.as_ref().unwrap();
        let state = room.state.as_ref().unwrap();
        let saved = state.save();
        for (i, player) in saved.players.iter().enumerate() {
            let rules = &state.game().ruleset;
            let order = |zone: usize| player.zones[zone].iter().map(|c| c.card.clone()).collect::<Vec<_>>();
            assert_eq!(zones[i].deck, order(rules.roles.library));
            assert_eq!(zones[i].life, order(rules.damage_zone.unwrap()));
            assert_eq!(zones[i].hand, order(rules.roles.hand));
            assert_eq!(zones[i].deck_list, expected_reveal(state, 1 - i).deck);
        }
        assert_eq!(pos.post_game_reveal, Some(expected));
        assert_eq!(pos, seat.frame(pos.revision).await.unwrap());
        for step in 0..pos.revision {
            assert!(seat.frame(step).await.unwrap().post_game_reveal.is_none());
        }
    }
    let mut old = serde_json::to_value(&room.meta).unwrap();
    old.as_object_mut().unwrap().remove("post_game_reveal");
    room.meta = serde_json::from_value(old).unwrap();
    room.streams = Default::default();
    room.record(None);
    for stream in room.streams {
        let last = stream.frames.last().unwrap();
        assert!(last.finished() && last.post_game_reveal.is_none() && last.final_zones.is_none());
    }
}

#[tokio::test]
async fn player_and_random_program_share_the_seat_protocol() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let [person, program] = pair(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        ["test-red", "test-green"],
    )
    .await;
    let mut rng = Rng::new(23);
    let mut played = [0, 0];
    loop {
        let pos = person.read().await.unwrap().unwrap();
        if pos.finished() {
            assert!(program.read().await.unwrap().unwrap().finished());
            assert!(played.iter().all(|&n| n > 0));
            break;
        }
        if let Some(&choice) = pos.observation.view.legal_choices.first() {
            person.choose(pos.revision, choice).await.unwrap();
            played[0] += 1;
        } else {
            program
                .program_step(&program.read().await.unwrap().unwrap(), &mut rng)
                .await
                .unwrap();
            played[1] += 1;
        }
        assert!(pos.revision < 5000);
    }
}

#[tokio::test]
async fn reject_wrong_token_illegal_move_duplicate_and_stale_concession() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let mut seats = pair(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        ["test-red", "test-green"],
    )
    .await;
    let key = seats[0].admission.key.clone();
    seats[0].replace_session().await.unwrap();
    assert!(seats[0].frame(0).await.is_err());
    for req in [
        Request::Read { key: key.clone() },
        Request::Frame {
            key: key.clone(),
            revision: 0,
        },
        Request::Play {
            key,
            command: Command {
                id: 1,
                revision: 0,
                decision: Decision::Concede,
            },
        },
    ] {
        let reply = post(&seats[0], serde_json::to_vec(&req).unwrap()).await;
        assert_eq!(reply.status(), Status::FORBIDDEN);
        assert!(reply.bytes().await.unwrap().is_empty());
    }
    let actor = seats[0]
        .read()
        .await
        .unwrap()
        .unwrap()
        .observation
        .view
        .decision_maker
        .unwrap();
    let (player, other) = (&seats[actor], &seats[1 - actor]);
    let first = player.read().await.unwrap().unwrap();
    assert!(first.observation.view.prompt.is_some());
    let choice = first.observation.view.legal_choices[0];
    assert!(other.choose(0, choice).await.is_err());
    assert!(player.choose(0, Choice::Seat { seat: 99 }).await.is_err());
    // New HTTP client, same seat, same unanswered question.
    let reconnect: Position = call(
        &reqwest::Client::builder().no_proxy().build().unwrap(),
        &player.endpoint,
        Request::Read {
            key: player.admission.key.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(first, reconnect);
    let (a, b) = tokio::join!(player.choose(0, choice), player.choose(0, choice));
    assert_ne!(a.is_ok(), b.is_ok());
    assert!(player.choose(0, choice).await.is_err());
    assert!(other.concede(0).await.is_err());
    let end = other.concede(1).await.unwrap();
    assert_eq!(end.revision, 2);
    assert!(player.concede(2).await.is_err());
    assert!(other.choose(2, choice).await.is_err());
    assert_eq!(end.conceded_by, Some(other.number()));
    assert_eq!(
        player.read().await.unwrap().unwrap().conceded_by,
        end.conceded_by
    );
    let state = server.rooms.lock().await[player.code()]
        .state
        .clone()
        .unwrap();
    assert_eq!(state.history(), &[choice]);
    for seat in &seats {
        let mut twin = Stream::default();
        let start = State::new(state.game().clone(), state.seed(), &state.deck_names()).unwrap();
        let mut meta = server.rooms.lock().await[seat.code()].meta.clone();
        meta.conceded_by = None;
        twin.record(
            &tcggym_engine::view::vary_opponent_hidden(&start, seat.number()),
            seat.number(),
            false,
            &meta,
            None,
        );
        twin.record(
            &tcggym_engine::view::vary_opponent_hidden(&state, seat.number()),
            seat.number(),
            seat.number() == actor,
            &meta,
            None,
        );
        check_view(
            &server,
            seat,
            &mut twin,
            &state,
            seat.number() != actor,
            end.conceded_by,
        )
        .await;
    }
}

#[tokio::test]
async fn lost_reply_and_changed_payload() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let seats = pair(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        ["test-red", "test-green"],
    )
    .await;
    let actor = seats[0]
        .read()
        .await
        .unwrap()
        .unwrap()
        .observation
        .view
        .decision_maker
        .unwrap();
    let seat = &seats[actor];
    let choice = seat
        .read()
        .await
        .unwrap()
        .unwrap()
        .observation
        .view
        .legal_choices[0];
    let send = |decision| {
        post(
            seat,
            serde_json::to_vec(&Request::Play {
                key: seat.admission.key.clone(),
                command: Command {
                    id: 99,
                    revision: 0,
                    decision,
                },
            })
            .unwrap(),
        )
    };
    drop(send(Decision::Choose(choice)).await);
    let receipt = wire(seat).await;
    seat.concede(1).await.unwrap();
    assert_eq!(
        send(Decision::Choose(choice)).await.bytes().await.unwrap(),
        receipt
    );
    assert_eq!(send(Decision::Concede).await.status(), Status::CONFLICT);
    let lookup = Request::Receipt {
        key: seat.admission.key.clone(),
        id: 99,
    };
    assert_eq!(
        post(seat, serde_json::to_vec(&lookup).unwrap())
            .await
            .bytes()
            .await
            .unwrap(),
        receipt
    );
}

#[tokio::test]
async fn atomic_join_bounds_and_restart() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, task) = listen(&server, 0).await;
    let enter = |code| {
        Seat::enter(
            &addr,
            server.game("onepiece-ruleset").unwrap(),
            "test-red".into(),
            code,
        )
    };
    let host = enter(None).await.unwrap();
    let join = || enter(Some(host.code().into()));
    let (a, b) = tokio::join!(join(), join());
    assert_ne!(a.is_ok(), b.is_ok());
    assert!(join().await.is_err());
    assert_eq!(
        post(&host, vec![b' '; REQUEST_LIMIT + 1]).await.status(),
        Status::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        post(
            &host,
            br#"{"action":"enter","pack":"onepiece-ruleset","deck":"test-red","seed":42}"#.to_vec()
        )
        .await
        .status(),
        Status::BAD_REQUEST
    );
    assert!(
        Seat::enter(
            "192.0.2.1:8787",
            server.game("onepiece-ruleset").unwrap(),
            "test-red".into(),
            None
        )
        .await
        .is_err()
    );
    let mut manifest = Manifest::new(server.game("onepiece-ruleset").unwrap());
    manifest.catalog.push('x');
    let mismatched = Request::Enter {
        rewind: false,
        rewind_limit: None,
        app_version: None,
        requested_program: None,
        has_program_seat: false,
        post_game_reveal: None,
        manifest,
        program: None,
        deck: Deck::Registered("test-red".into()),
        code: None,
    };
    assert_eq!(
        post(&host, serde_json::to_vec(&mismatched).unwrap())
            .await
            .status(),
        Status::UNPROCESSABLE_ENTITY
    );
    // The shared budget is capacity: busy, not a per-player limit.
    server.budget.lock().unwrap().left = 0;
    assert_eq!(
        post(&host, vec![]).await.status(),
        Status::SERVICE_UNAVAILABLE
    );
    task.abort();
    let _ = task.await;
    let (_, _) = listen(
        &Server::public_packs().unwrap().loopback_test(),
        addr.parse::<SocketAddrV4>().unwrap().port(),
    )
    .await;
    assert_eq!(
        host.read().await.unwrap_err(),
        "Room unavailable or expired."
    );
    assert!(join().await.is_err());
}

#[tokio::test]
async fn hidden_only_steps_do_not_advance_the_other_cursor_or_change_replay_length() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let seats = pair(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        ["test-red", "test-green"],
    )
    .await;
    let state = server.rooms.lock().await[seats[0].code()]
        .state
        .clone()
        .unwrap();
    let actor = state.decision_maker().unwrap();
    let observer = &seats[1 - actor];
    let events = observer.events();
    assert_eq!(events.wait().await.unwrap().position.unwrap().revision, 0);
    let before = wire(observer).await;
    let lines = observer.status().await.unwrap().match_log;
    // Simulate extra private decisions without fabricating a move in the game.
    // The actor must receive a new decision number even for an identical menu.
    for _ in 0..3 {
        let mut rooms = server.rooms.lock().await;
        let room = rooms.get_mut(observer.code()).unwrap();
        room.record(Some(actor));
        room.updates.send_replace(());
    }
    assert!(tokio::time::timeout(Duration::from_millis(150), events.wait()).await.is_err());
    assert_eq!(before, wire(observer).await);
    assert_eq!(lines, observer.status().await.unwrap().match_log);
    assert_eq!(seats[actor].read().await.unwrap().unwrap().revision, 3);
    let end = observer.concede(0).await.unwrap();
    assert_eq!(end.revision, 1);
    assert_eq!(observer.frame(1).await.unwrap(), end);
    assert!(observer.frame(2).await.is_err());
}

pub(super) async fn open_postgres(
    server: Server,
) -> std::result::Result<Server, Box<dyn std::error::Error + Send + Sync>> {
    let url = std::env::var("TCGGYM_TEST_DATABASE_URL").expect("Run scripts/test-room-postgres.sh");
    let ca = std::fs::read(std::env::var_os("TCGGYM_TEST_CA").unwrap()).unwrap();
    server.postgres(&url, Some(&ca)).await
}

async fn persistent() -> Server {
    open_postgres(Server::public_packs().unwrap().loopback_test())
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn restart_before_and_after_commit_mid_choice_and_device_handoff() {
    let server = persistent().await;
    assert!(
        open_postgres(Server::public_packs().unwrap().loopback_test())
            .await
            .is_err()
    );
    let (addr, task) = listen(&server, 0).await;
    let port = addr.parse::<SocketAddrV4>().unwrap().port();
    let mut seats = pair(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        ["test-red", "test-green"],
    )
    .await;
    let actor = seats[0]
        .read()
        .await
        .unwrap()
        .unwrap()
        .observation
        .view
        .decision_maker
        .unwrap();
    let player = &mut seats[actor];
    let old = player.admission.key.clone();
    player.replace_session().await.unwrap();
    let start = wire(player).await;
    let pos: Position = serde_json::from_slice(&start).unwrap();
    assert!(pos.observation.view.prompt.is_some());
    let send = |decision| Request::Play {
        key: player.admission.key.clone(),
        command: Command {
            id: u64::MAX,
            revision: 0,
            decision,
        },
    };
    let decision = Decision::Choose(pos.observation.view.legal_choices[0]);
    task.abort();
    let _ = task.await;
    server
        .store
        .as_ref()
        .unwrap()
        .fail_before_commit
        .store(true, Ordering::Relaxed);
    assert_eq!(
        server.handle(send(decision), None).await,
        Err(Status::INTERNAL_SERVER_ERROR)
    );
    drop(server);

    let server = persistent().await;
    let (same, task) = listen(&server, port).await;
    assert_eq!(addr, same);
    assert_eq!(start, wire(player).await);
    assert_eq!(
        post(player, json(&Request::Read { key: old }).unwrap())
            .await
            .status(),
        Status::FORBIDDEN
    );
    let lookup = || Request::Receipt {
        key: player.admission.key.clone(),
        id: u64::MAX,
    };
    assert_eq!(server.handle(lookup(), None).await, Err(Status::NOT_FOUND));
    task.abort();
    let _ = task.await;
    // Crash after the transaction but before the HTTP layer sends a byte.
    let receipt = server.handle(send(decision), None).await.unwrap();
    let history = server.rooms.lock().await[player.code()]
        .status(actor)
        .match_log;
    assert!(!history.as_ref().unwrap().is_empty());
    let committed = server.rooms.lock().await[player.code()]
        .meta
        .clock
        .view
        .clone();
    drop(server);

    let server = persistent().await;
    assert_eq!(
        server.rooms.lock().await[player.code()].meta.clock.view,
        committed
    );
    assert_eq!(server.handle(lookup(), None).await.unwrap(), receipt);
    assert_eq!(server.handle(send(decision), None).await.unwrap(), receipt);
    assert_eq!(
        server.handle(send(Decision::Concede), None).await,
        Err(Status::CONFLICT)
    );
    let (_, task) = listen(&server, port).await;
    assert_eq!(wire(player).await, receipt);
    assert_eq!(player.status().await.unwrap().match_log, history);
    let next = player.read().await.unwrap().unwrap();
    let due = next.observation.view.decision_maker.unwrap();
    assert_eq!(next.observation.view.prompt.is_some(), due == actor);
    player.concede(next.revision).await.unwrap();
    task.abort();
    let _ = task.await;
    drop(server);
    let server = persistent().await;
    let (_, task) = listen(&server, port).await;
    for seat in &seats {
        let end = seat.read().await.unwrap().unwrap();
        assert_eq!(end.conceded_by, Some(actor));
        assert_eq!(seat.frame(end.revision).await.unwrap(), end);
        assert!(seat.frame(end.revision + 1).await.is_err());
        assert!(seat.frame(0).await.unwrap().observation.decks[1 - seat.number()].is_none());
    }
    task.abort();
}

#[tokio::test]
async fn admission_is_closed_without_verification_and_same_owner_cannot_join_twice() {
    let server = Server::public_packs()
        .unwrap()
        .verified(tcggym_accounts::Project::new("localtest", "sb_publishable_localtest").unwrap());
    let (addr, _) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let enter = |code| Request::Enter {
        rewind: false,
        rewind_limit: None,
        app_version: None,
        requested_program: None,
        has_program_seat: false,
        post_game_reveal: None,
        manifest: Manifest::new(game),
        deck: Deck::Registered("test-red".into()),
        code,
        program: None,
    };
    let admission: Admission = serde_json::from_slice(
        &server
            .handle(enter(None), Some("one".into()))
            .await
            .unwrap(),
    )
    .unwrap();
    for invite in [None, Some(admission.key.code.clone())] {
        for token in [None, Some("malformed")] {
            let error = Seat::enter_as(&addr, game, "test-red".into(), invite.clone(), None, token)
                .await
                .err()
                .unwrap();
            assert_eq!(
                error,
                "Online play isn't available for this account. Check your account in Settings."
            );
        }
    }
    assert_eq!(
        server
            .handle(enter(Some(admission.key.code.clone())), Some("one".into()))
            .await,
        Err(Status::FORBIDDEN)
    );
    assert!(
        server
            .handle(enter(Some(admission.key.code)), Some("two".into()))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn manifest_ready_edits_missed_ready_program_and_rematch() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let enter = |code| Seat::enter(&addr, game, "test-red".into(), code);
    let a = enter(None).await.unwrap();
    let b = enter(Some(a.code().into())).await.unwrap();
    let s = b.status().await.unwrap();
    assert!(!s.started);
    assert_eq!(s.clock.timer, Timer::Store);
    let g = s.generation;
    let mut changed = s.manifest.clone();
    changed.rules_version.push('x');
    assert_eq!(
        server
            .handle(
                Request::Ready {
                    chosen_program: None,
                    key: b.admission.key.clone(),
                    generation: g,
                    manifest: changed
                },
                None
            )
            .await,
        Err(Status::CONFLICT)
    );
    assert_eq!(a.ready(g).await.unwrap().ready, [true, false]);
    assert!(b.configure(g, "bad".into(), Timer::Off).await.is_err());
    assert!(
        b.configure(g, "test-green".into(), Timer::Custom { minutes: 0 })
            .await
            .is_err()
    );
    let s = b
        .configure(g, "test-green".into(), Timer::Championship)
        .await
        .unwrap();
    assert_eq!(s.ready, [false; 2]);
    assert!(a.ready(g).await.is_err());
    assert!(!b.ready(s.generation).await.unwrap().started);
    server
        .rooms
        .lock()
        .await
        .get_mut(a.code())
        .unwrap()
        .meta
        .ready_until = Some(0);
    let retained = b.status().await.unwrap();
    assert_eq!(retained.joined, [false, true]);
    assert!(a.status().await.is_err());
    assert!(enter(Some(a.code().into())).await.is_err());
    let label = Program {
        program_name: "random".into(),
        level: "rookie".into(),
    };
    // Losing a ready check cannot turn a human room into a program game.
    assert!(
        Seat::enter_as(
            &addr,
            game,
            "test-red".into(),
            retained.invite.clone(),
            Some(label.clone()),
            None
        )
        .await
        .is_err()
    );
    let replacement = enter(retained.invite).await.unwrap();
    assert_eq!(replacement.number(), 0);
    let b = Seat::enter_with_program(&addr, game, Deck::Registered("test-red".into()), None, None)
        .await
        .unwrap();
    assert!(enter(Some(b.code().into())).await.is_err());
    let program = Seat::enter_as(
        &addr,
        game,
        "test-red".into(),
        Some(b.code().into()),
        Some(label.clone()),
        None,
    )
    .await
    .unwrap();
    assert_eq!(program.number(), 1);
    let s = b.status().await.unwrap();
    assert_eq!(s.clock.timer, Timer::Off);
    assert_eq!(s.programs[1], Some(label));
    program.ready(s.generation).await.unwrap();
    assert!(b.ready(s.generation).await.unwrap().started);
    assert!(
        b.configure(s.generation, "test-red".into(), Timer::Store)
            .await
            .is_err()
    );
    assert!(b.rematch(None).await.is_err());
    b.concede(0).await.unwrap();
    let next = b.rematch(None).await.unwrap();
    let other = program.rematch(None).await.unwrap();
    assert_ne!(b.code(), next.code());
    assert_eq!(other.code(), next.code());
    let g = next.status().await.unwrap().generation;
    other.ready(g).await.unwrap();
    next.ready(g).await.unwrap();
    assert!(b.frame(1).await.unwrap().finished());
    assert!(!next.read().await.unwrap().unwrap().finished());
    let rooms = server.rooms.lock().await;
    assert_ne!(
        rooms[b.code()].state.as_ref().unwrap().seed(),
        rooms[next.code()].state.as_ref().unwrap().seed()
    );
}

#[test]
fn clock_charges_decision_maker_grants_only_one_grace_and_waits_for_pending_choice() {
    let server = Server::public_packs().unwrap();
    let mut state = State::new(
        server.catalogs[0].game.clone(),
        71,
        &["test-red", "test-green"],
    )
    .unwrap();
    let p = state.decision_maker().unwrap();
    let mut clock = Clock::new(Timer::Custom { minutes: 1 }, 0);
    assert!(clock.advance(&state, 10_000).is_none());
    assert!(clock.view.paused);
    assert_eq!(clock.view.spent_ms[p], 5_000);
    assert_eq!(clock.view.spent_ms[1 - p], 0);
    clock.contact(p, 10_000, Some(p));
    assert!(clock.advance(&state, 150_000).is_none());
    assert_eq!(clock.view.elapsed_ms, 60_000);
    assert_eq!(clock.view.overtime_turn, Some(state.turn()));
    assert_eq!(clock.view.grace_ms[p], 0);
    assert_eq!(clock.budget(), Some(300_000));
    // An open effect cannot hold the room for a player who stays away.
    let mut absent = clock.clone();
    assert!(absent.advance(&state, 450_000).is_some());
    clock.contact(p, 440_000, Some(p));
    assert!(clock.advance(&state, 450_000).is_none());
    for _ in 0..20 {
        let prior = state.card_places();
        let turn = state.turn();
        state.apply(state.legal_choices()[0]).unwrap();
        if let Some(end) = clock.after_move(&state, turn, prior) {
            assert_eq!(end.reason, "time ran out");
            assert_eq!(end.cutoff, "Five minutes elapsed");
            return;
        }
    }
    panic!("pending choice never cleared");
}

#[tokio::test]
async fn mulligan_retires_visible_handles_even_on_immediate_redraw() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let seats = pair(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        ["test-red", "test-green"],
    )
    .await;
    let mut redrawn = false;
    for seed in 1..=20 {
        let mut state = State::new(
            server.catalogs[0].game.clone(),
            seed,
            &["test-red", "test-green"],
        )
        .unwrap();
        state.apply(state.legal_choices()[0]).unwrap();
        let p = state.decision_maker().unwrap();
        let hand = |o: &Observation| {
            o.view.players[p]
                .zones
                .iter()
                .find(|z| z.name == "hand")
                .unwrap()
                .cards
                .as_ref()
                .unwrap()
                .iter()
                .map(|c| c.handle)
                .collect::<Vec<_>>()
        };
        let raw = hand(&state.observe(p));
        {
            let mut rooms = server.rooms.lock().await;
            let room = rooms.get_mut(seats[p].code()).unwrap();
            room.streams = Default::default();
            room.state = Some(state.clone());
            room.record(None);
        }
        let before = seats[p].read().await.unwrap().unwrap();
        let choice = Choice::Answer { yes: true };
        let mixed = state.apply_tracking_shuffles(choice).unwrap();
        assert!(!mixed.is_empty());
        let after = seats[p].choose(0, choice).await.unwrap();
        assert!(!hand(&before.observation).is_empty());
        assert!(
            hand(&after.observation)
                .iter()
                .all(|h| !hand(&before.observation).contains(h))
        );
        if hand(&state.observe(p)).iter().any(|h| raw.contains(h)) {
            redrawn = true;
            break;
        }
    }
    assert!(redrawn);
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn racing_last_choice_timeout_and_concession_have_one_durable_result() {
    for expired in [false, true] {
        let server = persistent().await;
        let (addr, task) = listen(&server, 0).await;
        let seats = pair(
            &addr,
            server.game("onepiece-ruleset").unwrap(),
            ["test-red", "test-green"],
        )
        .await;
        let id = seats[0].code();
        let mut rng = Rng::new(19);
        let mut state = server.rooms.lock().await[id].state.clone().unwrap();
        // Find the last move independently, driving all earlier choices
        // through the same validated transaction as a network request.
        let (actor, choice, rev, other_rev) = loop {
            let actor = state.decision_maker().unwrap();
            let raw = state.legal_choices();
            let index = rng.below(raw.len() as u64) as usize;
            state.apply(raw[index]).unwrap();
            let (choice, rev, other_rev) = {
                let rooms = server.rooms.lock().await;
                let streams = &rooms[id].streams;
                let frame = streams[actor].frames.last().unwrap();
                (
                    frame.observation.view.legal_choices[index],
                    frame.revision,
                    streams[1 - actor].frames.last().unwrap().revision,
                )
            };
            if state.is_over() {
                break (actor, choice, rev, other_rev);
            }
            server
                .handle(
                    Request::Play {
                        key: seats[actor].admission.key.clone(),
                        command: Command {
                            id: 100 + rev,
                            revision: rev,
                            decision: Decision::Choose(choice),
                        },
                    },
                    None,
                )
                .await
                .unwrap();
        };
        if expired {
            // Set the referee just beyond the third extra turn. At the
            // ordinary round limit One Piece still allows play.
            let mut rooms = server.rooms.lock().await;
            let room = rooms.get_mut(id).unwrap();
            let turn = room.state.as_ref().unwrap().turn();
            let clock = &mut room.meta.clock.view;
            clock.overtime_turn = Some(turn.checked_sub(4).unwrap());
            clock.elapsed_ms = Timer::Store.duration_ms().unwrap();
        }
        let (a, b, tick) = tokio::join!(
            seats[actor].choose(rev, choice),
            seats[1 - actor].concede(other_rev),
            async {
                tokio::task::yield_now().await;
                server.tick().await
            }
        );
        tick.unwrap();
        assert_eq!(
            usize::from(a.is_ok()) + usize::from(b.is_ok()),
            usize::from(!expired)
        );
        task.abort();
        let _ = task.await;
        drop(server);
        let server = persistent().await;
        assert!(!server.rooms.lock().await.contains_key(id));
        server
            .handle(
                Request::Read {
                    key: seats[0].admission.key.clone(),
                },
                None,
            )
            .await
            .unwrap();
        let rooms = server.rooms.lock().await;
        let room = &rooms[id];
        let ends = room.streams.each_ref().map(|s| {
            assert_eq!(s.frames.iter().filter(|p| p.finished()).count(), 1);
            let end = s.frames.last().unwrap();
            assert_eq!(end.timeout.is_some(), expired);
            assert!(
                s.frames[..s.frames.len() - 1]
                    .iter()
                    .all(|p| p.post_game_reveal.is_none())
            );
            assert_eq!(
                end.post_game_reveal,
                Some(expected_reveal(
                    room.state.as_ref().unwrap(),
                    end.observation.view.viewer
                ))
            );
            assert_no_deal(&json(end.as_ref()).unwrap());
            (
                end.timeout.clone(),
                end.conceded_by,
                end.observation.view.result.clone(),
            )
        });
        assert_eq!(ends[0], ends[1]);
    }
}

fn seat_examples(heading: &str) -> impl Iterator<Item = &'static str> {
    include_str!("../../../../docs/SEAT_API.md")
        .split_once(heading)
        .unwrap()
        .1
        .split("\n#")
        .next()
        .unwrap()
        .split("```json\n")
        .skip(1)
        .map(|block| block.split_once("\n```").unwrap().0)
}

#[test]
fn published_worker_examples_match_v2_wire_types_and_catalog() {
    let example =
        |heading| serde_json::from_str::<Request>(seat_examples(heading).next().unwrap()).unwrap();
    let chat = seat_examples("## Chat during a game").collect::<Vec<_>>();
    assert_eq!(chat.len(), 2);
    for message in chat {
        assert!(matches!(
            serde_json::from_str::<Request>(message).unwrap(),
            Request::ShowMessage { .. }
        ));
    }
    let replies = seat_examples("#### Answer an invitation").collect::<Vec<_>>();
    assert_eq!(replies.len(), 3);
    for reply in replies {
        assert!(matches!(
            serde_json::from_str::<Request>(reply).unwrap(),
            Request::SetInviteStatus { .. }
        ));
    }
    let manifests = seat_examples("#### Room manifests").collect::<Vec<_>>();
    assert_eq!(manifests.len(), 4);
    for manifest in manifests {
        assert_eq!(
            serde_json::from_str::<Manifest>(manifest).unwrap().protocol,
            2
        );
    }
    let Request::Enter {
        manifest,
        program,
        deck,
        ..
    } = example("## Join and confirm")
    else {
        panic!()
    };
    let server = Server::public_packs().unwrap();
    let game = server.game("onepiece-ruleset").unwrap();
    assert_eq!(manifest, Manifest::new(game));
    assert!(program.is_some());
    let Deck::Registered(id) = deck else { panic!() };
    assert!(game.deck_index(&id).is_some());
    assert!(matches!(
        example("## Position and decisions"),
        Request::Play {
            command: Command {
                decision: Decision::Choose(Choice::Pass),
                ..
            },
            ..
        }
    ));
    assert_eq!(tcggym_engine::OBSERVATION_FORMAT, 4);
}

#[test]
fn rooms_without_resource_variants_keep_the_engine_identity_the_hosted_referee_accepts() {
    let server = Server::public_packs().unwrap();
    for catalog in server.catalogs.iter() {
        assert_eq!(
            Manifest::new(&catalog.game).engine,
            "0.1.40",
            "{:?}",
            catalog.game.ruleset.deck_rules.default_format
        );
    }
    // An invented test format with a resource variant: its rooms name the variant identity.
    let mut files = one_piece_test_files().unwrap();
    files.push((
        "formats/variant-test.json".into(),
        r#"{"id": "variant-test", "version": "test", "name": "Variant test", "beta": true,
            "resource_variants": [{"id": "TX-VARIANT", "name": "Test variant", "kind": "don", "copies": 1,
                "attach_bonus": 2000, "first": true, "text": "Invented test variant."}]}"#
            .into(),
    ));
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let game = Game::load(&for_format(&files, Some("variant-test")).unwrap()).unwrap();
    let manifest = Manifest::new(&game);
    assert_eq!(manifest.format_id(), Some("variant-test"));
    assert_eq!(
        manifest.engine,
        wire_engine(env!("CARGO_PKG_VERSION"), true),
        "the variant identity"
    );
    assert_eq!(manifest.engine, "0.2.3");
}

fn example_list() -> Deck {
    let text = seat_examples("## Submit a full list").next().unwrap();
    serde_json::from_str(text).unwrap()
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn private_recipes_validate_before_join_and_survive_edits_crash_and_rematch() {
    let server = persistent().await;
    let (addr, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let a = Seat::enter_with_program(&addr, game, example_list(), None, None)
        .await
        .unwrap();
    let invite = a.code().to_owned();
    let join = |deck| {
        Seat::enter_deck(
            &addr,
            game,
            deck,
            Some(invite.clone()),
            Some(Program {
                program_name: "random".into(),
                level: "rookie".into(),
            }),
            None,
        )
    };
    for deck in [
        Deck::Registered(CUSTOM_IDS[0].into()),
        Deck::List {
            cards: vec![("TC-R01".into(), 20)],
        },
        Deck::List {
            cards: vec![("unknown".into(), 1)],
        },
        Deck::List { cards: vec![] },
    ] {
        assert!(join(deck).await.is_err());
    }
    let Deck::List { mut cards } = example_list() else {
        panic!()
    };
    cards.iter_mut().find(|(id, _)| id == "TC-R01").unwrap().0 = "TC-R24".into();
    cards.reverse();
    let second = Deck::List { cards };
    let b = join(second.clone()).await.unwrap();
    let s = a.status().await.unwrap();
    assert_eq!(s.own_deck, example_list());
    assert_eq!(b.status().await.unwrap().own_deck, second);
    let g = s.generation;
    a.ready(g).await.unwrap();
    assert!(
        b.configure_deck(g, Deck::List { cards: vec![] }, Timer::Off)
            .await
            .is_err()
    );
    assert_eq!(a.status().await.unwrap().ready, [true, false]);
    let s = b
        .configure_deck(g, example_list(), Timer::Off)
        .await
        .unwrap();
    assert_eq!(s.ready, [false; 2]);
    assert!(a.ready(g).await.is_err());
    let s = b
        .configure_deck(s.generation, second.clone(), Timer::Off)
        .await
        .unwrap();
    a.ready(s.generation).await.unwrap();
    b.ready(s.generation).await.unwrap();
    let start = wire(&a).await;
    let pos = a.read().await.unwrap().unwrap();
    assert_eq!(pos.observation.pack_hash, game.pack_hash);
    assert_eq!(pos.observation.decks, [Some(CUSTOM_IDS[0].into()), None]);
    assert!(
        !String::from_utf8(start.to_vec())
            .unwrap()
            .contains(CUSTOM_IDS[1])
    );
    let private_hash = server.rooms.lock().await[&invite]
        .state
        .as_ref()
        .unwrap()
        .game()
        .pack_hash
        .clone();
    assert_ne!(private_hash, game.pack_hash);
    task.abort();
    let _ = task.await;
    drop(server);
    let server = persistent().await;
    let (_, task) = listen(&server, addr.parse::<SocketAddrV4>().unwrap().port()).await;
    assert_eq!(wire(&a).await, start);
    assert_eq!(
        server.rooms.lock().await[a.code()].meta.program_seat,
        Some(1)
    );
    assert_eq!(b.status().await.unwrap().own_deck, second);
    let actor = pos.observation.view.decision_maker.unwrap();
    let player = [&a, &b][actor];
    player
        .program_step(&player.read().await.unwrap().unwrap(), &mut Rng::new(1))
        .await
        .unwrap();
    b.concede(b.read().await.unwrap().unwrap().revision)
        .await
        .unwrap();
    for seat in [&a, &b] {
        let rematch = seat.rematch(None).await.unwrap();
        assert_eq!(
            server.rooms.lock().await[rematch.code()].meta.program_seat,
            Some(1)
        );
        assert_eq!(
            rematch.status().await.unwrap().own_deck,
            seat.status().await.unwrap().own_deck
        );
        let end = seat.read().await.unwrap().unwrap();
        for i in 0..=end.revision {
            let frame = seat.frame(i).await.unwrap();
            assert_eq!(frame.observation.pack_hash, seat.manifest.catalog);
            assert!(frame.observation.decks[1 - seat.number()].is_none());
        }
    }
    task.abort();
}

#[tokio::test]
async fn reveal_off_keeps_public_and_private_recipes_identical_on_live_and_conceded_wire() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    for viewer in 0..2 {
        let mut responses = Vec::new();
        for other in [Deck::Registered("test-red".into()), example_list()] {
            let game = server.game("onepiece-ruleset").unwrap();
            let mine = Deck::Registered("test-green".into());
            let [left, right] = if viewer == 0 {
                [mine, other]
            } else {
                [other, mine]
            };
            let options = RoomOptions {
                post_game_reveal: Some(false),
                ..Default::default()
            };
            let a = Seat::enter_room(&addr, game, left, None, None, None, options)
                .await
                .unwrap();
            assert!(!a.status().await.unwrap().post_game_reveal);
            let override_setting = RoomOptions {
                post_game_reveal: Some(true),
                ..Default::default()
            };
            assert!(
                Seat::enter_room(
                    &addr,
                    game,
                    right.clone(),
                    Some(a.code().into()),
                    None,
                    None,
                    override_setting
                )
                .await
                .is_err()
            );
            let b = Seat::enter_deck(&addr, game, right, Some(a.code().into()), None, None)
                .await
                .unwrap();
            let g = a.status().await.unwrap().generation;
            a.ready(g).await.unwrap();
            b.ready(g).await.unwrap();
            let seat = [&a, &b][viewer];
            {
                let mut rooms = server.rooms.lock().await;
                let room = rooms.get_mut(seat.code()).unwrap();
                let start = room.state.take().unwrap();
                room.state =
                    Some(State::new(start.game().clone(), 71, &start.deck_names()).unwrap());
                room.streams = Default::default();
                room.record(None);
            }
            let mut history = vec![wire(seat).await];
            assert!(seat.concede(0).await.unwrap().post_game_reveal.is_none());
            history.push(wire(seat).await);
            for p in [&a, &b] {
                assert!(!p.status().await.unwrap().post_game_reveal);
                let last = p.frame(1).await.unwrap();
                assert!(last.post_game_reveal.is_none() && last.final_zones.is_none());
                assert_no_deal(&wire(p).await);
            }
            assert!(
                !a.rematch(None)
                    .await
                    .unwrap()
                    .status()
                    .await
                    .unwrap()
                    .post_game_reveal
            );
            for revision in 0..=1 {
                let frame = Request::Frame {
                    key: seat.admission.key.clone(),
                    revision,
                };
                let bytes = post(seat, json(&frame).unwrap())
                    .await
                    .bytes()
                    .await
                    .unwrap();
                assert_eq!(bytes, history[revision as usize]);
                history.push(bytes);
            }
            assert!(seat.frame(2).await.is_err());
            responses.push(history);
        }
        assert_eq!(responses[0], responses[1]);
    }
}

#[tokio::test]
async fn one_piece_list_requires_the_complete_deck_including_leader_and_resources() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let mut counts = std::collections::BTreeMap::new();
    for &i in &game.decks[game.deck_index("test-red").unwrap()].cards {
        *counts.entry(game.cards[i].id.clone()).or_insert(0u32) += 1;
    }
    *counts.get_mut("TC-R01").unwrap() -= 1;
    *counts.get_mut("TC-R06").unwrap() += 1;
    let cards: Vec<_> = counts.into_iter().collect();
    let enter = |cards| Seat::enter_deck(&addr, game, Deck::List { cards }, None, None, None);
    for excluded in ["TC-L01", "TC-DON"] {
        let mut incomplete = cards.clone();
        incomplete.retain(|(id, _)| id != excluded);
        assert!(enter(incomplete).await.is_err());
    }
    let a = enter(cards.clone()).await.unwrap();
    let b = Seat::enter(&addr, game, "test-green".into(), Some(a.code().into()))
        .await
        .unwrap();
    let setup = a.status().await.unwrap();
    assert_eq!(setup.own_deck, Deck::List { cards });
    assert_eq!(setup.manifest.format.as_deref(), Some("cr-1.2.1"));
    a.ready(setup.generation).await.unwrap();
    b.ready(setup.generation).await.unwrap();
    let pos = b.read().await.unwrap().unwrap();
    assert_eq!(pos.observation.decks, [None, Some("test-green".into())]);
    assert_eq!(pos.observation.pack_hash, game.pack_hash);
}

#[test]
fn extra_turn_boundary_scores_before_the_next_automatic_draw() {
    let server = Server::public_packs().unwrap();
    let mut state = State::new(
        server.catalogs[0].game.clone(),
        71,
        &["test-red", "test-green"],
    )
    .unwrap();
    let mut clock = Clock::new(Timer::Championship, 0);
    let expiry = Timer::Championship.duration_ms().unwrap();
    clock.view.elapsed_ms = expiry;
    assert!(clock.advance(&state, 0).is_none());
    let zero = state.turn();
    for _ in 0..80 {
        let turn = state.turn();
        let view = state.view(0);
        let old = state.card_places();
        let legal = state.legal_choices();
        let choice = legal
            .iter()
            .find(|c| {
                matches!(
                    c,
                    Choice::EndPhase | Choice::Pass | Choice::Answer { yes: false }
                )
            })
            .copied()
            .unwrap_or(legal[0]);
        state.apply(choice).unwrap();
        if let Some(result) = clock.after_move(&state, turn, old) {
            assert_eq!(turn, zero + 3);
            assert_eq!(state.turn(), zero + 4);
            assert_eq!(result.cutoff, "End of extra turn 3");
            let deck = state.game().ruleset.roles.library;
            let counts = view
                .players
                .iter()
                .map(|p| p.zones[deck].count)
                .collect::<Vec<_>>();
            assert_ne!(counts[0], counts[1]);
            assert_eq!(result.winner, Some(usize::from(counts[1] > counts[0])));
            assert!(result.comparison.starts_with("cards in deck"));
            return;
        }
    }
    panic!("clock did not stop at the end of extra turn three");
}

pub(super) fn players() -> Vec<String> {
    std::env::var("TCGGYM_TEST_PLAYERS")
        .unwrap()
        .split(',')
        .map(str::to_owned)
        .collect()
}

async fn account_server() -> Server {
    let mut server = Server::public_packs().unwrap();
    server.gate = Gate::Fixture(players());
    open_postgres(server).await.unwrap()
}

fn save_download_fixture(name: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("TCGGYM_TEST_DOWNLOADS") {
        use std::io::Write;
        let path = std::path::PathBuf::from(dir).join(format!("{name}.replay.json"));
        std::fs::File::create_new(path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
    }
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn personal_downloads_are_private_complete_and_portable() {
    let server = account_server().await;
    let (address, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    for reveal in [false, true] {
        let a = Seat::enter_room(
            &address,
            game,
            Deck::Registered("test-red".into()),
            None,
            None,
            Some("fixture-0"),
            RoomOptions {
                post_game_reveal: Some(reveal),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let code = a.code();
        let b = Seat::enter_as(
            &address,
            game,
            "test-green".into(),
            Some(code.into()),
            None,
            Some("fixture-1"),
        )
        .await
        .unwrap();
        let generation = a.status().await.unwrap().generation;
        a.ready(generation).await.unwrap();
        b.ready(generation).await.unwrap();
        assert!(download::fetch(&address, "fixture-0", code).await.is_err());
        let seats = [&a, &b];
        if reveal {
            let first = a.read().await.unwrap().unwrap();
            let actor = seats[first.observation.view.decision_maker.unwrap()];
            let choice = actor
                .read()
                .await
                .unwrap()
                .unwrap()
                .observation
                .view
                .legal_choices[0];
            actor.choose(0, choice).await.unwrap();
        }
        a.concede(a.read().await.unwrap().unwrap().revision)
            .await
            .unwrap();
        assert!(download::fetch(&address, "fixture-2", code).await.is_err());
        let seed = server.rooms.lock().await[code]
            .state
            .as_ref()
            .unwrap()
            .seed()
            .to_string();
        for viewer in [0, 1, 0] {
            let access = format!("fixture-{viewer}");
            let history = download::history(&address, &access, None).await.unwrap();
            let row = history.iter().find(|h| h["code"] == code).unwrap();
            let mut bytes = download::fetch(&address, &access, code).await.unwrap();
            assert_no_deal(&bytes);
            let text = std::str::from_utf8(&bytes).unwrap();
            for secret in [
                &seed,
                &players()[0],
                &players()[1],
                &a.admission.key.token,
                &b.admission.key.token,
            ] {
                assert!(!text.contains(secret));
            }
            let mut file = download::Replay::open(&bytes).unwrap();
            assert_eq!(row["pack"], "onepiece-ruleset");
            assert_eq!(file.details.finished_at, row["finished_at"]);
            assert_eq!(file.details.timer, Timer::Store);
            assert_eq!(file.details.manifest, Manifest::new(game));
            assert_eq!(file.details.result, row["result"]);
            assert_eq!(file.details.seat, viewer);
            assert!(!file.both_sides());
            assert!(file.frame(0, 1 - viewer).is_err());
            let seat = seats[viewer];
            assert_eq!(
                file.steps() as u64,
                seat.read().await.unwrap().unwrap().revision
            );
            for step in 0..=file.steps() {
                let frame = file.frame(step, viewer).unwrap();
                assert_eq!(frame, &seat.frame(step as u64).await.unwrap());
                assert_eq!(
                    frame.post_game_reveal.is_some(),
                    reveal && step == file.steps()
                );
            }
            // Only the final reveal can
            // include IDs that never appeared in the personal observations.
            let mut stripped: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            stripped["data"]["views"][0][file.steps()]
                .as_object_mut()
                .unwrap()
                .remove("post_game_reveal");
            stripped["data"]["views"][0][file.steps()].as_object_mut().unwrap().remove("final_zones");
            let stripped = stripped.to_string();
            let observed = (0..=file.steps())
                .map(|i| {
                    serde_json::to_string(&file.frame(i, viewer).unwrap().observation).unwrap()
                })
                .collect::<String>();
            let mut checked = 0;
            let other = ["test-green", "test-red"][viewer];
            let own =
                &game.decks[game.deck_index(["test-red", "test-green"][viewer]).unwrap()].cards;
            for &i in &game.decks[game.deck_index(other).unwrap()].cards {
                let id = &game.cards[i].id;
                // The opposing leader is public from the deal.
                if !reveal
                    && !own.contains(&i)
                    && game.ruleset.kinds[game.cards[i].kind].name != "leader"
                {
                    assert!(!text.contains(id));
                }
                if !observed.contains(id) {
                    assert!(!stripped.contains(id));
                    if !reveal {
                        assert!(!text.contains(id));
                    }
                    checked += 1;
                }
            }
            assert!(checked > 0);
            if reveal && viewer == 1 {
                save_download_fixture("personal", &bytes);
                // File format 1 is independent of the seat protocol.
                file.details.manifest.protocol = 1;
                let stale = file.encode().unwrap();
                assert!(download::Replay::open(stale.as_bytes()).is_err());
            }
            let start = text.find("onepiece-ruleset").unwrap();
            bytes[start] = b'x';
            assert_eq!(
                download::Replay::open(&bytes).err().unwrap(),
                download::INVALID_FILE
            );
        }
    }
    task.abort();
    let _ = task.await;
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn beta_records_stay_apart_from_the_main_records() {
    let url = std::env::var("TCGGYM_TEST_BETA_DATABASE_URL").unwrap();
    let ca = std::fs::read(std::env::var_os("TCGGYM_TEST_CA").unwrap()).unwrap();
    let beta = || {
        let mut server = Server::from_catalogs_where([beta_files()], true).unwrap();
        server.gate = Gate::Fixture(players());
        server
    };
    // Each referee only takes its own login.
    assert!(beta().postgres(&url, Some(&ca)).await.is_err());
    let main_url = std::env::var("TCGGYM_TEST_DATABASE_URL").unwrap();
    assert!(
        beta()
            .postgres_records(&main_url, Some(&ca), Records::Beta)
            .await
            .is_err()
    );
    // Both writers run at once, each holding its own lock; a second beta writer is refused.
    let main = account_server().await;
    let server = beta()
        .postgres_records(&url, Some(&ca), Records::Beta)
        .await
        .unwrap();
    assert!(
        beta()
            .postgres_records(&url, Some(&ca), Records::Beta)
            .await
            .is_err()
    );
    let (address, task) = listen(&server, 0).await;
    let game = &server.catalogs[0].game;
    // The same account signs in to each referee. Only its beta registration is visible here.
    let program = "program-9";
    assert_eq!(
        Seat::programs(&address, "fixture-0").await.unwrap(),
        [program]
    );
    let creator = Seat::enter_room(
        &address,
        game,
        Deck::Registered("test-red".into()),
        None,
        None,
        Some("fixture-0"),
        RoomOptions {
            has_program_seat: true,
            requested_program: Some(program.into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let account = "fixture-3";
    let inbox = Seat::program_invites(&address, account).await.unwrap();
    assert_eq!(inbox[0].code, creator.code());
    let status = InviteStatus::Queued {
        position: None,
        message: Some("In line.".into()),
        action: None,
    };
    Seat::set_invite_status(&address, account, creator.code().into(), status.clone())
        .await
        .unwrap();
    assert_eq!(creator.status().await.unwrap().invite_status, Some(status));
    let guest = Seat::enter_as(
        &address,
        game,
        "test-green".into(),
        Some(creator.code().into()),
        Some(Program {
            program_name: "Sparring Partner".into(),
            level: "regular".into(),
        }),
        Some(account),
    )
    .await
    .unwrap();
    assert!(
        Seat::program_invites(&address, account)
            .await
            .unwrap()
            .is_empty()
    );
    let generation = creator.status().await.unwrap().generation;
    creator
        .ready_with_program(generation, program.into(), Some("fixture-0"))
        .await
        .unwrap();
    assert!(guest.status().await.unwrap().chosen_by.is_some());
    creator.cancel_invite().await.unwrap();
    let a = Seat::enter_room(
        &address,
        game,
        Deck::Registered("test-red".into()),
        None,
        None,
        Some("fixture-0"),
        RoomOptions::default(),
    )
    .await
    .unwrap();
    let code = a.code().to_owned();
    let b = Seat::enter_as(
        &address,
        game,
        "test-green".into(),
        Some(code.clone()),
        None,
        Some("fixture-1"),
    )
    .await
    .unwrap();
    let generation = a.status().await.unwrap().generation;
    a.ready(generation).await.unwrap();
    b.ready(generation).await.unwrap();
    a.concede(a.read().await.unwrap().unwrap().revision)
        .await
        .unwrap();
    // Saved with history and a replay, like any game.
    for viewer in [0, 1] {
        let access = format!("fixture-{viewer}");
        let history = download::history(&address, &access, None).await.unwrap();
        assert!(history.iter().any(|h| h["code"] == code.as_str()));
        let bytes = download::fetch(&address, &access, &code).await.unwrap();
        assert_eq!(download::Replay::open(&bytes).unwrap().details.seat, viewer);
    }
    // Marked beta, and never in the main records.
    let beta_db = &server.store.as_ref().unwrap().db;
    let marked = beta_db
        .query_one(
            "select (select beta from game_beta.matches where id=$1),
                    (select beta from game_beta.summaries where match_id=$1)",
            &[&code],
        )
        .await
        .unwrap();
    assert_eq!(
        (marked.get::<_, bool>(0), marked.get::<_, bool>(1)),
        (true, true)
    );
    let main_db = &main.store.as_ref().unwrap().db;
    let counted = main_db
        .query_one(
            "select (select count(*) from game.matches where id=$1)
                  + (select count(*) from game.summaries where match_id=$1)",
            &[&code],
        )
        .await
        .unwrap();
    assert_eq!(counted.get::<_, i64>(0), 0);
    // Neither login can read the other's records.
    assert!(
        beta_db
            .query("select 1 from game.matches", &[])
            .await
            .is_err()
    );
    assert!(
        main_db
            .query("select 1 from game_beta.matches", &[])
            .await
            .is_err()
    );
    task.abort();
    let _ = task.await;
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn postgres_replay_is_bound_to_the_signed_in_seat_after_key_expiry() {
    let server = account_server().await;
    let (addr, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let a = Seat::enter_with_program(&addr, game, example_list(), None, Some("fixture-0"))
        .await
        .unwrap();
    let code = a.code().to_owned();
    let b = Seat::enter_as(
        &addr,
        game,
        "test-green".into(),
        Some(code.clone()),
        Some(Program {
            program_name: "random".into(),
            level: "test".into(),
        }),
        Some("fixture-1"),
    )
    .await
    .unwrap();
    let generation = a.status().await.unwrap().generation;
    a.ready(generation).await.unwrap();
    b.ready(generation).await.unwrap();
    let history = || Request::History { before: None };
    let replay = |revision| Request::Replay {
        code: code.clone(),
        revision,
    };
    assert_eq!(
        server
            .handle(replay(0), Some(players()[0].clone()))
            .await
            .unwrap_err(),
        Status::NOT_FOUND
    );
    let mut rng = Rng::new(7);
    for _ in 0..8 {
        let p = a.read().await.unwrap().unwrap();
        let mover = [&a, &b][p.observation.view.decision_maker.unwrap()];
        mover
            .program_step(&mover.read().await.unwrap().unwrap(), &mut rng)
            .await
            .unwrap();
    }
    // A second preview of an immutable live frame needs no database wait.
    {
        let store = server.store.as_ref().unwrap();
        let preview = || store.old_reply(&server, &code, 0, 0);
        let first = preview().await.unwrap();
        let mut again = std::pin::pin!(preview());
        assert_eq!(
            futures_util::poll!(&mut again),
            std::task::Poll::Ready(Ok(first))
        );
    }
    b.concede(b.read().await.unwrap().unwrap().revision)
        .await
        .unwrap();
    let mut expected = [Vec::new(), Vec::new()];
    for seat in [&a, &b] {
        for rev in 0..=seat.read().await.unwrap().unwrap().revision {
            expected[seat.number()].push(seat.frame(rev).await.unwrap());
        }
    }
    task.abort();
    let _ = task.await;
    drop(server);
    let mut server = account_server().await;
    server.base += SEAT_LIFETIME_MS + 1;
    // Even an idle referee after a restart must age out old capabilities.
    server.tick().await.unwrap();
    drop(server);
    let server = account_server().await;
    let (_, task) = listen(&server, addr.parse::<SocketAddrV4>().unwrap().port()).await;
    assert!(a.read().await.is_err());
    assert_eq!(
        post(&a, json(&history()).unwrap()).await.status(),
        Status::UNAUTHORIZED
    );
    let fetch = |req: Request, who: usize| {
        a.client
            .post(&a.endpoint)
            .header("Content-Type", "application/json")
            .bearer_auth(format!("fixture-{who}"))
            .body(json(&req).unwrap())
            .send()
    };
    for (viewer, frames) in expected.iter().enumerate() {
        let history: Vec<serde_json::Value> = serde_json::from_slice(
            &fetch(history(), viewer)
                .await
                .unwrap()
                .bytes()
                .await
                .unwrap(),
        )
        .unwrap();
        let entry = history.iter().find(|g| g["code"] == code).unwrap();
        assert_eq!(entry["has_program_seat"], true);
        assert_eq!(entry["replay_available"], true);
        assert_eq!(entry["seat"], viewer);
        assert_eq!(entry["result"]["winner"], 0);
        if viewer == 1 {
            // The second player gets the same authorized frames after eviction.
            let store = server.store.as_ref().unwrap();
            let now = Instant::now();
            assert!(!store.release_idle_archive(now));
            assert!(store.release_idle_archive(now + Duration::from_secs(31)));
            assert!(!store.release_idle_archive(now + Duration::from_secs(32)));
        }
        for (rev, live) in frames.iter().enumerate() {
            let response = fetch(replay(rev as u64), viewer).await.unwrap();
            assert_eq!(response.status(), Status::OK);
            let value: serde_json::Value =
                serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
            assert_eq!(
                value,
                serde_json::json!({"last_revision":frames.len()-1,"position":live})
            );
        }
        assert_eq!(
            fetch(replay(frames.len() as u64), viewer)
                .await
                .unwrap()
                .status(),
            INVALID
        );
    }
    assert_eq!(
        fetch(replay(0), 2).await.unwrap().status(),
        Status::NOT_FOUND
    );
    assert_eq!(
        fetch(history(), 2)
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .as_ref(),
        b"[]"
    );
    let forged = serde_json::json!({"action":"replay","code":code,"revision":0,"seat":1});
    assert_eq!(
        a.client
            .post(&a.endpoint)
            .header("Content-Type", "application/json")
            .bearer_auth("fixture-0")
            .body(json(&forged).unwrap())
            .send()
            .await
            .unwrap()
            .status(),
        Status::BAD_REQUEST
    );
    task.abort();
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn accounted_storage_samples() {
    let server = account_server().await;
    let store = server.store.as_ref().unwrap();
    let owners = players();
    let mut sizes = [Vec::new(), Vec::new()];
    let mut writes = Vec::new();
    let mut codes = Vec::new();
    // Paired deals with identical choices isolate the cost of the program label.
    // Deterministic seeds exist only in this benchmark fixture.
    for (pack, decks) in [("onepiece-ruleset", ["test-red", "test-green"])] {
        for seed in [71, 79] {
            for (program, group) in sizes.iter_mut().enumerate() {
                let id = code().unwrap();
                let mut room = Room::new(
                    server.catalogs[0].game.clone(),
                    Manifest::new(&server.catalogs[0].game),
                    None,
                    (program == 1).then_some(1),
                    seed == 71,
                    0,
                )
                .unwrap();
                let key = Key {
                    code: id.clone(),
                    token: token().unwrap(),
                };
                for i in 0..2 {
                    let member = Member {
                        program_id: None,
                        owner: Some(owners[i].clone()),
                        digest: if i == 0 {
                            digest(&key.token)
                        } else {
                            digest(token().unwrap())
                        },
                        // Include both complete private recipes in the
                        // One Piece samples. Preserve original card order.
                        deck: if pack == "onepiece-ruleset" {
                            let game = &room.game;
                            let recipe = &game.decks[game.deck_index(decks[i]).unwrap()];
                            let mut cards: Vec<(String, u32)> = Vec::new();
                            for &index in &recipe.cards {
                                let id = &game.cards[index].id;
                                if let Some((_, n)) =
                                    cards.last_mut().filter(|(last, _)| last == id)
                                {
                                    *n += 1;
                                } else {
                                    cards.push((id.clone(), 1));
                                }
                            }
                            Deck::List { cards }
                        } else {
                            Deck::Registered(decks[i].into())
                        },
                        program: (program == 1 && i == 1).then_some(Program {
                            program_name: "random".into(),
                            level: "rookie".into(),
                        }),
                    };
                    room.join(i, member, 0).unwrap();
                }
                room.meta.ready = [true; 2];
                let now = server.now();
                room.meta.clock = Clock::new(room.meta.clock.view.timer, now);
                room.deal(seed).unwrap();
                store.commit(&id, None, &room, now).await.unwrap();
                let mut rng = Rng::new(19);
                while !room.ended() {
                    let mut next = room.clone();
                    let now = server.now();
                    next.advance(now).unwrap();
                    let seat = room.state.as_ref().unwrap().decision_maker().unwrap();
                    let p = room.streams[seat].frames.last().unwrap();
                    let menu = &p.observation.view.legal_choices;
                    let choice = menu[rng.below(menu.len() as u64) as usize];
                    let command = Command {
                        id: p.revision + 1,
                        revision: p.revision,
                        decision: Decision::Choose(choice),
                    };
                    next.play(seat, command, now, None).unwrap();
                    let start = Instant::now();
                    store.commit(&id, Some(&room), &next, now).await.unwrap();
                    writes.push(start.elapsed().as_micros());
                    room = next;
                    assert!(room.meta.private_revision < 5000);
                }
                let rebuilt = store.for_key(&server, &key, server.now()).await.unwrap();
                // The hosted referee retains only the last two live frames.
                // Check an older receipt, retry and replay against the full log.
                let mut hot = rebuilt.clone();
                hot.compact();
                let old = hot.streams[0]
                    .receipts
                    .values()
                    .min_by_key(|r| r.frame)
                    .unwrap();
                assert_eq!(hot.streams[0].frames.len(), HOT_FRAMES);
                assert_eq!(
                    hot.streams[0].frames.last(),
                    rebuilt.streams[0].frames.last()
                );
                for request in [
                    Request::Receipt {
                        key: key.clone(),
                        id: old.command.id,
                    },
                    Request::Play {
                        key: key.clone(),
                        command: old.command,
                    },
                    Request::Frame {
                        key: key.clone(),
                        revision: old.frame as u64,
                    },
                ] {
                    let n = hot.old_reply(0, &request).unwrap().unwrap();
                    let bytes = store.old_reply(&server, &id, 0, n).await.unwrap();
                    assert_eq!(
                        bytes,
                        json(rebuilt.streams[0].frames[old.frame].as_ref()).unwrap()
                    );
                }
                let mut changed = old.command;
                changed.revision += 1;
                assert_eq!(
                    hot.old_reply(
                        0,
                        &Request::Play {
                            key: key.clone(),
                            command: changed
                        }
                    ),
                    Err(Status::CONFLICT)
                );
                for i in 0..2 {
                    assert_eq!(rebuilt.streams[i].frames, room.streams[i].frames);
                    let last = rebuilt.streams[i].frames.last().unwrap();
                    let expected = (program == 0 && seed == 71)
                        .then(|| expected_reveal(room.state.as_ref().unwrap(), i));
                    assert_eq!(last.post_game_reveal, expected);
                    assert_no_deal(&json(last.as_ref()).unwrap());
                    if program == 0 && pack == "onepiece-ruleset" {
                        for revision in [0, last.revision] {
                            let reply = server
                                .handle(
                                    Request::Replay {
                                        code: id.clone(),
                                        revision,
                                    },
                                    Some(owners[i].clone()),
                                )
                                .await
                                .unwrap();
                            assert_no_deal(&reply);
                            let envelope: serde_json::Value =
                                serde_json::from_slice(&reply).unwrap();
                            assert_eq!(envelope["last_revision"], last.revision);
                            let actual: Position =
                                serde_json::from_value(envelope["position"].clone()).unwrap();
                            assert_eq!(&actual, room.streams[i].frames[revision as usize].as_ref());
                        }
                    }
                }
                let pulled = store.record(&server, &id, None, &owners[0]).await;
                if room.meta.program_seat.is_some() {
                    let full: PostGameRecord = serde_json::from_slice(&pulled.unwrap()).unwrap();
                    let played = full.rebuild_with(&server.catalogs[0].game).unwrap();
                    let original = room.state.as_ref().unwrap();
                    assert_eq!(
                        played.state(played.steps()).unwrap().replay(),
                        original.replay()
                    );
                    for seat in 0..2 {
                        let (obs, reveals) = played.frame(played.steps(), seat).unwrap();
                        assert_eq!(obs.view, original.observe(seat).view);
                        assert_eq!(reveals, room.streams[seat].frames.last().unwrap().reveals);
                    }
                } else {
                    assert_eq!(pulled.unwrap_err(), Status::NOT_FOUND);
                }
                let row = store
                    .db
                    .query_one(
                        "select pg_column_size(m),count(*),sum(pg_column_size(c))
                     from game.matches m join game.commands c on m.id=c.match_id
                     where m.id=$1 and m.finished_at is not null group by m.id",
                        &[&id],
                    )
                    .await
                    .unwrap();
                let header: i32 = row.get(0);
                let moves: i64 = row.get(1);
                let bytes: i64 = row.get(2);
                assert_eq!(moves, room.meta.private_revision as i64);
                let total = bytes + i64::from(header);
                println!(
                    "SAMPLE {pack} seed={seed} program={program} rows={} header={header} commands={bytes} bytes={total}",
                    moves + 1
                );
                group.push(total);
                codes.push(id);
            }
        }
    }
    for (program, group) in sizes.iter_mut().enumerate() {
        group.sort();
        println!(
            "SUMMARY program={program} games={} median={} max={}",
            group.len(),
            (group[group.len() / 2 - 1] + group[group.len() / 2]) as f64 / 2.,
            group.last().unwrap()
        );
    }
    writes.sort();
    let row = store
        .db
        .query_one(
            "select pg_total_relation_size('game.matches')+pg_total_relation_size('game.commands'),
         (select count(*) from game.matches where id=any($1)),
         (select count(*) from game.commands where match_id=any($1))",
            &[&codes],
        )
        .await
        .unwrap();
    println!(
        "SAMPLE_TOTAL matches={} commands={} allocated={} write_median_us={} write_p95_us={}",
        row.get::<_, i64>(1),
        row.get::<_, i64>(2),
        row.get::<_, i64>(0),
        writes[writes.len() / 2],
        writes[writes.len() * 95 / 100]
    );
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn postgres_checks_transport_and_recovers_ready_and_clock_checkpoints() {
    let url = std::env::var("TCGGYM_TEST_DATABASE_URL").unwrap();
    let server = || Server::public_packs().unwrap().loopback_test();
    assert!(
        server()
            .postgres(&url.replace("require", "disable"), None)
            .await
            .is_err()
    );
    assert!(server().postgres(&url, None).await.is_err()); // untrusted local CA
    assert!(
        server()
            .postgres(&url.replace("tcggym_referee", "postgres"), None)
            .await
            .is_err()
    );
    let server = account_server().await;
    let store = server.store.as_ref().unwrap();
    let tls = store
        .db
        .query_one(
            "select ssl from pg_stat_ssl where pid=pg_backend_pid()",
            &[],
        )
        .await
        .unwrap();
    assert!(tls.get::<_, bool>(0));
    let (address, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let a = Seat::enter_as(
        &address,
        game,
        "test-red".into(),
        None,
        None,
        Some("fixture-0"),
    )
    .await
    .unwrap();
    let b = Seat::enter_as(
        &address,
        game,
        "test-green".into(),
        Some(a.code().into()),
        None,
        Some("fixture-1"),
    )
    .await
    .unwrap();
    let s = a.status().await.unwrap();
    let configured = a
        .configure(
            s.generation,
            "test-red".into(),
            Timer::Custom { minutes: 17 },
        )
        .await
        .unwrap();
    let ready = a.ready(configured.generation).await.unwrap();
    task.abort();
    let _ = task.await;
    drop(server);
    let mut server = account_server().await;
    let read = |seat: &Seat| Request::Status {
        key: seat.admission.key.clone(),
    };
    let restored: RoomStatus =
        serde_json::from_slice(&server.handle(read(&a), None).await.unwrap()).unwrap();
    assert_eq!(ready, restored);
    server
        .handle(
            Request::Ready {
                chosen_program: None,
                key: b.admission.key.clone(),
                manifest: restored.manifest,
                generation: restored.generation,
            },
            None,
        )
        .await
        .unwrap();
    server.base += 12_000;
    server.tick().await.unwrap();
    let checkpoint = server.rooms.lock().await[a.code()].meta.clock.view.clone();
    assert!(checkpoint.paused);
    assert_eq!(checkpoint.elapsed_ms, 5000);
    drop(server);
    let server = account_server().await;
    // The round resumes where it stopped and the restart refunds reconnect grace.
    assert!(checkpoint.grace_ms.iter().any(|&g| g < 90_000));
    assert_eq!(
        server.rooms.lock().await[a.code()].meta.clock.view,
        ClockView {
            grace_ms: [90_000; 2],
            ..checkpoint
        }
    );
    let mut id = a.admission.key.clone();
    id.token = token().unwrap();
    assert_eq!(
        server
            .handle(Request::Read { key: id }, None)
            .await
            .unwrap_err(),
        Status::FORBIDDEN
    );
    server
        .handle(
            Request::Play {
                key: a.admission.key.clone(),
                command: Command {
                    id: 1,
                    revision: 0,
                    decision: Decision::Concede,
                },
            },
            None,
        )
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn only_the_selected_program_can_pull_the_finished_record() {
    let mut server = account_server().await;
    let (addr, mut task) = listen(&server, 0).await;
    let label = || Program {
        program_name: "same".into(),
        level: "rookie".into(),
    };
    let human = "fixture-0";
    let program_access = "fixture-3";
    let other = "fixture-4";
    let pack = "onepiece-ruleset";
    for ending in ["conceded", "abandoned", "time ran out", "normal"] {
        let game = server.game(pack).unwrap();
        let (person, mut program) = if ending == "abandoned" {
            let program = Seat::enter_as(
                &addr,
                game,
                "test-green".into(),
                None,
                Some(label()),
                Some(program_access),
            )
            .await
            .unwrap();
            let person = Seat::enter_deck(
                &addr,
                game,
                example_list(),
                Some(program.code().into()),
                None,
                Some(human),
            )
            .await
            .unwrap();
            (person, program)
        } else {
            let options = |has_program_seat| RoomOptions {
                rewind: ending == "normal",
                has_program_seat,
                ..Default::default()
            };
            let person = Seat::enter_room(
                &addr,
                game,
                example_list(),
                None,
                None,
                Some(human),
                options(true),
            )
            .await
            .unwrap();
            let program = Seat::enter_room(
                &addr,
                game,
                Deck::Registered("test-green".into()),
                Some(person.code().into()),
                Some(label()),
                Some(program_access),
                options(false),
            )
            .await
            .unwrap();
            (person, program)
        };
        let id = person.code().to_owned();
        let setup = person.status().await.unwrap();
        assert_eq!(setup.program_id.as_deref(), Some("sample-4"));
        assert!(program.status().await.unwrap().program_id.is_none());
        let gen1 = setup.generation;
        assert!(
            person
                .ready_with_program(gen1, "sample-5".into(), Some(human))
                .await
                .is_err()
        );
        assert!(
            person
                .ready_with_program(gen1, "sample-4".into(), Some(other))
                .await
                .is_err()
        );
        assert!(
            program
                .ready_with_program(gen1, "sample-4".into(), Some(program_access))
                .await
                .is_err()
        );
        person
            .ready_with_program(gen1, "sample-4".into(), Some(human))
            .await
            .unwrap();
        assert!(
            program
                .post_game_record(Some(program_access))
                .await
                .is_err()
        );
        program.ready(gen1).await.unwrap();
        person.show_message(human, chat(11)).await.unwrap();
        assert_eq!(
            program.status().await.unwrap().messages[0].message,
            chat(11)
        );
        let mut rng = Rng::new(42);
        for step in 0..5000 {
            let p = person.read().await.unwrap().unwrap();
            if p.finished() {
                break;
            }
            if step == 4 {
                program
                    .show_message(program_access, chat(12))
                    .await
                    .unwrap();
                assert!(person.post_game_record(Some(human)).await.is_err());
                assert!(
                    program
                        .post_game_record(Some(program_access))
                        .await
                        .is_err()
                );
                match ending {
                    "conceded" => {
                        person.concede(p.revision).await.unwrap();
                        break;
                    }
                    "abandoned" => {
                        person.abandon(p.revision).await.unwrap();
                        break;
                    }
                    "time ran out" => {
                        let mut rooms = server.rooms.lock().await;
                        let clock = &mut rooms.get_mut(&id).unwrap().meta.clock.view;
                        clock.timer = Timer::Store;
                        clock.elapsed_ms = Timer::Store.duration_ms().unwrap() + 300_000;
                        drop(rooms);
                        server.tick().await.unwrap();
                        // A pending choice must resolve before scoring.
                        continue;
                    }
                    _ => {}
                }
            }
            let mover = if p.observation.view.decision_maker == Some(person.number()) {
                &person
            } else {
                &program
            };
            mover
                .program_step(&mover.read().await.unwrap().unwrap(), &mut rng)
                .await
                .unwrap();
        }
        let expected = server.rooms.lock().await[&id]
            .state
            .as_ref()
            .unwrap()
            .replay();
        assert!(person.read().await.unwrap().unwrap().finished());
        if ending == "conceded" {
            task.abort();
            let _ = task.await;
            drop(server);
            server = account_server().await;
            task = listen(&server, addr.parse::<SocketAddrV4>().unwrap().port())
                .await
                .1;
        }
        let request = |key| Request::PostGameRecord {
            code: id.clone(),
            key,
        };
        assert_eq!(
            server
                .handle(request(None), Some(players()[3].clone()))
                .await,
            Err(Status::FORBIDDEN)
        );
        assert!(program.post_game_record(Some(other)).await.is_err());
        assert!(person.post_game_record(Some(program_access)).await.is_err());
        let unsigned = json(&request(Some(program.admission.key.clone()))).unwrap();
        assert_eq!(
            post(&program, unsigned).await.status(),
            Status::UNAUTHORIZED
        );
        let bytes = json(
            &program
                .post_game_record(Some(program_access))
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            bytes,
            json(
                &program
                    .post_game_record(Some(program_access))
                    .await
                    .unwrap()
            )
            .unwrap()
        );
        let stale = program.admission.key.clone();
        program.replace_session().await.unwrap();
        assert_eq!(
            server
                .handle(request(Some(stale)), Some(players()[3].clone()))
                .await,
            Err(Status::FORBIDDEN)
        );
        assert_eq!(
            bytes,
            json(
                &program
                    .post_game_record(Some(program_access))
                    .await
                    .unwrap()
            )
            .unwrap()
        );
        let mut later = server.clone();
        later.base += SEAT_LIFETIME_MS + 1;
        assert_eq!(
            later
                .handle(
                    request(Some(program.admission.key.clone())),
                    Some(players()[3].clone())
                )
                .await,
            Err(Status::FORBIDDEN)
        );
        assert_eq!(
            later
                .handle(request(None), Some(players()[0].clone()))
                .await
                .unwrap(),
            bytes
        );
        let full = person.post_game_record(Some(human)).await.unwrap();
        assert_eq!(bytes, json(&full).unwrap());
        assert_eq!(
            bytes,
            server
                .handle(request(None), Some(players()[0].clone()))
                .await
                .unwrap()
        );
        let text = std::str::from_utf8(&bytes).unwrap();
        for private in [
            "digest",
            "rematch_code",
            "token",
            &players()[0],
            &players()[3],
        ] {
            assert!(!text.contains(private));
        }
        let replay = full.rebuild_with(&server.catalogs[0].game).unwrap();
        assert_eq!(replay.state(replay.steps()).unwrap().replay(), expected);
        if ending == "normal" {
            // Time a cold reconstruction separately from transport. Debug
            // replay on a loaded test host can exceed one client request.
            server.store.as_ref().unwrap().release_idle_archive(Instant::now() + Duration::from_secs(60));
            let start = Instant::now();
            let first = server.handle(
                Request::Download { code: id.clone(), offset: 0 },
                Some(players()[0].clone()),
            );
            tokio::time::timeout(Duration::from_secs(20), first).await.unwrap().unwrap();
            eprintln!("Cold download with rewind ({} steps): {:?}", replay.steps(), start.elapsed());
        }
        // Fetch and validate every chunk with the unchanged client timeout.
        let start = Instant::now();
        let downloaded = download::fetch(&addr, human, &id).await.unwrap();
        if ending == "normal" {
            eprintln!("Full download transfer and validation ({} bytes): {:?}", downloaded.len(), start.elapsed());
            save_download_fixture("both", &downloaded);
        }
        let file = download::Replay::open(&downloaded).unwrap();
        assert!(file.both_sides());
        assert_eq!(file.messages().unwrap(), replay.messages);
        assert_eq!(
            replay
                .messages
                .iter()
                .map(|m| m.revision)
                .collect::<Vec<_>>(),
            [0, 4]
        );
        assert_eq!(replay.messages[1].program_id.as_deref(), Some("sample-4"));
        assert_eq!(file.steps(), replay.steps());
        for seat in 0..2 {
            let lines = file.match_log(seat).unwrap().unwrap();
            assert!(!lines.is_empty());
            assert_eq!(lines, replay.match_logs.as_ref().unwrap()[seat]);
            let client = if seat == person.number() {
                &person
            } else {
                &program
            };
            let live = client.status().await.unwrap().match_log.unwrap();
            assert!(
                live.iter()
                    .zip(&lines)
                    .all(|(a, b)| a.text == b.text && a.seat == b.seat)
            );
            assert_eq!(live.len(), lines.len());
            for step in 0..=file.steps() {
                let frame = file.frame(step, seat).unwrap();
                let (observation, reveals) = replay.frame(step, seat).unwrap();
                assert_eq!(frame.observation, observation);
                assert_eq!(frame.reveals, reveals);
            }
        }
        let personal =
            download::Replay::open(&download::fetch(&addr, program_access, &id).await.unwrap())
                .unwrap();
        assert!(!personal.both_sides());
        assert!(personal.frame(0, person.number()).is_err());
        assert!(personal.match_log(person.number()).is_err());
        assert_eq!(
            personal.details.board["match_logs"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            personal.match_log(program.number()).unwrap(),
            program.status().await.unwrap().match_log
        );
        if ending != "normal" {
            assert_eq!(full.result["reason"], ending);
        } else {
            assert!(expected.final_result.is_some());
        }
        // An invitation or a previous choice is never a choice for a new deal.
        if ending == "conceded" {
            let p = person.rematch(Some(human)).await.unwrap();
            let b = program.rematch(Some(program_access)).await.unwrap();
            let g = p.status().await.unwrap().generation;
            p.ready(g).await.unwrap();
            b.ready(g).await.unwrap();
            b.concede(0).await.unwrap();
            let personal =
                download::Replay::open(&download::fetch(&addr, human, p.code()).await.unwrap())
                    .unwrap();
            assert!(!personal.both_sides());
            assert!(b.post_game_record(Some(program_access)).await.is_err());
            assert!(p.post_game_record(Some(human)).await.is_ok());
            assert!(
                p.ready_with_program(g, "sample-4".into(), Some(human))
                    .await
                    .is_err()
            );
        }
    }
    let game = server.game(pack).unwrap();
    let a = Seat::enter_as(&addr, game, "test-red".into(), None, None, Some(human))
        .await
        .unwrap();
    assert!(
        Seat::enter_as(
            &addr,
            game,
            "test-green".into(),
            Some(a.code().into()),
            None,
            Some(program_access)
        )
        .await
        .is_err()
    );
    let b = Seat::enter_as(
        &addr,
        game,
        "test-green".into(),
        Some(a.code().into()),
        None,
        Some("fixture-1"),
    )
    .await
    .unwrap();
    let g = a.status().await.unwrap().generation;
    a.ready(g).await.unwrap();
    b.ready(g).await.unwrap();
    b.concede(0).await.unwrap();
    assert!(a.post_game_record(Some(human)).await.is_err());
    assert!(b.post_game_record(Some("fixture-1")).await.is_err());
    assert!(a.post_game_record(Some(program_access)).await.is_err());
    assert!(a.frame(0).await.unwrap().observation.decks[1].is_none());
    task.abort();
}

#[tokio::test]
async fn admission_requires_the_hosts_version_and_format() {
    let server = Server::public_packs().unwrap().loopback_test();
    let variant = |id: &str| {
        server
            .catalogs
            .iter()
            .map(|c| &c.game)
            .find(|g| g.ruleset.deck_rules.default_format.as_deref() == Some(id))
            .unwrap()
    };
    let current = variant("standard-2026-11-27");
    let previous = variant("standard-2026-10-12");
    let (address, _task) = listen(&server, 0).await;
    let host = Seat::enter(&address, current, "test-red".into(), None)
        .await
        .unwrap();
    let required = Seat::room_manifest(&address, host.code(), None)
        .await
        .unwrap();
    assert_eq!(required, Manifest::new(current));
    let mut wrong = required.clone();
    wrong.pack_version = "0.0.1".into();
    assert!(server.matching_game(&wrong).is_none());
    let join = |game| {
        Seat::enter(
            &address,
            game,
            "test-green".into(),
            Some(host.code().into()),
        )
    };
    for other in [
        previous,
        variant("standard-2027-04-01"),
        variant("extra-2026-11-27"),
    ] {
        assert!(join(other).await.is_err());
    }
    join(current).await.unwrap();
}

// Two releases with the same pack ID and a second format that excludes
// one test card. Never change the shipped fixtures or their default deck.
fn alternate_files() -> Vec<(String, String)> {
    let mut files = one_piece_test_files().unwrap();
    for (path, text) in &mut files {
        if path == "manifest.json" {
            let mut manifest: serde_json::Value = serde_json::from_str(text).unwrap();
            manifest["pack_version"] = "0.2.0".into();
            manifest["online_rooms"] = true.into();
            *text = manifest.to_string();
        }
    }
    files.push((
        "formats/alternate.json".into(),
        r#"{"id":"alternate","version":"1","effective_on":"2026-01-01","banned":["TC-R01"],"restricted":[]}"#.into(),
    ));
    files
}

#[tokio::test]
async fn invite_pins_exact_version_and_validates_both_kinds_of_deck() {
    let base = one_piece_test_files().unwrap();
    let alternate = alternate_files();
    let server = Server::from_catalogs([base, alternate])
        .unwrap()
        .loopback_test();
    assert!(server.game("onepiece-ruleset").is_none());
    let (address, _) = listen(&server, 0).await;
    let game = &server
        .catalogs
        .iter()
        .find(|c| Manifest::new(&c.game).format_id() == Some("alternate"))
        .unwrap()
        .game;
    let enter =
        |deck, code, options| Seat::enter_room(&address, game, deck, code, None, None, options);
    let green = || Deck::Registered("test-green".into());
    let host = enter(green(), None, RoomOptions::default()).await.unwrap();
    let code = || Some(host.code().to_string());
    let required = Seat::room_manifest(&address, host.code(), None)
        .await
        .unwrap();
    assert_eq!(required.pack_version, "0.2.0");
    assert_eq!(required.format_id(), Some("alternate"));
    assert!(server.matching_game(&required).is_some());
    let mut unknown = required.clone();
    unknown.format = Some("missing".into());
    assert!(server.matching_game(&unknown).is_none());
    let originals: Vec<_> = server.catalogs.iter().filter(|c| c.original).collect();
    assert_eq!(originals.len(), 2);
    for catalog in originals {
        assert!(
            Seat::enter(&address, &catalog.game, "test-green".into(), code())
                .await
                .is_err()
        );
    }
    for red in [Deck::Registered("test-red".into()), example_list()] {
        assert!(enter(red, code(), RoomOptions::default()).await.is_err());
    }
    assert_eq!(
        Seat::room_manifest(&address, host.code(), None)
            .await
            .unwrap(),
        required
    );
    let guest = enter(green(), code(), RoomOptions::default())
        .await
        .unwrap();
    assert!(
        Seat::room_manifest(&address, host.code(), None)
            .await
            .is_err()
    );
    let setup = host.status().await.unwrap();
    assert_eq!(setup.manifest, required);
    assert!(
        guest
            .configure_deck(setup.generation, example_list(), Timer::Off)
            .await
            .is_err()
    );
    host.ready(setup.generation).await.unwrap();
    guest.ready(setup.generation).await.unwrap();
    let frame = host.read().await.unwrap().unwrap();
    assert_eq!(frame.observation.ruleset_version, required.rules_version);
    host.concede(frame.revision).await.unwrap();
    let next = guest.rematch(None).await.unwrap();
    assert_eq!(next.status().await.unwrap().manifest, required);
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn pinned_game_survives_restart_in_reversed_catalog_order() {
    let base = one_piece_test_files().unwrap();
    let other = alternate_files();
    let installed = |files| {
        let mut server = Server::from_catalogs(files).unwrap();
        server.gate = Gate::Fixture(players());
        server
    };
    let server = open_postgres(installed([base.clone(), other.clone()]))
        .await
        .unwrap();
    let (address, task) = listen(&server, 0).await;
    let game = &server
        .catalogs
        .iter()
        .find(|c| Manifest::new(&c.game).format_id() == Some("alternate"))
        .unwrap()
        .game;
    let enter = |code, access| {
        Seat::enter_room(
            &address,
            game,
            Deck::Registered("test-green".into()),
            code,
            None,
            Some(access),
            RoomOptions::default(),
        )
    };
    let a = enter(None, "fixture-0").await.unwrap();
    let b = enter(Some(a.code().into()), "fixture-1").await.unwrap();
    let setup = a.status().await.unwrap();
    a.ready(setup.generation).await.unwrap();
    b.ready(setup.generation).await.unwrap();
    let before = wire(&a).await;
    task.abort();
    let _ = task.await;
    drop(server);
    assert!(
        open_postgres(Server::public_packs().unwrap().loopback_test())
            .await
            .is_err()
    );
    let server = open_postgres(installed([other, base])).await.unwrap();
    let (_, task) = listen(&server, address.parse::<SocketAddrV4>().unwrap().port()).await;
    assert_eq!(wire(&a).await, before);
    assert_eq!(b.status().await.unwrap().manifest, setup.manifest);
    b.concede(0).await.unwrap();
    let rooms = server.rooms.lock().await;
    let room = &rooms[a.code()];
    let game = room.state.as_ref().unwrap().game();
    assert_eq!(
        game.decks[game.deck_index("test-green").unwrap()].format,
        setup.manifest.format
    );
    drop(rooms);
    let replay = download::fetch(&address, "fixture-0", a.code())
        .await
        .unwrap();
    assert_eq!(
        download::Replay::open(&replay).unwrap().details.manifest,
        setup.manifest
    );
    task.abort();
}

#[tokio::test]
async fn hosted_limits_reserve_the_second_seat_and_keep_existing_games_live() {
    let mut server = Server::public_packs().unwrap();
    assert!(server.clone().hosted(25, 96, 50).is_err());
    server.gate = Gate::Fixture(vec!["a".into(), "b".into(), "c".into()]);
    server.hosted = true;
    server.max_rooms = 1;
    let (address, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let enter =
        |token, code| Seat::enter_as(&address, game, "test-green".into(), code, None, Some(token));
    let mut host = enter("fixture-0", None).await.unwrap();
    assert!(
        enter("fixture-2", None)
            .await
            .err()
            .unwrap()
            .contains("queue")
    );
    let guest = enter("fixture-1", Some(host.code().into())).await.unwrap();
    let generation = guest.status().await.unwrap().generation;
    host.ready(generation).await.unwrap();
    guest.ready(generation).await.unwrap();
    let before = wire(&host).await;
    assert!(enter("fixture-0", None).await.is_err());
    host.replace_session().await.unwrap();
    assert_eq!(wire(&host).await, before);
    host.concede(0).await.unwrap();
    assert!(guest.read().await.unwrap().unwrap().finished());
    assert!(enter("fixture-0", None).await.is_err());
    enter("fixture-2", None).await.unwrap();
    task.abort();
}

#[test]
fn only_known_terms_flow_versions_share_on_plain_ready() {
    for version in [
        None,
        Some("unknown"),
        Some("0.3.4-beta.1"),
        Some("0.2.3"),
        Some("0.3.3"),
    ] {
        assert!(!Target::shares_on_ready(version));
    }
    for version in ["0.3.4", "0.3.10", "0.4.0", "1.0.0"] {
        assert!(Target::shares_on_ready(Some(version)));
    }
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn older_named_invitations_require_signed_sharing_even_on_rematch() {
    let server = account_server().await;
    let (addr, _task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let person = "fixture-0";
    let account = "fixture-3";
    let target = "sample-4";
    for version in [Some("0.3.3"), None] {
        let (client, endpoint) = connection(&addr).unwrap();
        let manifest = Manifest::new(game);
        let admission = with_access(
            &client,
            &endpoint,
            Request::Enter {
                rewind: false,
                rewind_limit: None,
                app_version: version.map(str::to_owned),
                requested_program: Some(target.into()),
                has_program_seat: true,
                post_game_reveal: None,
                manifest: manifest.clone(),
                deck: example_list(),
                code: None,
                program: None,
            },
            Some(person),
        )
        .await
        .unwrap();
        let creator = Seat {
            client,
            endpoint,
            admission,
            targeted: true,
            manifest,
            next: AtomicU64::new(1),
            #[cfg(feature = "host")]
            events: Default::default(),
        };
        let program = Seat::enter_as(
            &addr,
            game,
            "test-green".into(),
            Some(creator.code().into()),
            Some(Program {
                program_name: "sample".into(),
                level: "one".into(),
            }),
            Some(account),
        )
        .await
        .unwrap();
        let generation = creator.status().await.unwrap().generation;
        creator
            .ready_with_program(generation, target.into(), Some(person))
            .await
            .unwrap();
        assert_eq!(
            program.status().await.unwrap().chosen_by,
            Some(players()[0].clone())
        );
        program.ready(generation).await.unwrap();
        creator.concede(0).await.unwrap();
        program.post_game_record(Some(account)).await.unwrap();

        // A legacy client cannot start an unshared named rematch.
        let creator = creator.rematch(Some(person)).await.unwrap();
        let program = program.rematch(Some(account)).await.unwrap();
        let generation = creator.status().await.unwrap().generation;
        assert!(creator.ready(generation).await.is_err());
        assert!(!program.ready(generation).await.unwrap().started);
        creator
            .ready_with_program(generation, target.into(), Some(person))
            .await
            .unwrap();
        creator.concede(0).await.unwrap();
        program.post_game_record(Some(account)).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn only_registered_inbox_polls_mark_a_program_online_for_thirty_seconds() {
    let mut server = account_server().await;
    let (address, _task) = listen(&server, 0).await;
    let online = || Seat::online_programs(&address, "fixture-0");
    assert!(Seat::online_programs(&address, "").await.is_err());
    assert!(Seat::program_invites(&address, "fixture-0").await.is_err());
    assert!(online().await.unwrap().is_empty());
    Seat::program_invites(&address, "fixture-3").await.unwrap();
    assert_eq!(online().await.unwrap(), ["sample-4"]);
    server.base += 30_000;
    let expired = server
        .handle(Request::OnlinePrograms, Some(players()[0].clone()))
        .await
        .unwrap();
    assert_eq!(expired, b"[]");
    assert!(
        Seat::programs(&address, "fixture-0")
            .await
            .unwrap()
            .contains(&"sample-4".to_owned())
    );
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn targeted_program_invites_bind_the_vacancy_and_share_on_either_ready_request() {
    let mut server = account_server().await;
    server.base += 700_000;
    let (addr, _task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let person = "fixture-0";
    let account = "fixture-3";
    let other = "fixture-4";
    let target = "sample-4";
    let create = |who, requested: &str, has_program_seat| {
        Seat::enter_room(
            &addr,
            game,
            example_list(),
            None,
            None,
            Some(who),
            RoomOptions {
                has_program_seat,
                requested_program: Some(requested.to_owned()),
                ..Default::default()
            },
        )
    };
    let join = |code: String, who| {
        Seat::enter_as(
            &addr,
            game,
            "test-green".into(),
            Some(code),
            Some(Program {
                program_name: "same".into(),
                level: "one".into(),
            }),
            Some(who),
        )
    };
    assert!(
        Seat::programs(&addr, person)
            .await
            .unwrap()
            .contains(&target.to_owned())
    );
    assert!(create(person, "unknown", true).await.is_err());
    assert!(create(person, target, false).await.is_err());
    assert!(create(other, target, true).await.is_err());
    let a = create(person, target, true).await.unwrap();
    let code = a.code().to_string();
    assert!(Seat::program_invites(&addr, person).await.is_err());
    assert!(Seat::program_invites(&addr, "").await.is_err());
    assert!(
        Seat::program_invites(&addr, other)
            .await
            .unwrap()
            .is_empty()
    );
    let invites = Seat::program_invites(&addr, account).await.unwrap();
    assert_eq!(
        invites,
        vec![ProgramInvite {
            session_id: None,
            program_deck: None,
            timer: None,
            rewind: false,
            rewind_limit: Some(0),
            invite_status: None,
            code: code.clone(),
            public_id: players()[0].clone(),
            manifest: Manifest::new(game)
        }]
    );
    let raw = server
        .handle(Request::ProgramInvites, Some(players()[3].clone()))
        .await
        .unwrap();
    assert_eq!(raw, json(&invites).unwrap());
    assert!(join(code.clone(), other).await.is_err());
    assert!(join(code.clone(), person).await.is_err());
    let queued = InviteStatus::Queued {
        position: std::num::NonZeroU32::new(2),
        message: Some("In line".to_owned()),
        action: None,
    };
    let update = |token, code: String, status| Seat::set_invite_status(&addr, token, code, status);
    assert!(update("", code.clone(), queued.clone()).await.is_err());
    assert!(update(person, code.clone(), queued.clone()).await.is_err());
    assert!(update(other, code.clone(), queued.clone()).await.is_err());
    let before = a.status().await.unwrap();
    assert!(before.invite_status.is_none());
    assert!(
        serde_json::to_value(&before)
            .unwrap()
            .get("invite_status")
            .is_none()
    );
    update(account, code.clone(), queued.clone()).await.unwrap();
    let waiting = a.status().await.unwrap();
    assert_eq!(waiting.invite_status, Some(queued.clone()));
    assert_eq!(waiting.generation, before.generation);
    update(account, code.clone(), queued.clone()).await.unwrap();
    assert_eq!(
        Seat::program_invites(&addr, account).await.unwrap()[0].invite_status,
        Some(queued.clone())
    );
    // Fix the update time so this test is independent of machine speed.
    server
        .rooms
        .lock()
        .await
        .get_mut(&code)
        .unwrap()
        .meta
        .target
        .as_mut()
        .unwrap()
        .reply
        .as_mut()
        .unwrap()
        .0 = u64::MAX;
    assert_eq!(
        server
            .handle(
                Request::SetInviteStatus {
                    code: code.clone(),
                    status: InviteStatus::Queued {
                        position: None,
                        message: Some("Waiting.".into()),
                        action: None
                    }
                },
                Some(players()[3].clone())
            )
            .await,
        Err(Status::TOO_MANY_REQUESTS)
    );
    server
        .rooms
        .lock()
        .await
        .get_mut(&code)
        .unwrap()
        .meta
        .target
        .as_mut()
        .unwrap()
        .reply
        .as_mut()
        .unwrap()
        .0 = 0;
    update(
        account,
        code.clone(),
        InviteStatus::Queued {
            position: None,
            message: Some("Waiting.".into()),
            action: None,
        },
    )
    .await
    .unwrap();
    let mut b = join(code.clone(), account).await.unwrap();
    assert!(update(account, code.clone(), queued.clone()).await.is_err());
    assert!(a.status().await.unwrap().invite_status.is_none());
    assert!(b.status().await.unwrap().invite_status.is_none());
    assert!(
        Seat::program_invites(&addr, account)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(join(code.clone(), account).await.is_err());
    let generation = b.status().await.unwrap().generation;
    a.ready(generation).await.unwrap();
    assert_eq!(
        b.status().await.unwrap().chosen_by,
        Some(players()[0].clone())
    );
    // Repeated plain Ready is idempotent.
    a.ready(generation).await.unwrap();
    let generation = a
        .configure_deck(generation, example_list(), Timer::Off)
        .await
        .unwrap()
        .generation;
    assert!(
        a.ready_with_program(generation, target.into(), Some(other))
            .await
            .is_err()
    );
    let signed = a
        .ready_with_program(generation, target.into(), Some(person))
        .await
        .unwrap();
    assert!(signed.chosen_by.is_none());
    assert_eq!(
        b.status().await.unwrap().chosen_by,
        Some(players()[0].clone())
    );
    let old = b.admission.key.clone();
    b.replace_session().await.unwrap();
    assert!(
        server
            .handle(Request::Status { key: old }, None)
            .await
            .is_err()
    );
    assert_eq!(
        b.status().await.unwrap().chosen_by,
        Some(players()[0].clone())
    );
    let new = a
        .configure_deck(generation, example_list(), Timer::Off)
        .await
        .unwrap()
        .generation;
    assert!(
        a.ready_with_program(generation, target.into(), Some(person))
            .await
            .is_err()
    );
    assert!(b.status().await.unwrap().chosen_by.is_none());
    a.ready_with_program(new, target.into(), Some(person))
        .await
        .unwrap();
    server
        .rooms
        .lock()
        .await
        .get_mut(&code)
        .unwrap()
        .meta
        .ready_until = Some(0);
    let next = a.status().await.unwrap().invite.unwrap();
    assert_ne!(next, code);
    assert!(b.status().await.is_err());
    assert!(
        Seat::program_invites(&addr, account)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(join(next.clone(), other).await.is_err());
    let b = join(next, account).await.unwrap();
    let status = b.status().await.unwrap();
    assert!(status.chosen_by.is_none());
    a.ready(status.generation).await.unwrap();
    b.ready(status.generation).await.unwrap();
    assert!(a.cancel_invite().await.is_err());
    assert!(b.post_game_record(Some(account)).await.is_err());
    a.show_message(person, chat(1)).await.unwrap();
    a.concede(0).await.unwrap();
    assert!(b.post_game_record(Some(other)).await.is_err());
    let record = b.post_game_record(Some(account)).await.unwrap();
    assert_eq!(record.messages().unwrap()[0].message, chat(1));
    assert!(!record.seed.is_empty() && !record.commands.is_empty());
    assert_eq!(record.decks[0], example_list());
    assert_eq!(record.decks[1], Deck::Registered("test-green".into()));

    let second = b.rematch(Some(account)).await.unwrap();
    let first = a.rematch(Some(person)).await.unwrap();
    let generation = first.status().await.unwrap().generation;
    second.ready(generation).await.unwrap();
    assert!(second.status().await.unwrap().chosen_by.is_none());
    first.ready(generation).await.unwrap();
    assert_eq!(
        second.status().await.unwrap().chosen_by,
        Some(players()[0].clone())
    );
    first.concede(0).await.unwrap();
    second.post_game_record(Some(account)).await.unwrap();

    let declined = create(person, target, true).await.unwrap();
    let refusal = InviteStatus::Declined {
        reason: DeclineReason::NotInvited,
        component: None,
        message: Some("Invitation needed.".into()),
        action: None,
    };
    update(account, declined.code().into(), refusal.clone())
        .await
        .unwrap();
    assert_eq!(
        declined.status().await.unwrap().invite_status,
        Some(refusal.clone())
    );
    update(account, declined.code().into(), refusal.clone())
        .await
        .unwrap();
    assert!(
        Seat::program_invites(&addr, account)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        declined.status().await.unwrap().invite_status,
        Some(refusal.clone())
    );
    assert!(join(declined.code().into(), account).await.is_err());
    assert!(
        update(account, declined.code().into(), queued.clone())
            .await
            .is_err()
    );
    declined.cancel_invite().await.unwrap();
    assert!(
        Seat::program_invites(&addr, account)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(declined.status().await.is_err());

    let a = create(person, target, true).await.unwrap();
    update(account, a.code().into(), queued.clone())
        .await
        .unwrap();
    a.cancel_invite().await.unwrap();
    assert!(join(a.code().into(), account).await.is_err());
    assert!(
        update(account, a.code().into(), queued.clone())
            .await
            .is_err()
    );
    let a = create(person, target, true).await.unwrap();
    update(account, a.code().into(), queued.clone())
        .await
        .unwrap();
    server
        .rooms
        .lock()
        .await
        .get_mut(a.code())
        .unwrap()
        .meta
        .changed = 0;
    assert!(
        Seat::program_invites(&addr, account)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(join(a.code().into(), account).await.is_err());
    assert!(
        update(account, a.code().into(), queued.clone())
            .await
            .is_err()
    );
    assert!(a.status().await.is_err());
    server.tick().await.unwrap();

    // Exercise the inbox bound without consuming 26 durable room slots.
    let pending = create(person, target, true).await.unwrap();
    {
        let mut rooms = server.rooms.lock().await;
        let room = rooms.remove(pending.code()).unwrap();
        // Final declines must be removed before sorting and taking 25.
        for n in 0..30 {
            let mut copy = room.clone();
            let t = copy.meta.target.as_mut().unwrap();
            t.created = 0;
            t.reply = Some((0, refusal.clone()));
            copy.meta.invite = Some(format!("decline-{n}"));
            rooms.insert(format!("slot-decline-{n}"), copy);
        }
        for n in (0..26).rev() {
            let mut copy = room.clone();
            copy.meta.target.as_mut().unwrap().created = n;
            copy.meta.invite = Some(format!("slot-{n}"));
            rooms.insert(format!("slot-{n}"), copy);
        }
        rooms.insert(pending.code().into(), room);
    }
    let inbox = Seat::program_invites(&addr, account).await.unwrap();
    assert_eq!(inbox.len(), 25);
    for (n, invite) in inbox.iter().enumerate() {
        assert_eq!(invite.code, format!("slot-{n}"));
    }
    server
        .rooms
        .lock()
        .await
        .retain(|id, _| !id.starts_with("slot-"));
    pending.cancel_invite().await.unwrap();

    let a = create(person, target, true).await.unwrap();
    let b = join(a.code().into(), account).await.unwrap();
    b.ready(b.status().await.unwrap().generation).await.unwrap();
    server
        .rooms
        .lock()
        .await
        .get_mut(a.code())
        .unwrap()
        .meta
        .ready_until = Some(0);
    let replacement = b.status().await.unwrap().invite.unwrap();
    assert!(
        Seat::program_invites(&addr, account)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(a.status().await.is_err());
    let c = Seat::enter_as(
        &addr,
        game,
        "test-red".into(),
        Some(replacement),
        None,
        Some("fixture-1"),
    )
    .await
    .unwrap();
    assert!(b.status().await.unwrap().chosen_by.is_none());
    let generation = c.status().await.unwrap().generation;
    c.ready_with_program(generation, target.into(), Some("fixture-1"))
        .await
        .unwrap();
    assert_eq!(
        b.status().await.unwrap().chosen_by,
        Some(players()[1].clone())
    );
}

#[tokio::test]
async fn open_play_limits_rooms_per_account_and_queues_with_a_clear_message() {
    let mut server = Server::public_packs().unwrap();
    // Fixture accounts stand in for any signed-in account: no invitation exists.
    server.gate = Gate::Fixture(vec!["a".into(), "b".into()]);
    server.hosted = true;
    server.max_rooms = 4;
    let (address, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let enter = |token| Seat::enter_as(&address, game, "test-green".into(), None, None, token);
    let mut held = vec![];
    for _ in 0..limits::OPEN_ROOMS_PER_ACCOUNT {
        held.push(enter(Some("fixture-0")).await.unwrap());
    }
    assert_eq!(
        enter(Some("fixture-0")).await.err().unwrap(),
        "Too many requests from this account or network. Wait a minute and try again."
    );
    held.push(enter(Some("fixture-1")).await.unwrap());
    assert_eq!(enter(Some("fixture-1")).await.err().unwrap(), crate::QUEUED);
    assert_eq!(
        enter(None).await.err().unwrap(),
        "Online play isn't available for this account. Check your account in Settings."
    );
    task.abort();
}

#[tokio::test]
async fn only_creator_status_keeps_a_queued_invite_until_one_hour() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, task) = listen(&server, 0).await;
    let a = Seat::enter_room(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        Deck::Registered("test-red".into()),
        None,
        None,
        None,
        RoomOptions {
            has_program_seat: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let mut room = server.rooms.lock().await[a.code()].clone();
    task.abort();
    let created = room.meta.changed;
    let key = a.admission.key.clone();
    let status = || Request::Status { key: key.clone() };
    room.meta.target = Some(Target {
        shares_on_ready: false,
        id: "sample".into(),
        account: "registered".into(),
        person: "creator".into(),
        created,
        pending: true,
        reply: None,
    });
    room.request(0, status(), created + 400_000).unwrap();
    assert!(room.expired(created + 600_000));
    room.meta.target.as_mut().unwrap().reply = Some((
        created + 450_000,
        InviteStatus::Queued {
            position: None,
            message: Some("Waiting.".into()),
            action: None,
        },
    ));
    room.request(0, Request::Read { key: key.clone() }, created + 490_000)
        .unwrap();
    assert!(room.expired(created + 600_000));
    for i in 1..=7 {
        let now = created + 500_000 * i;
        assert!(!room.expired(now));
        room.request(0, status(), now).unwrap();
        if i == 1 {
            assert!(!room.expired(now + 599_999));
            assert!(room.expired(now + 600_000));
        }
    }
    assert!(!room.expired(created + 3_599_999));
    assert!(room.expired(created + 3_600_000));
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn hosted_program_quota_follows_registration_across_addresses_and_leaves_status_free() {
    let mut server = account_server().await;
    server.hosted = true;
    let (addr, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let a = Seat::enter_room(
        &addr,
        game,
        Deck::Registered("test-red".into()),
        None,
        None,
        Some("fixture-0"),
        RoomOptions {
            has_program_seat: true,
            requested_program: Some("sample-4".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let b = Seat::enter_as(
        &addr,
        game,
        "test-green".into(),
        Some(a.code().into()),
        Some(Program {
            program_name: "Sample".into(),
            level: "one".into(),
        }),
        Some("fixture-3"),
    )
    .await
    .unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let ask = |ip: &'static str, who: &'static str| {
        client
            .post(format!("http://{addr}{PATH}"))
            .header("Content-Type", "application/json")
            .header("Fly-Client-IP", ip)
            .bearer_auth(who)
            .body(serde_json::to_vec(&Request::ProgramInvites).unwrap())
            .send()
    };
    // Entry spent the first request. Changing address cannot reset the quota.
    for _ in 1..limits::PER_PROGRAM_PER_MINUTE {
        let reply = ask("192.0.2.30", "fixture-3").await.unwrap();
        assert_eq!(reply.status(), Status::OK);
        assert_eq!(reply.bytes().await.unwrap().as_ref(), b"[]");
    }
    assert_eq!(
        ask("192.0.2.31", "fixture-3").await.unwrap().status(),
        Status::TOO_MANY_REQUESTS
    );
    assert_eq!(
        ask("192.0.2.30", "fixture-4").await.unwrap().status(),
        Status::OK
    );
    assert_eq!(
        ask("192.0.2.30", "fixture-0").await.unwrap().status(),
        Status::FORBIDDEN
    );
    assert_eq!(b.status().await.unwrap().joined, [true; 2]);
    a.cancel_invite().await.unwrap();
    task.abort();
}

#[tokio::test]
async fn sign_in_checked_requests_are_limited_per_fly_client_address() {
    let mut server = Server::public_packs().unwrap();
    server.gate = Gate::Fixture(vec!["a".into()]);
    server.hosted = true;
    let (address, task) = listen(&server, 0).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let ask = |ip: &'static str| {
        client
            .post(format!("http://{address}{PATH}"))
            .header("Content-Type", "application/json")
            .header("Fly-Client-IP", ip)
            .bearer_auth("fixture-0")
            .body(serde_json::to_vec(&Request::Programs).unwrap())
            .send()
    };
    for _ in 0..limits::PER_IP_PER_MINUTE {
        assert_ne!(
            ask("192.0.2.7").await.unwrap().status(),
            Status::TOO_MANY_REQUESTS
        );
    }
    assert_eq!(
        ask("192.0.2.7").await.unwrap().status(),
        Status::TOO_MANY_REQUESTS
    );
    assert_ne!(
        ask("192.0.2.8").await.unwrap().status(),
        Status::TOO_MANY_REQUESTS
    );
    task.abort();
}

// Drive random legal choices through the referee until the player to move has
// no open effect question, so the round clock alone can end the game.
async fn play_to_open_choice(server: &Server, seats: &[Seat; 2], rng: &mut Rng) -> usize {
    let id = seats[0].code();
    loop {
        let (actor, choice, rev) = {
            let rooms = server.rooms.lock().await;
            let room = &rooms[id];
            let state = room.state.as_ref().unwrap();
            let actor = state.decision_maker().unwrap();
            let o = state.observe(actor);
            if o.view.prompt.is_none() && o.pending.is_empty() {
                return actor;
            }
            let frame = room.streams[actor].frames.last().unwrap();
            let legal = &frame.observation.view.legal_choices;
            (
                actor,
                legal[rng.below(legal.len() as u64) as usize],
                frame.revision,
            )
        };
        server
            .handle(
                Request::Play {
                    key: seats[actor].admission.key.clone(),
                    command: Command {
                        id: 5000 + rev,
                        revision: rev,
                        decision: Decision::Choose(choice),
                    },
                },
                None,
            )
            .await
            .unwrap();
    }
}

async fn read_as(server: &Server, seat: &Seat) -> Position {
    let body = server
        .handle(
            Request::Read {
                key: seat.admission.key.clone(),
            },
            None,
        )
        .await
        .unwrap();
    serde_json::from_slice::<Option<Position>>(&body)
        .unwrap()
        .unwrap()
}

fn live_rooms(rooms: &HashMap<String, Room>) -> usize {
    rooms.values().filter(|r| !r.ended()).count()
}

// The durable row, summary and command log must agree on a clock ending:
// one result, one summary and exactly one revision without a command.
async fn assert_recorded_timeout(server: &Server, id: &str, frame: &Position) {
    let db = &server.store.as_ref().unwrap().db;
    let row = db
        .query_one(
            "select m.result, m.revision, m.finished_at is not null, s.result,
                    (select max(revision) from game.commands c where c.match_id=m.id)
             from game.matches m join game.summaries s on s.match_id=m.id where m.id=$1",
            &[&id],
        )
        .await
        .unwrap();
    let result: serde_json::Value = row.get(0);
    assert_eq!(
        result,
        serde_json::to_value(frame.timeout.as_ref().unwrap()).unwrap()
    );
    assert_eq!(row.get::<_, serde_json::Value>(3), result);
    assert!(row.get::<_, bool>(2));
    let last_command = row.get::<_, Option<i32>>(4).unwrap_or(0);
    assert_eq!(row.get::<_, i32>(1), last_command + 1);
}

async fn restarted_pair(rng: &mut Rng, open: bool) -> ([Seat; 2], usize, ClockView) {
    let mut server = persistent().await;
    let (addr, task) = listen(&server, 0).await;
    let seats = pair(
        &addr,
        server.game("onepiece-ruleset").unwrap(),
        ["test-red", "test-green"],
    )
    .await;
    task.abort();
    let _ = task.await;
    let actor = if open {
        play_to_open_choice(&server, &seats, rng).await
    } else {
        server.rooms.lock().await[seats[0].code()]
            .state
            .as_ref()
            .unwrap()
            .decision_maker()
            .unwrap()
    };
    // Both players disappear before the restart and use up their grace.
    server.base += 120_000;
    server.tick().await.unwrap();
    let clock = server.rooms.lock().await[seats[0].code()]
        .meta
        .clock
        .view
        .clone();
    assert_eq!(clock.timer, Timer::Store);
    assert_eq!(clock.grace_ms[actor], 0);
    drop(server);
    (seats, actor, clock)
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn restored_game_keeps_its_clock_and_continues_when_both_players_return() {
    let mut rng = Rng::new(41);
    let (seats, actor, before) = restarted_pair(&mut rng, true).await;
    let id = seats[0].code();
    let mut server = persistent().await;
    server.rooms.lock().await.retain(|k, _| k == id);
    {
        let rooms = server.rooms.lock().await;
        let view = &rooms[id].meta.clock.view;
        // Remaining time resumes where it stopped; downtime is not charged.
        assert_eq!(view.timer, Timer::Store);
        assert_eq!(view.elapsed_ms, before.elapsed_ms);
        assert_eq!(view.spent_ms, before.spent_ms);
        // Both players get a fresh reconnect grace after a restart.
        assert_eq!(view.grace_ms, [90_000; 2]);
    }
    server.base += 60_000;
    server.tick().await.unwrap();
    let paused = server.rooms.lock().await[id].meta.clock.view.clone();
    assert!(paused.paused);
    assert_eq!(paused.elapsed_ms, before.elapsed_ms + 5_000);
    let mine = read_as(&server, &seats[actor]).await;
    let theirs = read_as(&server, &seats[1 - actor]).await;
    assert!(!mine.finished() && !theirs.finished());
    let status: RoomStatus = serde_json::from_slice(
        &server
            .handle(
                Request::Status {
                    key: seats[actor].admission.key.clone(),
                },
                None,
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(status.time_budget_ms.is_some());
    let next = server
        .handle(
            Request::Play {
                key: seats[actor].admission.key.clone(),
                command: Command {
                    id: 9_001,
                    revision: mine.revision,
                    decision: Decision::Choose(mine.observation.view.legal_choices[0]),
                },
            },
            None,
        )
        .await
        .unwrap();
    let next: Position = serde_json::from_slice(&next).unwrap();
    assert_eq!(next.revision, mine.revision + 1);
    assert!(!next.finished());
    server.base += 1_000;
    server.tick().await.unwrap();
    let running = server.rooms.lock().await[id].meta.clock.view.clone();
    assert!(running.elapsed_ms > paused.elapsed_ms);
    assert!(!server.rooms.lock().await[id].ended());
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn restored_game_nobody_returns_to_times_out_records_and_frees_its_room() {
    // At an open choice, and stuck on an effect question nobody will answer.
    for open in [true, false] {
        let mut rng = Rng::new(43);
        let (seats, _, _) = restarted_pair(&mut rng, open).await;
        let id = seats[0].code();
        let mut server = persistent().await;
        // Leftover games from other tests would time out alongside.
        server.rooms.lock().await.retain(|k, _| k == id);
        assert_eq!(live_rooms(&*server.rooms.lock().await), 1);
        for _ in 0..45 {
            server.base += 60_000;
            server.tick().await.unwrap();
        }
        let end = {
            let rooms = server.rooms.lock().await;
            assert!(rooms[id].ended(), "abandoned game must end (open={open})");
            assert_eq!(live_rooms(&rooms), 0);
            rooms[id].streams[0].frames.last().unwrap().clone()
        };
        let timeout = end.timeout.clone().unwrap();
        assert_eq!(timeout.reason, "time ran out");
        assert_eq!(timeout.cutoff, "Five minutes elapsed");
        assert_recorded_timeout(&server, id, &end).await;
        drop(server);
        // Finished games are not reloaded into a room slot, but both seats
        // still read the same recorded ending.
        let server = persistent().await;
        assert!(!server.rooms.lock().await.contains_key(id));
        for seat in &seats {
            let last = read_as(&server, seat).await;
            assert_eq!(last.timeout, Some(timeout.clone()));
            assert!(last.finished());
        }
    }
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn restored_game_with_one_returning_player_follows_the_normal_rules() {
    // The player not to move returns; the absent player's time runs out.
    let mut rng = Rng::new(47);
    let (seats, actor, _) = restarted_pair(&mut rng, true).await;
    let id = seats[0].code();
    let mut server = persistent().await;
    server.rooms.lock().await.retain(|k, _| k == id);
    let mut ended = None;
    for _ in 0..50 {
        server.base += 60_000;
        let pos = read_as(&server, &seats[1 - actor]).await;
        if pos.finished() {
            ended = Some(pos);
            break;
        }
        server.tick().await.unwrap();
    }
    let end = ended.expect("absent player's time must run out");
    let spent = server.rooms.lock().await[id].meta.clock.view.spent_ms;
    assert!(spent[actor] > spent[1 - actor]);
    assert_eq!(end.timeout.as_ref().unwrap().cutoff, "Five minutes elapsed");
    let stream0 = server.rooms.lock().await[id].streams[0]
        .frames
        .last()
        .unwrap()
        .clone();
    assert_recorded_timeout(&server, id, &stream0).await;
    drop(server);

    // The player to move returns and concedes; the other player wins.
    let (seats, actor, _) = restarted_pair(&mut rng, true).await;
    let id = seats[0].code();
    let server = persistent().await;
    let pos = read_as(&server, &seats[actor]).await;
    server
        .handle(
            Request::Play {
                key: seats[actor].admission.key.clone(),
                command: Command {
                    id: 9_002,
                    revision: pos.revision,
                    decision: Decision::Concede,
                },
            },
            None,
        )
        .await
        .unwrap();
    let result: serde_json::Value = server
        .store
        .as_ref()
        .unwrap()
        .db
        .query_one(
            "select s.result from game.summaries s where s.match_id=$1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(result["winner"], 1 - actor);
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn restored_untimed_game_ends_without_a_winner_when_abandoned() {
    let mut server = persistent().await;
    let (address, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let a = Seat::enter(&address, game, "test-red".into(), None)
        .await
        .unwrap();
    let b = Seat::enter(&address, game, "test-green".into(), Some(a.code().into()))
        .await
        .unwrap();
    let s = a.status().await.unwrap();
    let c = a
        .configure(s.generation, "test-red".into(), Timer::Off)
        .await
        .unwrap();
    a.ready(c.generation).await.unwrap();
    b.ready(c.generation).await.unwrap();
    task.abort();
    let _ = task.await;
    let id = a.code().to_owned();
    server.base += 60_000;
    server.tick().await.unwrap();
    drop(server);
    let mut server = persistent().await;
    server.rooms.lock().await.retain(|k, _| *k == id);
    assert_eq!(
        server.rooms.lock().await[&id].meta.clock.view.timer,
        Timer::Off
    );
    for _ in 0..29 {
        server.base += 60_000;
        server.tick().await.unwrap();
    }
    assert!(!server.rooms.lock().await[&id].ended());
    server.base += 61_000;
    server.tick().await.unwrap();
    let end = {
        let rooms = server.rooms.lock().await;
        assert!(rooms[&id].ended());
        rooms[&id].streams[1].frames.last().unwrap().clone()
    };
    let timeout = end.timeout.clone().unwrap();
    assert_eq!(timeout.winner, None);
    assert_recorded_timeout(&server, &id, &end).await;
    for seat in [&a, &b] {
        assert_eq!(read_as(&server, seat).await.timeout, Some(timeout.clone()));
    }
}

// One request and its reply on a raw socket. Returns the reply head.
async fn exchange(socket: &mut tokio::net::TcpStream) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let body = b"{}";
    socket
        .write_all(
            format!(
                "POST {PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    socket.write_all(body).await.unwrap();
    let mut reply = Vec::new();
    let mut byte = [0u8; 1];
    while !reply.ends_with(b"\r\n\r\n") {
        assert_eq!(socket.read(&mut byte).await.unwrap(), 1, "closed early");
        reply.push(byte[0]);
    }
    let head = String::from_utf8(reply).unwrap().to_ascii_lowercase();
    let length: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length: "))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let mut rest = vec![0u8; length];
    socket.read_exact(&mut rest).await.unwrap();
    head
}

#[tokio::test]
async fn connections_are_reused_until_sockets_run_low() {
    use tokio::io::AsyncReadExt;
    let mut server = Server::public_packs().unwrap();
    server.idle = Duration::from_millis(1500);
    let (address, task) = listen(&server, 0).await;
    let open = || tokio::net::TcpStream::connect(address.clone());
    let mut first = open().await.unwrap();
    for _ in 0..3 {
        let head = exchange(&mut first).await;
        assert!(head.starts_with("http/1.1 400"));
        assert!(!head.contains("connection: close"));
    }
    // Hold idle connections until fewer than a quarter of the sockets are free.
    let mut idle = Vec::new();
    while idle.len() + 2 <= server.connections - server.connections / 4 {
        let mut socket = open().await.unwrap();
        assert!(!exchange(&mut socket).await.contains("connection: close"));
        idle.push(socket);
    }
    let mut late = open().await.unwrap();
    assert!(exchange(&mut late).await.contains("connection: close"));
    let mut rest = Vec::new();
    assert_eq!(late.read_to_end(&mut rest).await.unwrap(), 0);
    // Closing the idle sockets makes room for reuse again.
    drop(idle);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        !exchange(&mut open().await.unwrap())
            .await
            .contains("connection: close")
    );
    // An idle reused connection is closed by the referee in the end.
    let mut rest = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), first.read_to_end(&mut rest));
    assert_eq!(read.await.expect("idle connection closed").unwrap(), 0);
    task.abort();
}

// The first legal choice for whoever must decide in this room.
async fn next_play(server: &Server, seats: &[Seat; 2]) -> Request {
    let rooms = server.rooms.lock().await;
    let room = &rooms[seats[0].code()];
    let actor = room.state.as_ref().unwrap().decision_maker().unwrap();
    let frame = room.streams[actor].frames.last().unwrap();
    Request::Play {
        key: seats[actor].admission.key.clone(),
        command: Command {
            id: 7000 + frame.revision,
            revision: frame.revision,
            decision: Decision::Choose(frame.observation.view.legal_choices[0]),
        },
    }
}

#[tokio::test]
async fn opening_views_agree_when_the_chooser_goes_second() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (addr, _) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let seats = pair(&addr, game, ["test-red", "test-green"]).await;
    let pos = seats[0].read().await.unwrap().unwrap();
    let chooser = pos.observation.view.decision_maker.unwrap();
    let first = 1 - chooser;
    let start = seats[chooser].read().await.unwrap().unwrap();
    seats[chooser]
        .choose(start.revision, Choice::Seat { seat: first })
        .await
        .unwrap();
    for seat in &seats {
        let obs = seat.read().await.unwrap().unwrap().observation;
        assert_eq!(obs.view.active, first);
        assert_eq!(obs.view.decision_maker, Some(first));
        assert_eq!(obs.view.prompt.is_some(), seat.number() == first);
        assert_eq!(obs.turns_taken, vec![0, 0]);
        let own = &obs.view.players[seat.number()];
        assert!(own.zones.iter().any(|z| z.name == "hand" && z.count > 0));
    }
    // The second seat can choose locally from this exact hand while waiting.
    let second = &seats[chooser];
    let before = second.read().await.unwrap().unwrap().observation;
    let starter = &seats[first];
    let rev = starter.read().await.unwrap().unwrap().revision;
    starter.choose(rev, Choice::Answer { yes: true }).await.unwrap();
    let next = second.read().await.unwrap().unwrap();
    let after = &next.observation;
    assert_eq!(after.view.decision_maker, Some(chooser));
    assert_eq!(after.view.active, first);
    assert_eq!(after.turns_taken, vec![0, 0]);
    let hand = |obs: &tcggym_engine::observation::Observation| {
        obs.view.players[chooser].zones.iter().find(|z| z.name == "hand").unwrap()
            .cards.as_ref().unwrap().iter().map(|c| (c.handle, c.id.clone())).collect::<Vec<_>>()
    };
    assert_eq!(hand(&before), hand(after));
    assert!(after.view.legal_choices.contains(&Choice::Answer { yes: false }));
    second.choose(next.revision, Choice::Answer { yes: false }).await.unwrap();
}

#[tokio::test]
async fn a_room_waits_for_its_own_turn_while_other_rooms_play() {
    let mut server = Server::public_packs().unwrap().loopback_test();
    let (address, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let a = pair(&address, game, ["test-red", "test-green"]).await;
    let b = pair(&address, game, ["test-red", "test-green"]).await;
    task.abort();
    let _ = task.await;
    // Simulate a change to room A that is still being committed.
    let turn = server.rooms.lock().await[a[0].code()].turn.clone();
    let held = turn.lock_owned().await;
    let other = next_play(&server, &b).await;
    tokio::time::timeout(Duration::from_secs(5), server.handle(other, None))
        .await
        .expect("another room is not blocked")
        .unwrap();
    let mine = next_play(&server, &a).await;
    let waiting = tokio::spawn({
        let server = server.clone();
        async move { server.handle(mine, None).await }
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!waiting.is_finished());
    // Reads see the committed view until publication. A retry of the
    // pending move cannot take the turn or obtain a receipt early.
    let key = a[0].admission.key.clone();
    let read = || server.handle(Request::Read { key: key.clone() }, None);
    let before: Position = serde_json::from_slice(&read().await.unwrap()).unwrap();
    assert_eq!(before.revision, 0);
    assert!(!waiting.is_finished());
    // The clock leaves a busy room for the next tick and runs the others.
    let rooms = server.rooms.clone();
    let clock = |id: &str| {
        let id = id.to_owned();
        let rooms = rooms.clone();
        async move { rooms.lock().await[&id].meta.clock.view.clone() }
    };
    let (a_before, b_before) = (clock(a[0].code()).await, clock(b[0].code()).await);
    server.base += 20_000;
    server.tick().await.unwrap();
    assert_eq!(clock(a[0].code()).await, a_before);
    assert!(clock(b[0].code()).await.elapsed_ms > b_before.elapsed_ms);
    drop(held);
    waiting.await.unwrap().unwrap();
    let body = server.handle(Request::Read { key }, None).await.unwrap();
    let position: Position = serde_json::from_slice(&body).unwrap();
    assert!(position.revision >= 1);
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn concurrent_rooms_commit_in_order_and_rebuild_exactly() {
    let server = persistent().await;
    let (address, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    let mut pairs = Vec::new();
    for _ in 0..6 {
        pairs.push(pair(&address, game, ["test-red", "test-green"]).await);
    }
    // Every room plays at once over HTTP, like six pairs of desktops.
    let mut jobs = tokio::task::JoinSet::new();
    for (n, seats) in pairs.into_iter().enumerate() {
        jobs.spawn(async move {
            let mut rng = Rng::new(500 + n as u64);
            for _ in 0..30 {
                let views = [
                    seats[0].read().await.unwrap().unwrap(),
                    seats[1].read().await.unwrap().unwrap(),
                ];
                if views[0].finished() {
                    break;
                }
                let i = views
                    .iter()
                    .position(|v| !v.observation.view.legal_choices.is_empty())
                    .unwrap();
                seats[i].program_step(&views[i], &mut rng).await.unwrap();
            }
            let last = [
                seats[0].read().await.unwrap().unwrap(),
                seats[1].read().await.unwrap().unwrap(),
            ];
            (seats, last)
        });
    }
    let played = jobs.join_all().await;
    task.abort();
    let _ = task.await;
    drop(server);
    let server = persistent().await;
    let ids: Vec<String> = played.iter().map(|(s, _)| s[0].code().to_owned()).collect();
    for (seats, last) in &played {
        for (seat, before) in seats.iter().zip(last) {
            assert_eq!(&read_as(&server, seat).await, before);
        }
    }
    // No gaps, and each match's revision is its last command.
    let rows = server
        .store
        .as_ref()
        .unwrap()
        .db
        .query(
            "select m.revision, count(c.revision), min(c.revision), max(c.revision)
             from game.matches m join game.commands c on c.match_id=m.id
             where m.id = any($1) group by m.id, m.revision",
            &[&ids],
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), ids.len());
    for row in rows {
        let revision = row.get::<_, i32>(0);
        assert!(revision >= 20);
        assert_eq!(row.get::<_, i64>(1), i64::from(revision));
        assert_eq!(row.get::<_, Option<i32>>(2), Some(1));
        assert_eq!(row.get::<_, Option<i32>>(3), Some(revision));
    }
}

#[tokio::test]
async fn records_off_keeps_hosted_rooms_in_memory_with_account_checks() {
    let project =
        || tcggym_accounts::Project::new("localtest", "sb_publishable_localtest").unwrap();
    // Records off needs account checks; a hosted referee needs records or records off.
    assert!(Server::public_packs().unwrap().without_records().is_err());
    assert!(
        Server::public_packs()
            .unwrap()
            .verified(project())
            .hosted(10, 32, 20)
            .is_err()
    );
    let server = Server::public_packs()
        .unwrap()
        .verified(project())
        .without_records()
        .unwrap()
        .hosted(10, 32, 20)
        .unwrap();
    let (addr, _) = listen(&server, 0).await;
    let health = reqwest::get(format!("http://{addr}/healthz"))
        .await
        .unwrap();
    assert_eq!(health.status(), Status::OK);
    assert_eq!(health.text().await.unwrap(), "true");
    let game = server.game("onepiece-ruleset").unwrap().clone();
    let manifest = Manifest::new(&game);
    let enter = |code| Request::Enter {
        rewind: false,
        rewind_limit: None,
        app_version: None,
        requested_program: None,
        has_program_seat: false,
        post_game_reveal: None,
        manifest: manifest.clone(),
        deck: Deck::Registered("test-red".into()),
        code,
        program: None,
    };
    let admit = |bytes: Vec<u8>| serde_json::from_slice::<Admission>(&bytes).unwrap();
    let host = admit(
        server
            .handle(enter(None), Some("one".into()))
            .await
            .unwrap(),
    );
    let guest = admit(
        server
            .handle(enter(Some(host.key.code.clone())), Some("two".into()))
            .await
            .unwrap(),
    );
    let seats = [(&host, "one"), (&guest, "two")];
    for (seat, owner) in seats {
        let status: RoomStatus = serde_json::from_slice(
            &server
                .handle(
                    Request::Status {
                        key: seat.key.clone(),
                    },
                    Some(owner.into()),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        server
            .handle(
                Request::Ready {
                    chosen_program: None,
                    key: seat.key.clone(),
                    generation: status.generation,
                    manifest: manifest.clone(),
                },
                Some(owner.into()),
            )
            .await
            .unwrap();
    }
    let read = |seat: &Admission, owner: &str| {
        let request = Request::Read {
            key: seat.key.clone(),
        };
        let owner = Some(owner.to_owned());
        let server = server.clone();
        async move {
            serde_json::from_slice::<Option<Position>>(
                &server.handle(request, owner).await.unwrap(),
            )
            .unwrap()
            .unwrap()
        }
    };
    // More moves than a hosted room with records keeps in memory.
    let mut id = 0;
    while read(&host, "one").await.revision < 8 {
        for (seat, owner) in seats {
            let position = read(seat, owner).await;
            if let Some(&choice) = position.observation.view.legal_choices.first() {
                id += 1;
                let command = Command {
                    id,
                    revision: position.revision,
                    decision: Decision::Choose(choice),
                };
                server
                    .handle(
                        Request::Play {
                            key: seat.key.clone(),
                            command,
                        },
                        Some(owner.into()),
                    )
                    .await
                    .unwrap();
            }
        }
    }
    let last = read(&host, "one").await;
    let command = Command {
        id: id + 1,
        revision: last.revision,
        decision: Decision::Concede,
    };
    server
        .handle(
            Request::Play {
                key: host.key.clone(),
                command,
            },
            Some("one".into()),
        )
        .await
        .unwrap();
    // The whole game stays reviewable, but nothing is recorded.
    let first: Position = serde_json::from_slice(
        &server
            .handle(
                Request::Frame {
                    key: host.key.clone(),
                    revision: 0,
                },
                Some("one".into()),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(first.revision, 0);
    for request in [
        Request::PostGameRecord {
            code: host.key.code.clone(),
            key: Some(host.key.clone()),
        },
        Request::History { before: None },
        Request::Download {
            code: host.key.code.clone(),
            offset: 0,
        },
    ] {
        assert_eq!(
            server.handle(request, Some("one".into())).await,
            Err(Status::NOT_FOUND)
        );
    }
}

fn gin_files() -> Vec<(String, String)> {
    tcggym_app::GIN_RUMMY_FILES
        .iter()
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect()
}

fn change_manifest(files: &mut [(String, String)], edit: impl FnOnce(&mut serde_json::Value)) {
    let (_, text) = files
        .iter_mut()
        .find(|(p, _)| p == "manifest.json")
        .unwrap();
    let mut manifest = serde_json::from_str(text).unwrap();
    edit(&mut manifest);
    *text = manifest.to_string();
}

#[tokio::test]
async fn a_new_game_can_declare_rooms_without_a_bundled_id_or_player_zones() {
    let mut files = gin_files();
    change_manifest(&mut files, |m| {
        m["game"] = "example".into();
        m["pack_id"] = "example-rules".into();
        m["online_rooms"] = true.into();
    });
    let server = Server::from_catalogs([files.clone()])
        .unwrap()
        .loopback_test();
    let (address, _task) = listen(&server, 0).await;
    let game = server.game("example-rules").unwrap();
    let [host, guest] = pair(&address, game, ["standard", "standard"]).await;
    let end = guest.concede(0).await.unwrap();
    assert!(end.finished() && end.post_game_reveal.is_none());
    assert!(
        host.read()
            .await
            .unwrap()
            .unwrap()
            .post_game_reveal
            .is_none()
    );
    LocalRoom::open(files, Deck::Registered("standard".into()))
        .await
        .unwrap();
}

#[test]
fn life_tiebreaks_are_declared_independently_and_require_player_damage_zones() {
    let mut files = one_piece_test_files().unwrap();
    assert!(Game::load(&files).unwrap().uses_life_tiebreaks());
    change_manifest(&mut files, |m| {
        m["game"] = "example".into();
        m["online_rooms"] = true.into();
    });
    assert!(!Game::load(&files).unwrap().uses_life_tiebreaks());
    change_manifest(&mut files, |m| m["life_tiebreaks"] = true.into());
    assert!(Game::load(&files).unwrap().uses_life_tiebreaks());
    let mut shared = gin_files();
    change_manifest(&mut shared, |m| m["life_tiebreaks"] = true.into());
    assert!(!Game::load(&shared).unwrap().uses_life_tiebreaks());
}

#[test]
fn legacy_declarations_are_exact_and_never_override_explicit_values() {
    use serde_json::json;
    for (version, ready) in [
        ("0.1.0", true),
        ("0.1.1+cards.1.0.0", true),
        ("0.1.2-beta.1", true),
        ("0.1.2-beta.2", false),
        ("0.1.2", false),
    ] {
        let mut files = one_piece_test_files().unwrap();
        change_manifest(&mut files, |m| m["pack_version"] = version.into());
        assert_eq!(Game::load(&files).unwrap().supports_online_rooms(), ready);
    }
    for (key, value) in [
        ("game", json!("example")),
        ("pack_id", json!("other")),
        ("online_rooms", json!(false)),
    ] {
        let mut files = one_piece_test_files().unwrap();
        change_manifest(&mut files, |m| m[key] = value);
        assert!(!Game::load(&files).unwrap().supports_online_rooms());
    }
    for invalid in [json!(null), json!("true"), json!(1)] {
        let mut files = gin_files();
        change_manifest(&mut files, |m| m["online_rooms"] = invalid);
        assert!(Game::load(&files).is_err());
    }
}

#[tokio::test]
async fn older_client_manifests_join_current_rooms_on_each_channel() {
    let mut beta = one_piece_test_files().unwrap();
    change_manifest(&mut beta, |m| m["pack_version"] = "0.1.2-beta.1".into());
    beta.push((
        "formats/variant-test.json".into(),
        r#"{"id":"variant-test","version":"test","name":"Variant test","beta":true,
            "resource_variants":[{"id":"TX-VARIANT","name":"Test variant","kind":"don","copies":1,
                "attach_bonus":2000,"first":true,"text":"Invented test variant."}]}"#
            .into(),
    ));
    for (files, variants) in [(one_piece_test_files().unwrap(), false), (beta, true)] {
        let server = Server::from_catalogs_where([files], variants)
            .unwrap()
            .loopback_test();
        let (address, _task) = listen(&server, 0).await;
        let game = &server.catalogs[0].game;
        for client in [
            "0.2.3", "0.2.4", "0.3.0", "0.3.1", "0.3.2", "0.3.3", "0.3.4",
        ] {
            let host = Seat::enter(&address, game, "test-red".into(), None)
                .await
                .unwrap();
            let mut manifest = Manifest::new(game);
            manifest.engine = wire_engine(client, variants).into();
            let join = Request::Enter {
                rewind: false,
                rewind_limit: None,
                app_version: None,
                requested_program: None,
                has_program_seat: false,
                post_game_reveal: None,
                manifest,
                program: None,
                deck: Deck::Registered("test-green".into()),
                code: Some(host.code().into()),
            };
            let result = server.handle(join, None).await.unwrap();
            let admission: Admission = serde_json::from_slice(&result).unwrap();
            assert_eq!(admission.seat, 1, "{client}");
            assert_eq!(host.status().await.unwrap().joined, [true, true]);
        }
    }
}

#[tokio::test]
async fn only_ready_games_can_enter_human_program_and_local_rooms() {
    assert_eq!(
        UNSUPPORTED_GAME,
        "This game doesn't support online rooms yet. You can play it on this computer."
    );
    let files = gin_files();
    let gin = Game::load(&files).unwrap();
    let mixed = Server::from_catalogs([files.clone(), one_piece_test_files().unwrap()]).unwrap();
    assert!(mixed.game("onepiece-ruleset").is_some());
    assert!(mixed.matching_game(&Manifest::new(&gin)).is_none());
    assert_eq!(
        Server::from_catalogs([files.clone()]).err().unwrap(),
        UNSUPPORTED_GAME
    );
    assert_eq!(
        LocalRoom::open(files, Deck::Registered("standard".into()))
            .await
            .err()
            .unwrap(),
        UNSUPPORTED_GAME
    );
    let server = Server::public_packs().unwrap().loopback_test();
    let (address, _task) = listen(&server, 0).await;
    for has_program_seat in [false, true] {
        let options = RoomOptions {
            has_program_seat,
            ..Default::default()
        };
        let result = Seat::enter_room(
            &address,
            &gin,
            Deck::Registered("standard".into()),
            None,
            None,
            None,
            options,
        )
        .await;
        assert_eq!(result.err().unwrap(), UNSUPPORTED_GAME);
    }
    assert!(server.rooms.lock().await.is_empty());
}

#[test]
fn family_endings_skip_disclosure_and_translate_all_visible_piles() {
    let files = gin_files();
    let game = Arc::new(Game::load(&files).unwrap());
    for timeout in [false, true] {
        let mut room = Room::new(
            game.clone(),
            Manifest::new(&game),
            None,
            None,
            true,
            0,
        )
        .unwrap();
        room.state = Some(State::new(game.clone(), 7, &["standard", "standard"]).unwrap());
        if timeout {
            room.meta.timeout = Some(Timeout {
                winner: None,
                reason: "time ran out".into(),
                cutoff: String::new(),
                comparison: String::new(),
            });
        } else {
            room.meta.conceded_by = Some(0);
        }
        room.record_step(None, None);
        assert_eq!(
            room.record_bytes().unwrap_err(),
            Status::UNSUPPORTED_MEDIA_TYPE
        );
        assert_eq!(
            room.download(0, String::new(), true).unwrap_err(),
            Status::UNSUPPORTED_MEDIA_TYPE
        );
        for (viewer, stream) in room.streams.iter().enumerate() {
            let frame = stream.frames.last().unwrap();
            assert!(frame.finished() && frame.post_game_reveal.is_none());
            let view = &frame.observation.view;
            assert!(view.players[1 - viewer].zones[0].cards.is_none());
            let hand = view.players[viewer].zones[0].cards.as_ref().unwrap();
            let melds = view.melds.as_ref().unwrap();
            for card in melds
                .melds
                .iter()
                .flat_map(|m| &m.cards)
                .chain(&melds.deadwood)
            {
                assert!(hand.contains(card));
            }
            let discard = &view.table[1].cards.as_ref().unwrap()[0];
            assert_eq!(discard.handle.0, hand.len() as u32 + 1);
        }
    }
}

pub(super) fn beta_files() -> Vec<(String, String)> {
    let mut files = one_piece_test_files().unwrap();
    let standard = files
        .iter()
        .find(|(p, _)| p == "formats/standard-2026-11-27.json")
        .unwrap()
        .1
        .clone();
    let mut beta: serde_json::Value = serde_json::from_str(&standard).unwrap();
    beta["id"] = "double-test-2026-11-27".into();
    beta["beta"] = true.into();
    files.push((
        "formats/double-test-2026-11-27.json".into(),
        beta.to_string(),
    ));
    files
}

#[tokio::test]
async fn the_catalog_and_records_reject_the_other_channel_in_both_directions() {
    let files = beta_files();
    let all = Server::from_catalogs_where([files.clone()], false).unwrap();
    assert!(all.catalogs.len() > 1);
    let only = Server::from_catalogs_where([files], true).unwrap();
    // Memory must not grow with the number of formats. A full copy of the cards for each one filled the referee.
    for catalog in &all.catalogs[1..] {
        assert!(Arc::ptr_eq(
            &catalog.game.cards,
            &all.catalogs[0].game.cards
        ));
    }
    let formats: Vec<_> = only
        .catalogs
        .iter()
        .map(|c| Manifest::new(&c.game).format)
        .collect();
    assert_eq!(formats, [Some("double-test-2026-11-27".to_owned())]);
    let main = &all.catalogs[0].game;
    let beta = &only.catalogs[0].game;
    assert!(all.matching_game(&Manifest::new(beta)).is_none());
    assert!(only.matching_game(&Manifest::new(main)).is_none());
    for (server, records) in [(all, Records::Beta), (only, Records::Main)] {
        let error = server
            .loopback_test()
            .postgres_records("", None, records)
            .await
            .err()
            .unwrap();
        assert!(error.to_string().contains("records channel"));
    }
    for version in ["0.1.2-beta.1", "0.1.1+cards.1.1.0-beta.1"] {
        let mut files = beta_files();
        let text = &mut files
            .iter_mut()
            .find(|(p, _)| p == "manifest.json")
            .unwrap()
            .1;
        *text = text.replace("0.1.1", version);
        assert!(Server::from_catalogs([files.clone()]).is_err());
        assert!(Server::from_catalogs_where([files], true).is_ok());
    }
    // Nothing in a beta format: nothing to host.
    assert!(Server::from_catalogs_where([one_piece_test_files().unwrap()], true).is_err());
}

fn chat(id: u32) -> RoomMessage {
    RoomMessage {
        id,
        name: None,
        text: format!("Hello {id}"),
        action: None,
    }
}

#[test]
fn chat_validates_the_text_and_optional_action() {
    use serde_json::json;
    let parse = |message| {
        serde_json::from_value::<Request>(json!({
            "action":"show_message","key":{"code":"room","token":"example"},"message":message
        }))
    };
    let clean = parse(
        json!({"id":7,"text":"Hello\n\u{200f}\u{061c}\u{2067}\u{202e}there",
        "action":{"label":"See\tmore","url":"https://example.org/"}}),
    )
    .unwrap();
    assert_eq!(json!(&clean)["message"]["text"], "Hellothere");
    assert_eq!(json!(&clean)["message"]["action"]["label"], "Seemore");
    assert!(parse(json!({"id":0,"text":"🎴".repeat(200)})).is_ok());
    for m in [
        json!({"id":1,"text":"🎴".repeat(201)}),
        json!({"id":1,"text":" \t\u{2069}"}),
        json!({"id":1,"text":"Hello","seat":0}),
        json!({"id":1,"text":"Hello","program_id":"sample"}),
        json!({"text":"Hello"}),
        json!({"id":1,"text":"Hello","action":{"label":"x".repeat(31),"url":"https://example.org"}}),
        json!({"id":1,"text":"Hello","action":{"label":" ","url":"https://example.org"}}),
    ] {
        assert!(parse(m).is_err());
    }
    for url in [
        "/example",
        "http://example.org",
        "https://user@example.org",
        "https://example.org:1234",
    ] {
        assert!(parse(json!({"id":1,"text":"Hello","action":{"label":"Open","url":url}})).is_err());
    }
}

#[tokio::test]
async fn chat_binds_seats_and_accounts_without_advancing_play() {
    let mut server = Server::public_packs().unwrap();
    server.gate = Gate::Fixture(vec!["person".into(), "guest".into(), "third".into()]);
    let (addr, task) = listen(&server, 0).await;
    let game = server.game("onepiece-ruleset").unwrap();
    for program in [false, true] {
        let a = Seat::enter_room(
            &addr,
            game,
            Deck::Registered("test-red".into()),
            None,
            None,
            Some("fixture-0"),
            RoomOptions {
                has_program_seat: program,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let mut b = Seat::enter_as(
            &addr,
            game,
            "test-green".into(),
            Some(a.code().into()),
            program.then(|| Program {
                program_name: "Example".into(),
                level: "one".into(),
            }),
            Some("fixture-1"),
        )
        .await
        .unwrap();
        let send = |key, message| Request::ShowMessage { key, message };
        let request = |seat: &Seat, message| send(seat.admission.key.clone(), message);
        let raw = json(&request(&a, chat(1))).unwrap();
        assert_eq!(post(&a, raw).await.status(), Status::UNAUTHORIZED);
        assert_eq!(
            server
                .handle(request(&a, chat(1)), Some("person".into()))
                .await,
            Err(Status::CONFLICT)
        );
        let generation = a.status().await.unwrap().generation;
        a.ready(generation).await.unwrap();
        b.ready(generation).await.unwrap();
        assert!(a.show_message("fixture-2", chat(1)).await.is_err());
        let old = b.admission.key.clone();
        b.replace_session().await.unwrap();
        assert_eq!(
            server
                .handle(send(old, chat(1)), Some("guest".into()))
                .await,
            Err(Status::FORBIDDEN)
        );
        let mut missing = a.admission.key.clone();
        missing.code = "missing".into();
        assert_eq!(
            server
                .handle(send(missing, chat(1)), Some("person".into()))
                .await,
            Err(Status::NOT_FOUND)
        );
        let mut link = chat(1);
        link.action = Some(InviteAction {
            label: "Summary".into(),
            url: "https://example.org/".into(),
        });
        assert_eq!(
            server
                .handle(request(&a, link.clone()), Some("person".into()))
                .await,
            Err(Status::FORBIDDEN)
        );
        if program {
            assert!(b.show_message("fixture-1", chat(1)).await.is_err());
            // Simulate the registry lookup at admission in this in-memory test.
            server
                .rooms
                .lock()
                .await
                .get_mut(a.code())
                .unwrap()
                .meta
                .members[1]
                .as_mut()
                .unwrap()
                .program_id = Some("sample-4".into());
        } else {
            link.action = None;
        }
        let before = [wire(&a).await, wire(&b).await];
        let hash = server.rooms.lock().await[a.code()]
            .state
            .as_ref()
            .unwrap()
            .state_hash();
        a.show_message("fixture-0", chat(1)).await.unwrap();
        a.show_message("fixture-0", chat(1)).await.unwrap();
        b.show_message("fixture-1", link.clone()).await.unwrap();
        let named = RoomMessage {
            name: Some("River".into()),
            ..chat(2)
        };
        assert!(
            a.show_message(
                "fixture-0",
                RoomMessage {
                    name: Some("from example".into()),
                    ..chat(2)
                }
            )
            .await
            .is_err()
        );
        if program {
            assert!(b.show_message("fixture-1", named.clone()).await.is_err());
        }
        a.show_message("fixture-0", named).await.unwrap();
        assert_eq!(
            server
                .handle(request(&a, chat(3)), Some("person".into()))
                .await,
            Err(Status::TOO_MANY_REQUESTS)
        );
        assert_eq!(
            server
                .handle(
                    request(
                        &a,
                        RoomMessage {
                            text: "Changed".into(),
                            ..chat(1)
                        }
                    ),
                    Some("person".into())
                )
                .await,
            Err(Status::CONFLICT)
        );
        let status = b.status().await.unwrap();
        assert!(status.chat_enabled);
        assert_eq!(status.messages.len(), 3);
        assert_eq!(status.messages[0].message, chat(1));
        assert_eq!(status.messages[0].seat, 0);
        assert_eq!(status.messages[2].message.name.as_deref(), Some("River"));
        assert_eq!(
            status.messages[1].program_id.as_deref(),
            program.then_some("sample-4")
        );
        assert_eq!(status.messages[1].message, link);
        assert!(
            status
                .messages
                .iter()
                .all(|m| m.timestamp_ms > 0 && m.revision == 0)
        );
        assert_eq!(a.status().await.unwrap().messages, status.messages);
        assert_eq!([wire(&a).await, wire(&b).await], before);
        {
            let mut room = server.rooms.lock().await[a.code()].clone();
            assert_eq!(room.meta.private_revision, 0);
            assert_eq!(room.state.as_ref().unwrap().state_hash(), hash);
            assert!(room.streams.iter().all(|s| s.receipts.is_empty()));
            let at = room.meta.message_refill[0] - 5_000;
            assert_eq!(
                room.show_message(0, Some("person"), chat(3), at - 1),
                Err(Status::TOO_MANY_REQUESTS)
            );
            assert_eq!(room.show_message(0, Some("person"), chat(3), at), Ok(true));
        }
        let actor = [&a, &b][a
            .read()
            .await
            .unwrap()
            .unwrap()
            .observation
            .view
            .decision_maker
            .unwrap()];
        let choice = actor
            .read()
            .await
            .unwrap()
            .unwrap()
            .observation
            .view
            .legal_choices[0];
        actor.choose(0, choice).await.unwrap();
        b.show_message("fixture-1", chat(2)).await.unwrap();
        let live = b.status().await.unwrap().messages;
        assert_eq!(
            live.last().unwrap().revision,
            b.read().await.unwrap().unwrap().revision
        );
        a.concede(a.read().await.unwrap().unwrap().revision)
            .await
            .unwrap();
        assert_eq!(
            server
                .handle(request(&b, chat(3)), Some("guest".into()))
                .await,
            Err(Status::CONFLICT)
        );
        assert!(
            a.rematch(Some("fixture-0"))
                .await
                .unwrap()
                .status()
                .await
                .unwrap()
                .messages
                .is_empty()
        );
        let room = server.rooms.lock().await[a.code()].clone();
        let meta: Meta = serde_json::from_slice(&json(&room.meta).unwrap()).unwrap();
        assert_eq!(meta.messages.len(), 4);
        let bytes = room.download(1, "2026-12-19".into(), false).unwrap();
        let file = download::Replay::open(bytes.as_bytes()).unwrap();
        assert_eq!(file.messages().unwrap(), live);
        assert_eq!(file.steps(), room.streams[1].frames.len() - 1);
        if program {
            save_download_fixture("chat-seat", bytes.as_bytes());
            save_download_fixture("chat-status", &json(&status).unwrap());
            let body = room.record_bytes().unwrap();
            save_download_fixture("chat-record", &body);
            let record: PostGameRecord = serde_json::from_slice(&body).unwrap();
            assert_eq!(record.commands.len(), 2);
            let replay = record.rebuild_with(&room.game).unwrap();
            assert_eq!(replay.steps(), 1);
            assert_eq!(replay.messages.len(), 4);
            assert_eq!(replay.messages[3].revision, 1);
            assert_eq!(replay.state(1).unwrap().state_hash(), record.final_hash);
            assert_eq!(record.final_hash, room.state.as_ref().unwrap().state_hash());
            let bytes = room.download(0, "2026-12-19".into(), true).unwrap();
            save_download_fixture("chat-full", bytes.as_bytes());
            let file = download::Replay::open(bytes.as_bytes()).unwrap();
            assert_eq!(file.messages().unwrap(), replay.messages);
            assert_eq!(file.steps(), 1);
            assert_eq!(record.seed, room.state.as_ref().unwrap().seed().to_string());
            let zones = tcggym_engine::save::FinalZones::from_finished(room.state.as_ref().unwrap());
            assert_eq!(replay.final_zones().as_ref(), Some(&zones));
            for seat in 0..2 {
                assert!(file.frame(0, seat).unwrap().final_zones.is_none());
                assert_eq!(file.frame(1, seat).unwrap().final_zones.as_ref(), Some(&zones));
            }
        }
    }
    task.abort();
}

mod rewind_tests {
    use super::*;
    use RewindAction::*;

    async fn practice() -> (Server, [Seat; 2], State) {
        practice_room(false).await
    }
    async fn practice_room(program: bool) -> (Server, [Seat; 2], State) {
        let server = Server::public_packs().unwrap().loopback_test();
        let (addr, _) = listen(&server, 0).await;
        let game = server.game("onepiece-ruleset").unwrap();
        let enter = |code: Option<String>| {
            let host = code.is_none();
            Seat::enter_room(
                &addr,
                game,
                Deck::Registered("test-red".into()),
                code,
                (program && !host).then(|| Program {
                    program_name: "random".into(),
                    level: "rookie".into(),
                }),
                None,
                RoomOptions {
                    rewind: true,
                    has_program_seat: program && host,
                    ..Default::default()
                },
            )
        };
        let host = enter(None).await.unwrap();
        let invite = host.code().to_owned();
        assert!(
            Seat::room_preview(&addr, &invite, None)
                .await
                .unwrap()
                .rewind
        );
        // A legacy join cannot consume the invitation.
        assert!(
            Seat::enter(&addr, game, "test-red".into(), Some(invite.clone()))
                .await
                .is_err()
        );
        let guest = enter(Some(invite.clone())).await.unwrap();
        let generation = host.status().await.unwrap().generation;
        assert!(host.ready(generation).await.unwrap().rewind);
        guest.ready(generation).await.unwrap();
        let seats = [host, guest];
        for _ in 0..12 {
            let state = server.rooms.lock().await[&invite].state.clone().unwrap();
            let seat = &seats[state.decision_maker().unwrap()];
            let pos = seat.read().await.unwrap().unwrap();
            let choices = &pos.observation.view.legal_choices;
            let c = choices
                .iter()
                .find(|c| {
                    matches!(
                        c,
                        Choice::Seat { seat: 0 }
                            | Choice::Answer { yes: false }
                            | Choice::Attach { .. }
                    )
                })
                .copied()
                .unwrap_or(Choice::EndPhase);
            seat.choose(pos.revision, c).await.unwrap();
            if matches!(c, Choice::Attach { .. }) {
                assert_eq!(seat.number(), 0);
                return (server, seats, state);
            }
        }
        panic!("no public move")
    }
    fn ask(r: &Room) -> RewindAction {
        let v = r.rewind_view(0).unwrap();
        Ask {
            revision: v.revision,
            target_revision: *v.timeline.last().unwrap(),
        }
    }
    fn allow(r: &Room) -> RewindAction {
        Accept {
            reason: None,
            request: r.rewind_view(1).unwrap().pending.unwrap().request,
        }
    }
    fn attach(r: &mut Room, now: u64) {
        let frame = r.streams[0].frames.last().unwrap();
        let choice = *frame
            .observation
            .view
            .legal_choices
            .iter()
            .find(|c| matches!(c, Choice::Attach { .. }))
            .unwrap();
        let command = Command {
            id: 1000 + now,
            revision: frame.revision,
            decision: Decision::Choose(choice),
        };
        r.play(0, command, now, None).unwrap();
    }
    fn contact(r: &mut Room, now: u64) {
        for seat in 0..2 {
            r.meta.clock.contact(seat, now, Some(0));
        }
        r.advance(now).unwrap();
    }

    #[tokio::test]
    async fn changes_require_the_next_sequence_and_log_offset() {
        use crate::events::View;
        use tokio_tungstenite::tungstenite::Message;
        let (server, [seat, _], _) = practice().await;
        let room = &server.rooms.lock().await[seat.code()];
        let status = room.status(0);
        let position = room.streams[0].frames.last().unwrap().as_ref();
        let n = status.match_log.as_ref().unwrap().len();
        assert!(n > 0);
        let change = |seq, from| {
            let mut status = status.clone();
            if seq != 0 {
                status.match_log = Some(Vec::new());
            }
            let body = wire::Change {
                seq,
                from,
                position: Some(position),
                status,
            };
            let bytes = serde_json::to_vec(&body).unwrap();
            Message::Binary(wire::Codec::default().encode(&bytes).unwrap().into())
        };
        let complete = change(0, 0);
        for bad in [
            change(0, 0),
            change(2, n),
            change(1, n - 1),
            change(1, n + 1),
        ] {
            let mut view = View::default();
            assert_eq!(view.apply(complete.clone()).unwrap().status, status);
            assert!(view.apply(bad).is_none());
        }
        let mut view = View::default();
        assert!(view.apply(change(1, n)).is_none());
        assert_eq!(view.apply(complete).unwrap().status, status);
        assert_eq!(view.apply(change(1, n)).unwrap().status, status);
        let beat = |seq| {
            let beat = wire::Beat {
                seq,
                beat: room.beat(0),
            };
            Message::Text(serde_json::to_string(&beat).unwrap().into())
        };
        assert!(view.apply(beat(2)).is_some());
        assert!(view.apply(beat(2)).is_none());

        // An old referee ignores the header and repeats complete text updates.
        let full = Message::Text(
            serde_json::json!({ "position": position, "status": status })
                .to_string()
                .into(),
        );
        let mut old = View::default();
        for _ in 0..2 {
            let update = old.apply(full.clone()).unwrap();
            assert_eq!(update.position.as_ref(), Some(position));
            assert_eq!(update.status, status);
        }
    }

    #[tokio::test]
    async fn a_missed_final_push_uses_the_original_move_receipt() {
        let (server, [seat, _], _) = practice().await;
        let pos = seat.read().await.unwrap().unwrap();
        // Subscribe lazily. A stream opened after the result cannot see the push.
        let _events = seat.events();
        let (finished, status) = seat.play_live(pos.revision, Decision::Concede).await.unwrap();
        assert!(status.is_none());
        assert_eq!(finished.revision, pos.revision + 1);
        assert_eq!(finished, seat.read().await.unwrap().unwrap());
        let room = &server.rooms.lock().await[seat.code()];
        assert_eq!(room.streams[0].frames.last().unwrap().as_ref(), &finished);
    }

    #[tokio::test]
    async fn live_views_match_the_room_through_rewind_reconnect_finish_and_rematch() {
        let (server, [mut a, b], _) = practice().await;
        async fn check(server: &Server, seat: &Seat) {
            let events = seat.events();
            let update = seat
                .validate_update(&events, events.wait().await.unwrap())
                .unwrap();
            let room = &server.rooms.lock().await[seat.code()];
            assert_eq!(
                update.position.as_ref(),
                room.streams[seat.number()].frames.last().map(Arc::as_ref)
            );
            assert_eq!(update.status, room.status(seat.number()));
        }
        check(&server, &a).await;
        check(&server, &b).await;
        let op = ask(&server.rooms.lock().await[a.code()]);
        a.rewind(op, None).await.unwrap();
        check(&server, &a).await;
        check(&server, &b).await;
        let op = allow(&server.rooms.lock().await[a.code()]);
        b.rewind(op, None).await.unwrap();
        check(&server, &a).await;
        check(&server, &b).await;

        let old = a.events();
        a.replace_session().await.unwrap();
        check(&server, &a).await;
        let position = a.read().await.unwrap().unwrap();
        let events = a.events();
        // The desktop may already be waiting when the move is submitted.
        let (pushed, reply) = tokio::join!(
            events.wait(),
            a.play_live(position.revision, Decision::Concede)
        );
        let pushed = pushed.unwrap();
        assert!(a.validate_update(&old, pushed.clone()).is_none());
        let (finished, status) = reply.unwrap();
        assert!(finished.finished());
        assert_eq!(pushed.position.as_ref(), Some(&finished));
        assert_eq!(status.as_ref(), Some(&pushed.status));
        assert_eq!(a.status().await.unwrap(), pushed.status);
        assert_eq!(a.read().await.unwrap(), Some(finished));
        check(&server, &b).await;

        let a = a.rematch(None).await.unwrap();
        let b = b.rematch(None).await.unwrap();
        let g = a.status().await.unwrap().generation;
        a.ready(g).await.unwrap();
        b.ready(g).await.unwrap();
        check(&server, &a).await;
        check(&server, &b).await;
        assert!(a.status().await.unwrap().match_log.unwrap().is_empty());
    }

    #[tokio::test]
    async fn turn_starts_match_each_seats_historical_turn_boundaries() {
        let (server, [a, b], _) = practice().await;
        let seats = [&a, &b];
        for _ in 0..6 {
            let viewer = server.rooms.lock().await[a.code()].state.as_ref().unwrap().decision_maker().unwrap();
            let seat = seats[viewer];
            let pos = seat.read().await.unwrap().unwrap();
            seat.choose(pos.revision, Choice::EndPhase).await.unwrap();
        }
        assert!(server.rooms.lock().await[a.code()].state.as_ref().unwrap().turn() >= 3);
        let room = server.rooms.lock().await[a.code()].clone();
        for viewer in 0..2 {
            let view = room.rewind_view(viewer).unwrap();
            let live = view.revision;
            assert!(view.turn_starts.iter().all(|r| *r == live || view.timeline.contains(r)));
            let mut expected = Vec::new();
            let mut last_turn = None;
            for frame in room.streams[viewer].frames.iter().filter(|frame| {
                frame.revision == view.revision || view.timeline.contains(&frame.revision)
            }) {
                if last_turn != Some(frame.observation.view.turn) {
                    expected.push(frame.revision);
                    last_turn = Some(frame.observation.view.turn);
                }
            }
            assert_eq!(view.turn_starts, expected);
        }
    }

    #[tokio::test]
    async fn two_clients_request_approve_replay_and_rebuild() {
        let (server, [a, b], before) = practice().await;
        let played = a.read().await.unwrap().unwrap();
        let v = a.status().await.unwrap().take_back.unwrap();
        let op = Ask {
            revision: v.revision,
            target_revision: *v.timeline.last().unwrap(),
        };
        let sent = a
            .rewind(op.clone(), None)
            .await
            .unwrap()
            .take_back
            .unwrap()
            .pending
            .unwrap();
        assert!(sent.mine);
        assert!(a.rewind(op, None).await.is_err());
        let incoming = b
            .status()
            .await
            .unwrap()
            .take_back
            .unwrap()
            .pending
            .unwrap();
        assert!(!incoming.mine);
        let approve = Accept {
            reason: None,
            request: incoming.request,
        };
        assert!(a.rewind(approve.clone(), None).await.is_err());
        assert!(
            b.rewind(
                Accept {
                    reason: None,
                    request: "wrong".into()
                },
                None
            )
            .await
            .is_err()
        );
        let (one, two) = tokio::join!(b.rewind(approve.clone(), None), b.rewind(approve, None));
        assert_ne!(one.is_ok(), two.is_ok());
        let restored = a.read().await.unwrap().unwrap();
        assert!(restored.revision > played.revision);
        assert!(a.concede(played.revision).await.is_err());
        assert!(a.status().await.unwrap().take_back.unwrap().remaining == Some(1));
        for seat in [&a, &b] {
            let status = seat.status().await.unwrap();
            assert_eq!(
                status.match_log.unwrap().last().unwrap().text,
                "Rewind accepted. Returned to the agreed position."
            );
        }
        let room = server.rooms.lock().await[a.code()].clone();
        assert_eq!(room.state.as_ref(), Some(&before));
        assert_eq!(room.rewound(), 1);
        let mut rebuilt = room.clone();
        rebuilt.meta.private_revision = 0;
        rebuilt.streams = Default::default();
        rebuilt.deal(before.seed()).unwrap();
        let mut receipts = room
            .streams
            .iter()
            .enumerate()
            .flat_map(|(seat, s)| s.receipts.values().map(move |r| (seat, r)))
            .collect::<Vec<_>>();
        receipts.sort_by_key(|(_, r)| r.private_revision);
        for (seat, r) in receipts {
            rebuilt.play(seat, r.command, 0, None).unwrap();
            rebuilt.replay_amendment(&room.meta).unwrap();
        }
        assert_eq!(rebuilt.meta.private_revision, room.meta.private_revision);
        assert_eq!(rebuilt.state, room.state);
        for i in 0..2 {
            assert_eq!(rebuilt.streams[i].frames, room.streams[i].frames);
            assert_eq!(rebuilt.streams[i].lines, room.streams[i].lines);
        }
        a.concede(restored.revision).await.unwrap();
        let rooms = server.rooms.lock().await;
        let r = &rooms[a.code()];
        assert!(r.rewind_view(0).is_none());
        for i in 0..2 {
            let bytes = r.download(i, "now".into(), false).unwrap();
            let replay = download::Replay::open(bytes.as_bytes()).unwrap();
            assert_eq!(replay.details.board["rewound"], 1);
            assert!(
                replay
                    .match_log(i)
                    .unwrap()
                    .unwrap()
                    .iter()
                    .any(|l| l.text.contains("Rewind accepted"))
            );
            assert!(replay.frame(0, 1 - i).is_err());
        }
    }

    #[tokio::test]
    async fn disabled_rooms_reject_forgery_and_replacement_invalidates_prompts() {
        let (server, [a, mut b], _) = practice().await;
        let mut plain = server.rooms.lock().await[a.code()].clone();
        let forged = ask(&plain);
        plain.meta.rewind = false;
        assert!(plain.rewind_view(0).is_none());
        assert!(
            plain
                .rewind_act(0, forged.clone(), plain.meta.clock.now())
                .is_err()
        );
        let status = a.rewind(forged, None).await.unwrap();
        let request = status.take_back.unwrap().pending.unwrap().request;
        b.replace_session().await.unwrap();
        assert!(
            b.status()
                .await
                .unwrap()
                .take_back
                .unwrap()
                .pending
                .is_none()
        );
        assert!(
            b.rewind(
                Accept {
                    reason: None,
                    request
                },
                None
            )
            .await
            .is_err()
        );
        assert_eq!(server.rooms.lock().await[a.code()].rewound(), 0);
    }

    #[tokio::test]
    async fn limits_pause_expiry_mute_and_stale_controls() {
        let (server, [a, _], _) = practice().await;
        let mut r = server.rooms.lock().await[a.code()].clone();
        let now = r.meta.clock.now();
        let v = r.rewind_view(0).unwrap();
        for (revision, target_revision) in [
            (v.revision, 0),
            (v.revision, v.revision),
            (v.revision - 1, v.timeline[0]),
        ] {
            assert!(
                r.rewind_act(
                    0,
                    Ask {
                        revision,
                        target_revision
                    },
                    now
                )
                .is_err()
            );
        }
        assert!(a.frame(0).await.is_err());
        let op = ask(&r);
        r.rewind_act(0, op.clone(), now).unwrap();
        assert!(r.rewind_act(1, op.clone(), now).is_err());
        let approval = allow(&r);
        let Accept { request, .. } = approval.clone() else {
            panic!()
        };
        let original = r.meta.clock.view.clone();
        let mut expired = r.clone();
        contact(&mut expired, now + 29_999);
        assert_eq!(expired.meta.clock.view, original);
        assert!(original.paused);
        contact(&mut expired, now + 30_200);
        assert!(!expired.proposal_open());
        assert_eq!(
            expired.meta.clock.view.elapsed_ms,
            original.elapsed_ms + 200
        );
        assert!(
            expired
                .rewind_act(1, approval.clone(), now + 30_200)
                .is_err()
        );
        let frame = r.streams[0].frames.last().unwrap();
        let cmd = Command {
            id: 9898,
            revision: frame.revision,
            decision: Decision::Choose(frame.observation.view.legal_choices[0]),
        };
        assert!(r.play(0, cmd, now, None).is_err());
        let mut muted = r.clone();
        muted
            .rewind_act(
                1,
                Mute {
                    request: request.clone(),
                },
                now,
            )
            .unwrap();
        contact(&mut muted, now + 60_000);
        let lines = muted.streams[1].lines.clone();
        muted.rewind_act(0, op.clone(), now + 60_000).unwrap();
        assert!(!muted.proposal_open());
        assert_eq!(muted.streams[1].lines, lines);
        r.rewind_act(
            1,
            Decline {
                request,
                reason: None,
            },
            now,
        )
        .unwrap();
        assert_eq!(r.rewind_view(0).unwrap().remaining, Some(2));
        assert!(r.status(1).rewind_events.is_empty());
        assert!(r.rewind_act(0, op.clone(), now + 1).is_err());
        contact(&mut r, now + 60_000);
        r.rewind_act(0, op.clone(), now + 60_000).unwrap();
        assert!(r.rewind_act(1, approval, now + 60_000).is_err());
        contact(&mut r, now + 62_000);
        let elapsed = r.meta.clock.view.elapsed_ms;
        r.rewind_act(1, allow(&r), now + 62_000).unwrap();
        assert_eq!(r.meta.clock.view.elapsed_ms, elapsed);
        assert!(!r.meta.clock.view.paused);
        assert_eq!(r.rewind_view(1).unwrap().remaining, Some(1));
        attach(&mut r, now + 64_000);
        contact(&mut r, now + 120_000);
        assert!(r.rewind_act(0, op, now + 120_000).is_err());
        r.rewind_act(0, ask(&r), now + 120_000).unwrap();
        r.rewind_act(1, allow(&r), now + 120_000).unwrap();
        attach(&mut r, now + 122_000);
        contact(&mut r, now + 180_000);
        assert_eq!(r.rewind_view(0).unwrap().remaining, Some(0));
        assert!(r.rewind_act(0, ask(&r), now + 180_000).is_err());
    }

    #[tokio::test]
    async fn both_seats_preview_and_restore_across_opponent_turns_and_draws() {
        let (server, seats, prior) = practice().await;
        let target = *seats[0]
            .status()
            .await
            .unwrap()
            .take_back
            .unwrap()
            .timeline
            .last()
            .unwrap();
        let original = seats[0].frame(target).await.unwrap();
        for _ in 0..6 {
            let state = server.rooms.lock().await[seats[0].code()]
                .state
                .clone()
                .unwrap();
            let seat = &seats[state.decision_maker().unwrap()];
            let p = seat.read().await.unwrap().unwrap();
            seat.choose(p.revision, Choice::EndPhase).await.unwrap();
        }
        let current = seats[0].status().await.unwrap().take_back.unwrap();
        assert!(current.timeline.len() > 4);
        assert!(
            prior.turn()
                < server.rooms.lock().await[seats[0].code()]
                    .state
                    .as_ref()
                    .unwrap()
                    .turn()
        );
        let proposal = Ask {
            revision: current.revision,
            target_revision: target,
        };
        seats[0].rewind(proposal, None).await.unwrap();
        let status = seats[1].status().await.unwrap();
        assert!(status.clock.paused);
        let incoming = status.take_back.unwrap().pending.unwrap();
        assert!(incoming.description.contains("moves"));
        let preview = seats[1].frame(incoming.target_revision).await.unwrap();
        assert_eq!(preview.observation.view.viewer, 1);
        assert_eq!(preview.observation.decks[0], None);
        assert_eq!(
            preview.observation.view.turn,
            original.observation.view.turn
        );
        seats[1]
            .rewind(
                Accept {
                    request: incoming.request,
                    reason: None,
                },
                None,
            )
            .await
            .unwrap();
        let room = server.rooms.lock().await[seats[0].code()].clone();
        assert_eq!(room.state.as_ref(), Some(&prior));
        assert!(!room.previewable(0, current.revision));
        assert_eq!(room.rewound(), 1);
        assert!(
            room.rewind_view(0)
                .unwrap()
                .timeline
                .iter()
                .all(|&v| v < target)
        );
    }

    #[tokio::test]
    async fn program_must_answer_with_reason_and_v2_rebuilds_the_full_branch() {
        let (server, [a, b], prior) = practice_room(true).await;
        let previous = b.read().await.unwrap().unwrap();
        assert!(b.status().await.unwrap().rewind_events.is_empty());
        let op = ask(&server.rooms.lock().await[a.code()]);
        a.rewind(op, None).await.unwrap();
        let event = b
            .status()
            .await
            .unwrap()
            .take_back
            .unwrap()
            .pending
            .unwrap();
        let request = event.request;
        assert_eq!(
            b.frame(event.target_revision)
                .await
                .unwrap()
                .observation
                .view
                .viewer,
            1
        );
        for reason in [None, Some(" ".into()), Some("X".repeat(121))] {
            assert!(
                b.rewind(
                    Accept {
                        request: request.clone(),
                        reason
                    },
                    None
                )
                .await
                .is_err()
            );
        }
        let result = b
            .rewind(
                Accept {
                    request,
                    reason: Some("Practice allowed.".into()),
                },
                None,
            )
            .await
            .unwrap();
        let restored = b.read().await.unwrap().unwrap();
        assert_eq!(
            result.rewind_events,
            vec![RewindEvent {
                requested_by: 0,
                from_revision: previous.revision,
                target_revision: event.target_revision,
                to_revision: restored.revision,
            }]
        );
        assert_eq!(restored.revision, previous.revision + 1);
        assert_eq!(restored.observation.view.viewer, b.number());
        assert_eq!(restored.observation.decks[0], None);
        assert_eq!(restored.reveals, previous.reveals);
        assert_eq!(b.frame(restored.revision).await.unwrap(), restored);
        assert!(b.concede(previous.revision).await.is_err());
        assert!(
            result
                .match_log
                .unwrap()
                .last()
                .unwrap()
                .text
                .contains("Practice allowed.")
        );
        a.concede(a.read().await.unwrap().unwrap().revision)
            .await
            .unwrap();
        assert_eq!(
            b.status().await.unwrap().rewind_events,
            result.rewind_events
        );
        let room = server.rooms.lock().await[a.code()].clone();
        let mut record: PostGameRecord =
            serde_json::from_slice(&room.record_bytes().unwrap()).unwrap();
        assert_eq!(record.version, 2);
        let replay = record.rebuild_with(&room.game).unwrap();
        assert_eq!(record.seed, prior.seed().to_string());
        assert_eq!(replay.final_zones(), Some(tcggym_engine::save::FinalZones::from_finished(&prior)));
        assert_eq!(replay.state(replay.steps()).unwrap(), prior);
        assert_ne!(replay.state(replay.steps() - 1).unwrap(), prior);
        let file = room.download(0, "now".into(), true).unwrap();
        let full = download::Replay::open(file.as_bytes()).unwrap();
        assert_eq!(full.steps(), replay.steps());
        assert!(full.both_sides());
        for seat in 0..2 {
            assert_eq!(full.frame(full.steps(), seat).unwrap().final_zones, replay.final_zones());
            for step in 0..full.steps() {
                assert!(full.frame(step, seat).unwrap().final_zones.is_none());
            }
            let personal = room.download(seat, "now".into(), false).unwrap();
            let personal = download::Replay::open(personal.as_bytes()).unwrap();
            assert!(!personal.both_sides());
            assert!(personal.frame(0, 1 - seat).is_err());
            for step in 0..personal.steps() {
                let frame = personal.frame(step, seat).unwrap();
                assert!(frame.final_zones.is_none());
                assert!(frame.post_game_reveal.is_none());
                assert!(frame.observation.decks[1 - seat].is_none());
            }
        }
        // Older referees/clients omit ordered final zones. Their beta rewind
        // downloads still validate, but require the authorized record fallback.
        let legacy = ORDERED_REVIEW.scope(false, async {
            room.download(0, "now".into(), true).unwrap()
        }).await;
        let legacy = download::Replay::open(legacy.as_bytes()).unwrap();
        assert!(legacy.both_sides());
        assert_eq!(legacy.steps(), replay.steps());
        assert!(legacy.frame(legacy.steps(), 0).unwrap().final_zones.is_none());
        record.result["restorations"][0]["step"] = serde_json::json!(0);
        assert!(record.rebuild_with(&room.game).is_err());
    }

    #[tokio::test]
    async fn omitted_limit_defaults_to_two_and_null_keeps_playing_past_five() {
        let (server, [a, _], _) = practice().await;
        let mut r = server.rooms.lock().await[a.code()].clone();
        assert_eq!(r.meta.rewind_limit, Some(2));
        let mut payload = serde_json::json!({"action":"enter","rewind":true,"manifest": r.meta.manifest,
            "code":null,"deck":"test-red","program":null});
        let limit = |v: &serde_json::Value| {
            let Request::Enter { rewind_limit, .. } = serde_json::from_value(v.clone()).unwrap()
            else {
                panic!()
            };
            rewind_limit
        };
        assert_eq!(limit(&payload), Some(2));
        payload["rewind_limit"] = serde_json::Value::Null;
        assert_eq!(limit(&payload), None);
        r.meta.rewind_limit = None;
        let now = r.meta.clock.now();
        for n in 0..6 {
            let t = now + 60_000 * n;
            contact(&mut r, t);
            r.rewind_act(0, ask(&r), t).unwrap();
            r.rewind_act(1, allow(&r), t).unwrap();
            assert_eq!(r.rewind_view(0).unwrap().remaining, None);
            attach(&mut r, t + 1);
        }
        assert_eq!(r.rewound(), 6);
        let saved: Meta = serde_json::from_slice(&json(&r.meta).unwrap()).unwrap();
        let mut rebuilt = r.clone();
        rebuilt.meta.private_revision = 0;
        rebuilt.streams = Default::default();
        rebuilt.deal(r.state.as_ref().unwrap().seed()).unwrap();
        let mut commands = r
            .streams
            .iter()
            .enumerate()
            .flat_map(|(seat, s)| s.receipts.values().map(move |c| (seat, c)))
            .collect::<Vec<_>>();
        commands.sort_by_key(|(_, c)| c.private_revision);
        for (seat, c) in commands {
            rebuilt.play(seat, c.command, 0, None).unwrap();
            rebuilt.replay_amendment(&saved).unwrap();
        }
        assert_eq!(rebuilt.state, r.state);
        assert_eq!(rebuilt.rewound(), 6);
        for viewer in 0..2 {
            let events = rebuilt.status(viewer).rewind_events;
            assert_eq!(events.len(), 6);
            assert_eq!(events, r.status(viewer).rewind_events);
            assert!(
                events
                    .windows(2)
                    .all(|pair| pair[0].to_revision < pair[1].to_revision)
            );
            assert!(rebuilt.previewable(viewer, events[0].to_revision));
            assert!(
                !rebuilt
                    .rewind_view(viewer)
                    .unwrap()
                    .timeline
                    .contains(&events[0].to_revision)
            );
        }
    }

    #[tokio::test]
    async fn program_can_decline_without_an_event_and_keeps_public_knowledge_after_a_restore() {
        let (server, [a, _], _) = practice_room(true).await;
        let mut room = server.rooms.lock().await[a.code()].clone();
        let t = room.meta.clock.now();
        // Simulate a public reveal already delivered to the program.
        // A restore must preserve this evidence even if the card is now hidden.
        let frame = room.streams[1].frames.last_mut().unwrap();
        let mut prior: Position = serde_json::from_slice(&json(frame.as_ref()).unwrap()).unwrap();
        prior.reveals.push((0, "example".into()));
        *frame = Arc::new(prior);
        let from = frame.revision;
        room.rewind_act(0, ask(&room), t).unwrap();
        let request = room.rewind_view(1).unwrap().pending.unwrap().request;
        room.rewind_act(
            1,
            Decline {
                request,
                reason: Some("I cannot resume this decision.".into()),
            },
            t,
        )
        .unwrap();
        assert!(room.status(1).rewind_events.is_empty());
        assert_eq!(room.rewound(), 0);
        contact(&mut room, t + 60_000);
        room.rewind_act(0, ask(&room), t + 60_000).unwrap();
        let request = room.rewind_view(1).unwrap().pending.unwrap().request;
        room.rewind_act(
            1,
            Accept {
                request,
                reason: Some("Ready to resume.".into()),
            },
            t + 60_000,
        )
        .unwrap();
        let stream = &room.streams[1];
        assert_eq!(stream.rewind_events.len(), 1);
        assert_eq!(stream.rewind_events[0].from_revision, from);
        assert_eq!(
            stream.frames.last().unwrap().reveals,
            vec![(0, "example".to_owned())]
        );
    }
}

mod fleet;

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh --rollout"]
async fn release_rollout() {
    use std::env::var;
    let Ok(dir) = var("TCGGYM_ROLLOUT_TEST") else {
        return;
    };
    assert!(dir.starts_with("/tmp/tcggym-pg."));
    let sql = |query: &str| {
        let out = std::process::Command::new(var("TCGGYM_ROLLOUT_PSQL").unwrap())
            .args([
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
                "-h",
                &dir,
                "-p",
                &var("TCGGYM_ROLLOUT_PORT").unwrap(),
                "-d",
                "postgres",
                "-U",
                "postgres",
                "-c",
                query,
            ])
            .output()
            .unwrap();
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).to_string());
        }
        Ok(String::from_utf8(out.stdout).unwrap().trim().to_owned())
    };
    assert_eq!(sql("select test_only from game.referee").unwrap(), "t");
    sql(
        "select game.prepare_release(1),game.prepare_release(2),game.prepare_release(3);
         update game.deployments set machine=lpad(slot::text,14,'0')",
    )
    .unwrap();
    let open = |slot| {
        open_postgres(
            Server::public_packs()
                .unwrap()
                .loopback_test()
                .with_release(slot, format!("{slot:014}"))
                .unwrap(),
        )
    };
    let a = open(1).await.unwrap();
    assert!(open(1).await.err().unwrap().is::<WriterHeld>());
    assert_eq!(
        open(99).await.err().unwrap().to_string(),
        "Unknown deployment or retired front."
    );
    let deadlock = a
        .store
        .as_ref()
        .unwrap()
        .db
        .batch_execute("do $$ begin raise exception using errcode='40P01'; end $$")
        .await
        .unwrap_err();
    assert_eq!(sessions::write_error(deadlock.into()), Status::TOO_EARLY);
    assert!(!a.pulse().await.unwrap());
    assert!(sql("select game.promote(0,2)").is_err());
    sql("select game.promote(0,1)").unwrap();
    let (addr, task) = listen(&a, 0).await;
    let b = open(2).await.unwrap();
    assert!(!b.pulse().await.unwrap());
    let game = a.game("onepiece-ruleset").unwrap();
    let host = Seat::enter(&addr, game, "test-red".into(), None)
        .await
        .unwrap();
    assert!(sql("select game.promote(1,2)").is_err());
    let guest = Seat::enter(&addr, game, "test-green".into(), Some(host.code().into()))
        .await
        .unwrap();
    let g = host.status().await.unwrap().generation;
    host.ready(g).await.unwrap();
    guest.ready(g).await.unwrap();
    let before = wire(&host).await;
    sql("select game.promote(1,2)").unwrap();
    assert_eq!(before, wire(&host).await);
    assert_eq!(
        a.destination(br#"{"action":"program_invites"}"#, false)
            .await
            .unwrap()
            .unwrap(),
        "00000000000002"
    );
    let read = serde_json::to_vec(&Request::Read {
        key: host.admission.key.clone(),
    })
    .unwrap();
    assert_eq!(
        b.destination(&read, false).await.unwrap().unwrap(),
        "00000000000001"
    );
    // A second unhinted read must not query Postgres. Replayed requests
    // always consult it, even while the live owner is cached.
    sql("revoke execute on function game.route(text) from tcggym_referee").unwrap();
    assert_eq!(
        b.destination(&read, false).await.unwrap().unwrap(),
        "00000000000001"
    );
    assert_eq!(b.destination(&read, true).await, Err(FULL));
    sql("grant execute on function game.route(text) to tcggym_referee").unwrap();
    let (baddr, btask) = listen(&b, 0).await;
    let mut bp = pair(&baddr, game, ["test-green", "test-red"]).await;
    let c = open(3).await.unwrap();
    assert!(!c.pulse().await.unwrap());
    sql("select game.promote(2,3); select game.promote(3,1)").unwrap();
    assert_eq!(
        sql("select draining_since is null from game.deployments where slot=1").unwrap(),
        "t"
    );
    sql("select game.promote(1,3);update game.deployments set draining_since=now()-interval '25 hours' where slot=1").unwrap();
    assert!(!a.pulse().await.unwrap());
    assert_eq!(before, wire(&host).await);
    assert_eq!(
        sql("select count(*) from game.matches where finished_at is null").unwrap(),
        "2"
    );
    sql("begin; alter table game.matches disable trigger check_room; update game.matches set started_at=now()-interval '25 hours' where slot=1; alter table game.matches enable trigger check_room; commit").unwrap();
    assert!(!a.pulse().await.unwrap());
    assert_eq!(
        sql("select result->>'comparison' from game.matches where slot=1").unwrap(),
        "No result"
    );
    assert!(a.pulse().await.unwrap());
    assert!(!b.pulse().await.unwrap());
    assert_eq!(
        b.destination(&read, false).await.unwrap().unwrap(),
        "00000000000003"
    );
    assert_eq!(
        open(1).await.err().unwrap().to_string(),
        "Unknown deployment or retired front."
    );
    assert!(sql("select game.promote(3,1)").is_err());
    assert_eq!(sql("select count(*) from game.summaries").unwrap(), "1");
    let (caddr, ctask) = listen(&c, 0).await;
    let response = host
        .client
        .post(format!("http://{caddr}{PATH}"))
        .header("Content-Type", "application/json")
        .body(read)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), Status::OK);
    assert!(
        serde_json::from_slice::<Position>(&response.bytes().await.unwrap())
            .unwrap()
            .timeout
            .unwrap()
            .winner
            .is_none()
    );
    bp[0].concede(0).await.unwrap();
    assert_eq!(sql("select count(*) from game.summaries").unwrap(), "2");
    // While B drains, C serves the finished seat. A device transfer on C
    // must still revoke the old token if placement rolls back to B.
    let former = bp[0].admission.key.clone();
    bp[0].endpoint = format!("http://{caddr}{PATH}");
    bp[0].replace_session().await.unwrap();
    sql("select game.promote(3,2)").unwrap();
    bp[0].endpoint = format!("http://{baddr}{PATH}");
    let stale = serde_json::to_vec(&Request::Read { key: former }).unwrap();
    assert_eq!(post(&bp[0], stale).await.status(), Status::FORBIDDEN);
    assert!(bp[0].read().await.unwrap().is_some());
    task.abort();
    btask.abort();
    ctask.abort();
    drop((a, b, c));
    tokio::task::yield_now().await;
    fleet::exercise(sql).await;
}
