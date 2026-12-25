use super::*;
use crate::DesktopApp;
use tcggym_app::dto::PackSource;
use tcggym_server::host::Server;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::watch,
    time::timeout,
};

#[derive(Clone, Copy, PartialEq)]
enum Link {
    Up,
    Closed,
    Silent,
    Slow,
}

// An established connection stays black-holed after a network change. Only a
// fresh connection can reach the referee again.
async fn proxy(server: std::net::SocketAddr) -> (String, watch::Sender<Link>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (switch, mut link) = watch::channel(Link::Up);
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let state = *link.borrow_and_update();
            let mut changes = link.clone();
            tokio::spawn(async move {
                if state == Link::Closed {
                    return;
                }
                let mut peer = TcpStream::connect(server).await.unwrap();
                if state == Link::Slow {
                    tokio::time::sleep(Duration::from_millis(3200)).await;
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut peer).await;
                    return;
                }
                if state == Link::Up {
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut client, &mut peer) => return,
                        _ = changes.changed() => {}
                    }
                    if *changes.borrow() == Link::Closed {
                        return;
                    }
                }
                let mut buffer = [0; 4096];
                while let Ok(n) = client.read(&mut buffer).await {
                    if n == 0 {
                        break;
                    }
                }
                let _ = peer.shutdown().await;
            });
        }
    });
    (address, switch)
}

struct Pair {
    _dir: tempfile::TempDir,
    players: [(AppState, Rooms); 2],
    link: watch::Sender<Link>,
    id: u64,
}

impl Pair {
    async fn start() -> Self {
        let server = Server::public_packs().unwrap().loopback_test();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direct = listener.local_addr().unwrap();
        tokio::spawn(server.serve_fixture(listener));
        let (address, link) = proxy(direct).await;
        let dir = tempfile::tempdir().unwrap();
        let players = ["host", "guest"].map(|name| {
            let mut app = DesktopApp::new(dir.path().join(name));
            app.install(&PackSource::Onepiece).unwrap();
            (AppState(std::sync::Mutex::new(app)), Rooms::default())
        });
        let enter = |address, code| Action::Enter {
            session_name: None,
            rewind_limit: None,
            reviewed_timer: None,
            address,
            pack: "onepiece-ruleset".into(),
            selection: Some(RoomGame {
                manifest: None,
                program_deck: None,
                requested_program: None,
                version: "0.1.1".into(),
                format: Some("standard-2026-11-27".into()),
            }),
            deck: Deck::Registered("test-red".into()),
            code,
            rewind: false,
            has_program_seat: false,
        };
        let mut pair = Self {
            _dir: dir,
            players,
            link,
            id: 0,
        };
        let room = pair.run(0, enter(address, None)).await.unwrap();
        let id = room["game_id"].as_u64().unwrap();
        pair.id = id;
        let guest = pair
            .run(
                1,
                enter(
                    direct.to_string(),
                    Some(room["code"].as_str().unwrap().into()),
                ),
            )
            .await
            .unwrap();
        assert_eq!(guest["game_id"], id);
        let generation = pair.run(0, Action::Status { id }).await.unwrap()["generation"]
            .as_u64()
            .unwrap();
        for player in 0..2 {
            pair.run(player, Action::Ready { id, generation })
                .await
                .unwrap();
        }
        let first = pair.run(0, Action::Read { id }).await.unwrap();
        let actor = first["observation"]["view"]["decision_maker"]
            .as_u64()
            .unwrap() as usize;
        let board = pair.run(actor, Action::Read { id }).await.unwrap();
        let choice =
            serde_json::from_value(board["observation"]["view"]["legal_choices"][0].clone())
                .unwrap();
        pair.run(
            actor,
            Action::Choose {
                id,
                revision: board["online"]["revision"].as_u64().unwrap(),
                choice,
            },
        )
        .await
        .unwrap();
        pair
    }
    async fn run(&self, player: usize, action: Action) -> Res<Value> {
        let (app, rooms) = &self.players[player];
        dispatch(app, rooms, action, None).await
    }
}

async fn recover(cut: Link) {
    let pair = Pair::start().await;
    let id = pair.id;
    let board = pair.run(0, Action::Read { id }).await.unwrap();
    assert!(!pair.run(0, Action::Wait { id }).await.unwrap().is_null());
    pair.link.send_replace(cut);
    let (read, event) = tokio::join!(
        pair.run(0, Action::Read { id }),
        pair.run(0, Action::Wait { id })
    );
    assert!(read.is_err());
    if cut == Link::Silent {
        assert_eq!(read.unwrap_err(), tcggym_server::TROUBLE);
    }
    assert!(event.unwrap().is_null());
    pair.link.send_replace(Link::Up);
    let recovered = pair.run(0, Action::Read { id }).await.unwrap();
    assert_eq!(recovered["online"]["revision"], board["online"]["revision"]);
    assert_eq!(recovered["observation"], board["observation"]);
    let pushed = timeout(Duration::from_secs(2), pair.run(0, Action::Wait { id }))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pushed["board"]["observation"], board["observation"]);
}

#[tokio::test]
async fn recovery_closed_socket() {
    recover(Link::Closed).await;
}

#[tokio::test]
async fn recovery_silent_socket() {
    recover(Link::Silent).await;
}

#[tokio::test]
async fn recovery_leave_during_stalled_read() {
    let pair = Pair::start().await;
    let id = pair.id;
    let board = pair.run(0, Action::Read { id }).await.unwrap();
    let revision = board["online"]["revision"].as_u64().unwrap();
    let rooms = &pair.players[0].1;
    rooms.0.lock().await.remember(id, None).await.unwrap();
    pair.link.send_replace(Link::Silent);
    let read = pair.run(0, Action::Read { id });
    tokio::pin!(read);
    assert!(
        timeout(Duration::from_millis(150), &mut read)
            .await
            .is_err()
    );
    timeout(Duration::from_millis(2300), async {
        pair.run(0, Action::Abandon { id, revision }).await.unwrap();
        pair.run(0, Action::Close { id }).await.unwrap();
    })
    .await
    .expect("leaving must not wait behind a stalled read");
    assert!(rooms.0.lock().await.live.is_none());
    tokio::time::sleep(Duration::from_millis(100)).await;
    pair.link.send_replace(Link::Up);
    timeout(Duration::from_secs(8), async {
        // The desktop flushes the shared queue when the network returns.
        departure::flush(rooms, &crate::accounts::Accounts::default()).await.unwrap();
        loop {
            let other = pair.run(1, Action::Read { id }).await.unwrap();
            if other["status"] == "over" {
                assert_eq!(other["outcome"]["winner"], 1);
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the opponent must see the departure");
}

#[tokio::test]
async fn recovery_offline_leave_survives_restart() {
    let mut pair = Pair::start().await;
    let id = pair.id;
    let revision = pair.run(0, Action::Read { id }).await.unwrap()["online"]["revision"]
        .as_u64()
        .unwrap();
    let entry = Arc::new(keyring::Entry::new_with_credential(Box::<
        keyring::mock::MockCredential,
    >::default()));
    entry.set_password("fixture").unwrap();
    let rooms = &pair.players[0].1;
    let seat = rooms.0.lock().await.active[&id].0.clone();
    let saved = StoredSeat {
        owner: "owner".into(),
        entry: entry.clone(),
        value: "fixture".into(),
    };
    rooms.0.lock().await.live = Some((id, Some(saved)));
    pair.link.send_replace(Link::Closed);
    pair.run(0, Action::Abandon { id, revision }).await.unwrap();
    pair.run(0, Action::Close { id }).await.unwrap();
    assert!(entry.get_password().is_ok_and(|saved| saved != "fixture"));
    pair.players[0].1 = Rooms::default();
    // A fresh registry has only the credential slot. Production decodes a
    // hosted seat here. The fixture maps the mock value to the loopback seat.
    let decode = |saved: &str| {
        assert_eq!(saved, "fixture");
        Ok(seat.clone())
    };
    let rooms = &pair.players[0].1;
    let accounts = crate::accounts::Accounts::default();
    assert!(departure::load(rooms, entry.clone(), "owner", decode).await.unwrap().is_none());
    assert!(departure::flush(rooms, &accounts).await.is_err());
    pair.link.send_replace(Link::Up);
    departure::flush(rooms, &accounts).await.unwrap();
    let restore = departure::load(rooms, entry.clone(), "owner", decode).await.unwrap();
    assert!(restore.is_none());
    assert!(!pair.players[0].1.in_room().await);
    assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
    assert_eq!(
        pair.run(1, Action::Read { id }).await.unwrap()["status"],
        "over"
    );
}

#[tokio::test]
async fn recovery_stale_leave_cannot_touch_another_seat() {
    let pair = Pair::start().await;
    let id = pair.id;
    let entry = Arc::new(keyring::Entry::new_with_credential(Box::<
        keyring::mock::MockCredential,
    >::default()));
    entry.set_password("new seat").unwrap();
    let rooms = &pair.players[0].1;
    let old = StoredSeat {
        owner: "owner".into(),
        entry: entry.clone(),
        value: "old seat".into(),
    };
    rooms.0.lock().await.live = Some((id, Some(old)));
    pair.run(0, Action::LeaveLobby { id: id + 1 })
        .await
        .unwrap();
    assert!(rooms.0.lock().await.live.is_some());
    let other = Pair::start().await;
    pair.run(0, Action::LeaveLobby { id }).await.unwrap();
    departure::flush(rooms, &crate::accounts::Accounts::default()).await.unwrap();
    pair.run(0, Action::Close { id }).await.unwrap();
    let saved = departure::load(rooms, entry, "owner", |_| {
        panic!("a normal credential is never a pending departure")
    })
    .await
    .unwrap();
    assert_eq!(saved.as_deref(), Some("new seat"));
    assert!(rooms.0.lock().await.jobs.is_empty());
    assert_eq!(pair.run(1, Action::Read { id }).await.unwrap()["status"], "over");
    assert_ne!(other.run(1, Action::Read { id: other.id }).await.unwrap()["status"], "over");
}

fn mock_slot() -> Arc<keyring::Entry> {
    Arc::new(keyring::Entry::new_with_credential(Box::<keyring::mock::MockCredential>::default()))
}

#[tokio::test]
async fn recovery_unreadable_marker_is_discarded() {
    let entry = mock_slot();
    entry.set_password(r#"{"pending":{"leaving":"Lobby","credential":"broken"}}"#).unwrap();
    assert!(departure::load(&Rooms::default(), entry.clone(), "owner", |_| Err(STORE.into())).await.unwrap().is_none());
    assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
}

#[tokio::test]
async fn recovery_starts_delivery_without_an_account_or_a_relaunch() {
    let pair = Pair::start().await;
    let id = pair.id;
    let entry = mock_slot();
    entry.set_password("fixture").unwrap();
    pair.players[0].1.0.lock().await.live = Some((id, Some(StoredSeat {owner:"owner".into(), entry, value:"fixture".into()})));
    pair.run(0, Action::LeaveLobby { id }).await.unwrap();
    timeout(Duration::from_secs(2), async {
        while pair.run(1, Action::Read { id }).await.unwrap()["status"] != "over" {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }).await.expect("the lobby started while the leave was offline");
}

#[tokio::test]
async fn recovery_locked_store_still_delivers_from_memory() {
    let pair = Pair::start().await;
    let id = pair.id;
    let mock = keyring::mock::MockCredential::default();
    use keyring::credential::CredentialApi;
    mock.set_password("fixture").unwrap();
    mock.set_error(keyring::Error::Invalid("mock".into(), "locked".into()));
    let entry = Arc::new(keyring::Entry::new_with_credential(Box::new(mock)));
    let rooms = &pair.players[0].1;
    rooms.0.lock().await.live = Some((id, Some(StoredSeat {owner:"owner".into(), entry:entry.clone(), value:"fixture".into()})));
    pair.run(0, Action::Abandon { id, revision: 0 }).await.unwrap();
    assert!(!rooms.in_room().await);
    assert!(departure::load(rooms, entry, "owner", |_| panic!("already in memory")).await.unwrap().is_none());
    timeout(Duration::from_secs(2), async {
        while pair.run(1, Action::Read { id }).await.unwrap()["status"] != "over" {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }).await.expect("a locked store must not cancel delivery");
}

#[tokio::test]
async fn recovery_slow_working_read() {
    let pair = Pair::start().await;
    let id = pair.id;
    pair.link.send_replace(Link::Closed);
    let _ = pair.run(0, Action::Read { id }).await;
    pair.link.send_replace(Link::Slow);
    assert!(pair.run(0, Action::Read { id }).await.is_ok());
}

#[tokio::test]
async fn recovery_slow_background_leave() {
    let pair = Pair::start().await;
    let id = pair.id;
    let entry = mock_slot();
    let seat = pair.players[0].1.0.lock().await.active[&id].0.clone();
    entry.set_password(r#"{"pending":{"leaving":{"Game":{"revision":0}},"credential":"fixture"}}"#).unwrap();
    pair.link.send_replace(Link::Closed);
    let _ = pair.run(0, Action::Read { id }).await;
    pair.link.send_replace(Link::Slow);
    let rooms = Rooms::default();
    departure::load(&rooms, entry, "owner", |_| Ok(seat.clone())).await.unwrap();
    departure::flush(&rooms, &crate::accounts::Accounts::default()).await.unwrap();
    assert_eq!(pair.run(1, Action::Read { id }).await.unwrap()["status"], "over");
}

#[tokio::test]
async fn recovery_previous_id_leaves_only_the_successor() {
    let pair = Pair::start().await;
    let rooms = &pair.players[0].1;
    let mut registry = rooms.0.lock().await;
    let old = pair.id - 1;
    registry.remember(old, None).await.unwrap();
    registry.remember(pair.id, None).await.unwrap();
    drop(registry);
    departure::queue(rooms, old, Departure::Between).await.unwrap();
    assert!(!rooms.in_room().await);
    timeout(Duration::from_secs(2), async {
        while pair.run(1, Action::Read { id: pair.id }).await.unwrap()["status"] != "over" {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }).await.unwrap();
}

#[tokio::test]
async fn recovery_failed_delivery_allows_another_seat_and_survives_restart() {
    let pair = Pair::start().await;
    let id = pair.id;
    let seat = pair.players[0].1.0.lock().await.active[&id].0.clone();
    let entry = mock_slot();
    entry.set_password(r#"{"pending":{"leaving":"Lobby","credential":"old"}}"#).unwrap();
    let other = mock_slot();
    other.set_password("another account").unwrap();
    let decode = |_: &str| Ok(seat.clone());
    let rooms = Rooms::default();
    pair.link.send_replace(Link::Closed);
    assert!(departure::load(&rooms, entry.clone(), "owner", decode).await.unwrap().is_none());
    departure::before_admission(&rooms, "owner", None).await;
    assert!(departure::pending(&rooms, "owner").await);
    assert!(!departure::pending(&rooms, "other").await);
    assert_eq!(rooms.0.lock().await.jobs.len(), 1);
    departure::save(&entry, "new").await.unwrap();
    let restarted = Rooms::default();
    assert_eq!(departure::load(&restarted, entry.clone(), "owner", decode).await.unwrap().as_deref(), Some("new"));
    assert_eq!(restarted.0.lock().await.jobs.len(), 1);
    pair.link.send_replace(Link::Up);
    departure::before_admission(&restarted, "other", None).await;
    assert_eq!(restarted.0.lock().await.jobs.len(), 1);
    let signed_out = crate::accounts::Accounts::default();
    departure::flush(&restarted, &signed_out).await.unwrap();
    assert_eq!(entry.get_password().unwrap(), "new");
    assert_eq!(other.get_password().unwrap(), "another account");
    assert_eq!(pair.run(1, Action::Read { id }).await.unwrap()["status"], "over");
    // Nothing left to do, so a signed-out app must stop scheduling retries.
    departure::flush(&restarted, &signed_out).await.unwrap();
}

#[tokio::test]
async fn recovery_only_persists_the_latest_leave() {
    let pair = Pair::start().await;
    let rooms = &pair.players[0].1;
    let id = pair.id;
    let seat = rooms.0.lock().await.active[&id].clone();
    pair.link.send_replace(Link::Closed);
    let entry = mock_slot();
    for index in 0..5 {
        let value = format!("fixture-{index}");
        departure::save(&entry, &value).await.unwrap();
        let mut registry = rooms.0.lock().await;
        registry.active.insert(id, seat.clone());
        registry.live = Some((id, Some(StoredSeat { owner: "owner".into(), entry: entry.clone(), value })));
        drop(registry);
        departure::queue(rooms, id, Departure::Lobby).await.unwrap();
    }
    assert_eq!(rooms.0.lock().await.jobs.len(), 5);
    let restarted = Rooms::default();
    assert!(departure::load(&restarted, entry, "owner", |v| {
        assert_eq!(v, "fixture-4");
        Ok(seat.0.clone())
    }).await.unwrap().is_none());
    assert_eq!(restarted.0.lock().await.jobs.len(), 1);
}

#[tokio::test]
async fn recovery_windows_slot_fits_two_full_seats() {
    let entry = mock_slot();
    let raw = json!({
        "admission": {"key":{"code":"A".repeat(12),"token":"x".repeat(64)},"seat":1},
        "manifest":{"protocol":2,"engine":"0.1.40","pack":"p".repeat(32),"catalog":"a".repeat(64),
            "pack_version":"1.2.345-beta.123+cards.1.2.345","ruleset":"r".repeat(32),
            "rules_version":"1.2.345-beta.123","format":"f".repeat(32)},
        "targeted":false,"beta":false,"next":u64::MAX - (1 << 32)
    });
    let seat = Seat::from_credential(serde_json::from_value(raw).unwrap()).unwrap();
    let value = serde_json::to_string(&seat.credential().unwrap()).unwrap();
    entry.set_password(&value).unwrap();
    let rooms = Rooms::default();
    assert!(departure::load(&rooms, entry.clone(), "owner", |_| unreachable!()).await.unwrap() == Some(value.clone()));
    let saved = StoredSeat { entry: entry.clone(), value: value.clone(), owner: "owner".into() };
    saved.mark(Departure::Game { revision: u64::MAX }).await.unwrap();
    departure::save(&entry, &value).await.unwrap();
    let units = entry.get_password().unwrap().encode_utf16().count();
    assert!(units <= 1280, "{units} UTF-16 units");
}

#[tokio::test]
async fn recovery_retries_only_the_store_after_delivery() {
    let pair = Pair::start().await;
    let id = pair.id;
    let seat = pair.players[0].1.0.lock().await.active[&id].0.clone();
    let rooms = Rooms::default();
    let entry = mock_slot();
    entry.set_password(r#"{"pending":{"leaving":"Lobby","credential":"old"}}"#).unwrap();
    departure::load(&rooms, entry.clone(), "owner", |_| Ok(seat.clone())).await.unwrap();
    entry.get_credential().downcast_ref::<keyring::mock::MockCredential>().unwrap()
        .set_error(keyring::Error::Invalid("mock".into(), "locked".into()));
    let accounts = crate::accounts::Accounts::default();
    assert!(departure::flush(&rooms, &accounts).await.is_err());
    assert_eq!(pair.run(1, Action::Read { id }).await.unwrap()["status"], "over");
    assert!(!departure::pending(&rooms, "owner").await);
    pair.link.send_replace(Link::Closed);
    assert!(departure::flush(&rooms, &accounts).await.is_err());
    assert!(entry.get_password().is_ok());
    let job = rooms.0.lock().await.jobs[0].clone();
    job.retry_store_now().await;
    departure::flush(&rooms, &accounts).await.unwrap();
    assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
}

#[tokio::test]
async fn recovery_retries_failed_save_while_waiting_for_sign_in() {
    let pair = Pair::start().await;
    let rooms = &pair.players[0].1;
    let entry = mock_slot();
    entry.set_password("fixture").unwrap();
    entry.get_credential().downcast_ref::<keyring::mock::MockCredential>().unwrap()
        .set_error(keyring::Error::Invalid("mock".into(), "locked".into()));
    let saved = StoredSeat { entry: entry.clone(), value: "fixture".into(), owner: "owner".into() };
    rooms.0.lock().await.live = Some((pair.id, Some(saved)));
    departure::queue(rooms, pair.id, Departure::Between).await.unwrap();
    let accounts = crate::accounts::Accounts::default();
    assert!(departure::flush(rooms, &accounts).await.is_err());
    assert_eq!(entry.get_password().unwrap(), "fixture");
    let job = rooms.0.lock().await.jobs[0].clone();
    job.retry_store_now().await;
    assert!(departure::flush(rooms, &accounts).await.is_err());
    assert!(entry.get_password().unwrap().contains("Between"));
}

#[tokio::test]
async fn recovery_unavailable_seat_can_leave_without_a_catalog_or_saved_entry() {
    let pair = Pair::start().await;
    let rooms = Rooms::default();
    let seat = pair.players[0].1.0.lock().await.active[&pair.id].0.clone();
    let saved = StoredSeat { entry: mock_slot(), value: "fixture".into(), owner: "owner".into() };
    rooms.0.lock().await.unavailable = Some((42, saved, seat));
    departure::queue(&rooms, 41, Departure::Lobby).await.unwrap();
    assert!(rooms.0.lock().await.unavailable.is_some());
    departure::queue(&rooms, 42, Departure::Lobby).await.unwrap();
    departure::flush(&rooms, &crate::accounts::Accounts::default()).await.unwrap();
    assert_eq!(pair.run(1, Action::Read { id: pair.id }).await.unwrap()["status"], "over");
}
