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
    assert!(departure::drain(entry.clone(), None, decode).await.is_err());
    pair.link.send_replace(Link::Up);
    let restore = departure::drain(entry.clone(), None, decode).await.unwrap();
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
        entry: entry.clone(),
        value: "old seat".into(),
    };
    rooms.0.lock().await.live = Some((id, Some(old)));
    pair.run(0, Action::LeaveLobby { id: id + 1 })
        .await
        .unwrap();
    assert!(rooms.0.lock().await.live.is_some());
    assert!(pair.run(0, Action::LeaveLobby { id }).await.is_err());
    pair.run(0, Action::Close { id }).await.unwrap();
    let saved = departure::drain(entry, None, |_| {
        panic!("a normal credential is never a pending departure")
    })
    .await
    .unwrap();
    assert_eq!(saved.as_deref(), Some("new seat"));
    assert_ne!(
        pair.run(1, Action::Read { id }).await.unwrap()["status"],
        "over"
    );
}
