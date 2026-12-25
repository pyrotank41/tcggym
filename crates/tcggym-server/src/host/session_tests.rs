use super::tests::{beta_files, listen, open_postgres, players};
use super::*;

async fn referees() -> (Server, Server) {
    let mut main = Server::public_packs().unwrap().with_sessions(true);
    main.gate = Gate::Fixture(players());
    let main = open_postgres(main).await.unwrap();
    let mut beta = Server::from_catalogs_where([beta_files()], true)
        .unwrap()
        .with_sessions(true);
    beta.gate = Gate::Fixture(players());
    let url = std::env::var("TCGGYM_TEST_BETA_DATABASE_URL").unwrap();
    let ca = std::fs::read(std::env::var_os("TCGGYM_TEST_CA").unwrap()).unwrap();
    (
        main,
        beta.postgres_records(&url, Some(&ca), Records::Beta)
            .await
            .unwrap(),
    )
}

fn deck(i: usize) -> Deck {
    Deck::Registered(["test-red", "test-green"][i].into())
}
fn access(i: usize) -> Option<&'static str> {
    Some(["fixture-0", "fixture-1"][i])
}
#[test]
fn session_limits_distinguish_missing_unlimited_and_disabled() {
    let server = Server::public_packs().unwrap();
    let g = server
        .catalogs
        .iter()
        .find(|c| c.game.supports_rewind())
        .unwrap();
    let manifest = Manifest::new(&g.game);
    let legacy = serde_json::json!({"manifest":manifest, "timer":Timer::Store, "rewind":true, "post_game_reveal":false});
    let mut setup: SessionSetup = serde_json::from_value(legacy).unwrap();
    assert_eq!(setup.rewind_limit, Some(2));
    for limit in [Some(2), Some(5), None] {
        setup.rewind_limit = limit;
        let wire = serde_json::to_value(&setup).unwrap();
        assert_eq!(wire.get("rewind_limit"), Some(&serde_json::json!(limit)));
        assert_eq!(serde_json::from_value::<SessionSetup>(wire).unwrap(), setup);
    }
    let mut enter = serde_json::json!({"action":"session_enter","manifest":manifest,"deck":deck(0),"rewind":true});
    assert!(matches!(
        serde_json::from_value::<Request>(enter.clone()).unwrap(),
        Request::SessionEnter {
            rewind_limit: Some(2),
            ..
        }
    ));
    enter["rewind_limit"] = serde_json::Value::Null;
    assert!(matches!(
        serde_json::from_value::<Request>(enter).unwrap(),
        Request::SessionEnter {
            rewind_limit: None,
            ..
        }
    ));
}

async fn play(seats: &[Seat; 2], loser: usize) {
    let first = seats[0].read().await.unwrap().unwrap();
    let actor = &seats[first.observation.view.decision_maker.unwrap()];
    let p = actor.read().await.unwrap().unwrap();
    actor
        .choose(p.revision, p.observation.view.legal_choices[0])
        .await
        .unwrap();
    let p = seats[loser].read().await.unwrap().unwrap();
    assert!(seats[loser].concede(p.revision).await.unwrap().finished());
}

#[tokio::test]
#[ignore = "disposable loopback PostgreSQL only"]
async fn sessions_two_clients_rematch_then_switch_to_beta() {
    let (main, beta) = referees().await;
    let (a, main_task) = listen(&main, 0).await;
    let (b, beta_task) = listen(&beta, 0).await;
    let game = main.game("onepiece-ruleset").unwrap();
    let beta_game = &beta.catalogs[0].game;
    let host = Seat::enter_session(&a, game, deck(0), None, Some("River".into()), access(0))
        .await
        .unwrap();
    assert!(
        Seat::enter_room(
            &b,
            beta_game,
            deck(0),
            None,
            None,
            access(0),
            RoomOptions::default()
        )
        .await
        .err()
        .unwrap()
        .contains("open session")
    );
    let code = host.code().to_owned();
    let before = host.status().await.unwrap();
    let mut setup = host.session_read(&a).await.unwrap().setup;
    setup.timer = Timer::Custom { minutes: 17 };
    let host = host
        .edit_session(&a, before.generation, setup.clone(), deck(0), access(0))
        .await
        .unwrap();
    assert_eq!(host.code(), code);
    assert_eq!(host.status().await.unwrap().clock.timer, setup.timer);
    assert!(
        host.edit_session(&a, before.generation, setup.clone(), deck(0), access(0))
            .await
            .is_err()
    );
    let guest = Seat::enter_session(
        &a,
        game,
        deck(1),
        Some(code.clone()),
        Some("Sky".into()),
        access(1),
    )
    .await
    .unwrap();
    let initial = host.status().await.unwrap();
    assert!(
        host.edit_session(&a, initial.generation, setup, deck(0), access(0))
            .await
            .is_err()
    );
    let refreshed = host.stay_lobby().await.unwrap();
    assert_eq!(initial.generation, refreshed.generation);
    assert_eq!(refreshed.lobby_ms, Some(LOBBY_IDLE_MS));
    guest.leave_lobby().await.unwrap();
    assert_eq!(
        host.status().await.unwrap().invite.as_deref(),
        Some(code.as_str())
    );
    let guest = Seat::enter_session(
        &a,
        game,
        deck(1),
        Some(code.clone()),
        Some("Sky".into()),
        access(1),
    )
    .await
    .unwrap();
    let status = host.status().await.unwrap();
    assert_eq!(status.names[1].as_deref(), Some("Sky"));
    assert_eq!(status.session_id.as_ref(), Some(&code));
    host.ready(status.generation).await.unwrap();
    guest.ready(status.generation).await.unwrap();
    let mut seats = [host, guest];
    play(&seats, 0).await;
    assert!(seats[0].rematch(access(0)).await.is_err());
    let chat = SessionAction::Message {
        id: 42,
        text: "Another game?".into(),
    };
    seats[0]
        .session_act(&a, chat.clone(), access(0))
        .await
        .unwrap();
    seats[0].session_act(&a, chat, access(0)).await.unwrap();
    let full = seats[1].session_read(&b).await.unwrap();
    assert_eq!(full.messages.len(), 1);
    let small = seats[1]
        .session_changes(&a, Some(full.content_version))
        .await
        .unwrap();
    assert!(small.messages.is_empty() && small.games.is_empty());
    assert_eq!(small.game_count, 1);
    for (index, (address, g)) in [(&a, game), (&b, beta_game.as_ref())]
        .into_iter()
        .enumerate()
    {
        let view = seats[0].session_read(&a).await.unwrap();
        assert_eq!(view.id, code);
        assert_eq!(view.games.len(), index + 1);
        assert_eq!(view.score, [index as i32, 1]);
        assert!(seats[1].session_read(&a).await.unwrap().present);
        let mut setup = view.setup;
        setup.manifest = Manifest::new(g);
        if index == 1 {
            setup.timer = Timer::Custom { minutes: 17 };
            if g.supports_rewind() {
                setup.rewind = true;
                setup.rewind_limit = None;
            }
        }
        let proposal = SessionAction::Offer {
            share_record: false,
            program_deck: None,
            setup: setup.clone(),
            deck: deck(0),
        };
        seats[0]
            .session_act(address, proposal.clone(), access(0))
            .await
            .unwrap();
        assert!(
            seats[1]
                .session_act(address, proposal, access(1))
                .await
                .is_err()
        );
        let offer = seats[1].session_read(address).await.unwrap().offer.unwrap();
        assert_eq!(offer.setup, setup);
        let accept = SessionAction::Accept {
            offer: offer.id,
            deck: deck(1),
        };
        assert!(
            seats[0]
                .session_act(address, accept.clone(), access(0))
                .await
                .is_err()
        );
        assert!(
            seats[1]
                .session_act(address, accept.clone(), access(0))
                .await
                .is_err()
        );
        let (x, y) = tokio::join!(
            seats[1].session_act(address, accept.clone(), access(1)),
            seats[1].session_act(address, accept, access(1))
        );
        assert!(x.is_ok() ^ y.is_ok(), "one deal {x:?} {y:?}");
        let view = seats[0].session_read(&a).await.unwrap();
        let next = view.next.unwrap();
        assert_ne!(next, seats[0].code());
        assert_eq!(view.beta, index == 1);
        for i in 0..2 {
            let seat = seats[i]
                .session_next(address, &next, setup.manifest.clone(), access(i))
                .await
                .unwrap();
            assert_eq!(seat.number(), i);
            let status = seat.status().await.unwrap();
            assert_eq!(status.clock.timer, setup.timer);
            assert_eq!(status.rewind_limit, setup.rewind_limit);
            seats[i] = seat;
        }
        play(&seats, 1).await;
    }
    let view = seats[0].session_read(&a).await.unwrap();
    assert_eq!(view.score, [2, 1]);
    assert_eq!(view.games.len(), 3);
    assert_eq!(view.game_count, 3);
    assert_eq!(view.messages.len(), 1);
    for (server, count) in [(&main, 2), (&beta, 1)] {
        let store = server.store.as_ref().unwrap();
        assert_eq!(
            store
                .db
                .query(
                    &store
                        .records
                        .sql("select match_id from game.summaries where session_id=$1"),
                    &[&code]
                )
                .await
                .unwrap()
                .len(),
            count
        );
    }
    seats[0]
        .session_act(&a, SessionAction::Leave, access(0))
        .await
        .unwrap();
    assert_eq!(
        seats[1].session_read(&a).await.unwrap().ending.as_deref(),
        Some("left")
    );
    assert!(seats[1].session_read(&a).await.unwrap().messages.is_empty());
    let host = Seat::enter_session(&a, game, deck(0), None, None, access(0))
        .await
        .unwrap();
    let old = Seat::enter_as(
        &a,
        game,
        "test-green".into(),
        Some(host.code().into()),
        None,
        access(1),
    )
    .await
    .unwrap();
    assert!(host.status().await.unwrap().session_id.is_none());
    assert!(old.status().await.unwrap().session_id.is_none());
    host.leave_lobby().await.unwrap();
    main_task.abort();
    beta_task.abort();
}

#[test]
fn program_invites_only_serialize_the_requested_program_list() {
    let server = Server::public_packs().unwrap();
    let mut invite = ProgramInvite {
        session_id: Some("session".into()),
        program_deck: None,
        timer: Some(Timer::Store),
        rewind: true,
        rewind_limit: None,
        invite_status: None,
        code: "ABCDEFGHIJKL".into(),
        public_id: "visitor".into(),
        manifest: Manifest::new(&server.catalogs[0].game),
    };
    assert!(
        serde_json::to_value(&invite)
            .unwrap()
            .get("program_deck")
            .is_none()
    );
    for requested in [
        deck(1),
        Deck::List {
            cards: vec![("example".into(), 1)],
        },
    ] {
        invite.program_deck = Some(requested.clone());
        let wire = serde_json::to_value(&invite).unwrap();
        assert!(wire.get("deck").is_none());
        assert_eq!(wire["program_deck"], serde_json::json!(requested));
        assert!(wire["rewind_limit"].is_null());
        assert_eq!(
            serde_json::from_value::<ProgramInvite>(wire).unwrap(),
            invite
        );
    }
}

#[tokio::test]
#[ignore = "disposable loopback PostgreSQL only"]
async fn session_program_invites_and_rematches_bind_the_same_registered_recipient() {
    let (main, _) = referees().await;
    let (address, task) = listen(&main, 0).await;
    let game = main.game("onepiece-ruleset").unwrap();
    let recipient = "fixture-3";
    let host = Seat::enter_session_with(
        &address,
        game,
        deck(0),
        None,
        None,
        access(0),
        false,
        Some(0),
        Some(Timer::Store),
        Some("sample-4".into()),
        Some(deck(1)),
    )
    .await
    .unwrap();
    let inbox = || Seat::program_invites(&address, recipient);
    let join = |invite, list, account| {
        Seat::enter_room(
            &address,
            game,
            list,
            Some(invite),
            Some(Program {
                program_name: "Test".into(),
                level: "One".into(),
            }),
            Some(account),
            RoomOptions::default(),
        )
    };
    let first = inbox().await.unwrap().pop().unwrap();
    assert_eq!(first.session_id.as_deref(), Some(host.code()));
    assert_eq!(first.program_deck, Some(deck(1)));
    assert_eq!(first.timer, Some(Timer::Store));
    assert!(join(first.code.clone(), deck(0), recipient).await.is_err());
    let worker = join(first.code, deck(1), recipient).await.unwrap();
    let generation = host.status().await.unwrap().generation;
    assert!(
        worker
            .configure_deck(generation, deck(0), Timer::Store)
            .await
            .is_err()
    );
    worker.ready(generation).await.unwrap();
    assert!(host.ready(generation).await.is_err());
    assert!(!worker.status().await.unwrap().started);
    host.ready_with_program(generation, "sample-4".into(), access(0))
        .await
        .unwrap();
    let seats = [host, worker];
    assert!(seats[1].post_game_record(Some(recipient)).await.is_err());
    play(&seats, 1).await;
    assert!(seats[1].status().await.unwrap().chosen_by.is_some());
    seats[1].post_game_record(Some(recipient)).await.unwrap();
    let host = &seats[0];
    let summary = host.session_read(&address).await.unwrap();
    assert_eq!(summary.program_id.as_deref(), Some("sample-4"));
    let proposal = |share_record| SessionAction::Offer {
        share_record,
        setup: summary.setup.clone(),
        deck: deck(0),
        program_deck: Some(deck(1)),
    };
    assert!(
        host.session_act(&address, proposal(false), access(0))
            .await
            .is_err()
    );
    assert!(inbox().await.unwrap().is_empty());
    let proposal = proposal(true);
    host.session_act(&address, proposal.clone(), access(0))
        .await
        .unwrap();
    let next = inbox().await.unwrap().pop().unwrap();
    assert_eq!(next.session_id, first.session_id);
    assert!(
        Seat::room_preview(&address, &next.code, Some("fixture-4"))
            .await
            .is_err()
    );
    let preview = Seat::room_preview(&address, &next.code, Some(recipient))
        .await
        .unwrap();
    assert_eq!(preview.manifest, summary.setup.manifest);
    assert_eq!(preview.timer, Some(summary.setup.timer));
    assert_eq!(next.program_deck, Some(deck(1)));
    let decline = InviteStatus::Declined {
        reason: DeclineReason::Unsupported,
        component: None,
        message: Some("Select a different deck.".into()),
        action: None,
    };
    assert!(
        Seat::set_invite_status(&address, "fixture-4", next.code.clone(), decline.clone())
            .await
            .is_err()
    );
    Seat::set_invite_status(&address, recipient, next.code.clone(), decline.clone())
        .await
        .unwrap();
    assert_eq!(
        host.session_read(&address)
            .await
            .unwrap()
            .offer
            .unwrap()
            .reply,
        Some(decline)
    );
    assert!(join(next.code.clone(), deck(1), recipient).await.is_err());
    host.session_act(
        &address,
        SessionAction::Cancel { offer: next.code },
        access(0),
    )
    .await
    .unwrap();
    host.session_act(&address, proposal, access(0))
        .await
        .unwrap();
    let next = inbox().await.unwrap().pop().unwrap();
    assert!(join(next.code.clone(), deck(1), "fixture-4").await.is_err());
    assert!(join(next.code.clone(), deck(0), recipient).await.is_err());
    let worker = join(next.code, deck(1), recipient).await.unwrap();
    assert!(worker.status().await.unwrap().started);
    assert!(worker.status().await.unwrap().chosen_by.is_some());
    let next = host.session_read(&address).await.unwrap().next.unwrap();
    let host = host
        .session_next(&address, &next, summary.setup.manifest, access(0))
        .await
        .unwrap();
    let seats = [host, worker];
    play(&seats, 0).await;
    seats[1].post_game_record(Some(recipient)).await.unwrap();
    seats[0]
        .session_act(&address, SessionAction::Leave, access(0))
        .await
        .unwrap();
    task.abort();
}

#[test]
fn named_sessions_cannot_start_without_the_matching_record_grant() {
    let server = Server::public_packs().unwrap();
    let game = server.game("onepiece-ruleset").unwrap();
    let manifest = Manifest::new(game);
    let cat = server.catalog(&manifest).unwrap();
    let mut room = Room::new(
        cat.game.clone(),
        manifest.clone(),
        None,
        Some(1),
        false,
        0,
    )
    .unwrap();
    room.meta.session_id = Some("session".into());
    for i in 0..2 {
        room.join(
            i,
            Member {
                owner: Some(format!("person-{i}")),
                program: (i == 1).then(|| Program {
                    program_name: "Example".into(),
                    level: "One".into(),
                }),
                program_id: (i == 1).then(|| "sample".into()),
                digest: [i as u8; 32],
                deck: deck(i),
            },
            0,
        )
        .unwrap();
    }
    // Even if a legacy target is restored, ordinary Ready cannot opt in.
    room.meta.target = Some(Target {
        shares_on_ready: true,
        id: "sample".into(),
        account: "person-1".into(),
        person: "person-0".into(),
        created: 0,
        pending: false,
        reply: None,
    });
    let ready = |generation, chosen_program| Request::Ready {
        key: Key {
            code: "session".into(),
            token: "test".into(),
        },
        generation,
        manifest: manifest.clone(),
        chosen_program,
    };
    let generation = room.meta.generation;
    let mut restored = room.clone();
    restored.meta.ready[0] = true;
    assert!(restored.request(1, ready(generation, None), 0).is_err());
    assert!(!restored.status(1).started);
    let mut plain = room.clone();
    plain.request(1, ready(generation, None), 0).unwrap();
    assert!(plain.request(0, ready(generation, None), 0).is_err());
    assert!(!plain.status(1).started);
    assert!(!plain.meta.ready[0]);
    assert!(plain.status(1).chosen_by.is_none());
    assert!(
        room.request(0, ready(generation, Some("other".into())), 0)
            .is_err()
    );
    room.request(0, ready(generation, Some("sample".into())), 0)
        .unwrap();
    assert_eq!(room.status(1).chosen_by.as_deref(), Some("person-0"));
    room.advance(90_001).unwrap();
    assert!(room.meta.chosen_program.is_none());
    let generation = room.meta.generation;
    assert!(room.request(0, ready(generation, None), 90_002).is_err());
    assert!(room.status(1).chosen_by.is_none());
    room.request(0, ready(generation, Some("sample".into())), 90_003)
        .unwrap();
    room.request(1, ready(generation, None), 90_004).unwrap();
    assert!(room.status(1).started);
}

#[tokio::test]
#[ignore = "disposable loopback PostgreSQL only"]
async fn published_decks_are_atomic_scoped_and_clearable() {
    let (main, beta) = referees().await;
    let (address, task) = listen(&main, 0).await;
    let (beta_address, beta_task) = listen(&beta, 0).await;
    let game = main.game("onepiece-ruleset").unwrap();
    let m = Manifest::new(game);
    let beta_manifest = Manifest::new(&beta.catalogs[0].game);
    assert!(
        Seat::session_catalog(&address, m.pack_id(), Some("fixture-3"))
            .await
            .unwrap()
            .contains(&m)
    );
    let entry = program_decks::example(game);
    let read = || Seat::program_decks(&address, "fixture-0", "sample-4", m.clone());
    let write = |who, decks| Seat::set_program_decks(&address, who, m.clone(), decks);
    assert!(write("fixture-0", vec![entry.clone()]).await.is_err());
    let menu: Vec<_> = (0..32)
        .map(|i| ProgramDeck {
            id: format!("menu-{i}"),
            ..entry.clone()
        })
        .collect();
    write("fixture-3", menu.clone()).await.unwrap();
    assert_eq!(read().await.unwrap(), menu);
    // The same publisher has different registrations on main and beta.
    let read_beta = || {
        Seat::program_decks(
            &beta_address,
            "fixture-0",
            "program-9",
            beta_manifest.clone(),
        )
    };
    assert!(read_beta().await.unwrap().is_empty());
    let read_other = || Seat::program_decks(&address, "fixture-0", "sample-5", m.clone());
    assert!(read_other().await.unwrap().is_empty());
    write("fixture-4", vec![entry.clone()]).await.unwrap();
    assert_eq!(read_other().await.unwrap(), vec![entry.clone()]);
    assert_eq!(read().await.unwrap(), menu);
    write("fixture-4", vec![]).await.unwrap();
    assert_eq!(read().await.unwrap(), menu);
    assert!(
        Seat::program_decks(
            &beta_address,
            "fixture-0",
            "sample-4",
            beta_manifest.clone()
        )
        .await
        .is_err()
    );
    assert!(
        Seat::set_program_decks(&beta_address, "fixture-3", m.clone(), vec![entry.clone()])
            .await
            .is_err()
    );
    let beta_menu = vec![entry.clone()];
    Seat::set_program_decks(
        &beta_address,
        "fixture-3",
        beta_manifest.clone(),
        beta_menu.clone(),
    )
    .await
    .unwrap();
    assert_eq!(read_beta().await.unwrap(), beta_menu);
    let mut stale = m.clone();
    stale.catalog.push('x');
    assert!(
        Seat::set_program_decks(&address, "fixture-3", stale, vec![])
            .await
            .is_err()
    );
    let mut broken = entry.clone();
    broken.deck = Deck::List {
        cards: vec![("unknown".into(), 1)],
    };
    assert!(write("fixture-3", vec![entry, broken]).await.is_err());
    assert_eq!(read().await.unwrap(), menu);
    write("fixture-3", vec![]).await.unwrap();
    assert!(read().await.unwrap().is_empty());
    assert_eq!(read_beta().await.unwrap(), beta_menu);
    Seat::set_program_decks(&beta_address, "fixture-3", beta_manifest, vec![])
        .await
        .unwrap();
    beta_task.abort();
    task.abort();
}

#[tokio::test]
async fn departure_waits_for_sign_in_and_stops_on_a_refused_lobby_leave() {
    let server = Server::public_packs().unwrap().loopback_test();
    let (address, _) = listen(&server, 0).await;
    let game = server.games().find(|g| g.deck_index("test-red").is_some()).unwrap();
    let seat = Seat::enter_room(
        &address, game, deck(0), None, None, None,
        RoomOptions { has_program_seat: true, ..Default::default() },
    ).await.unwrap();
    // No account means no session read, even when the endpoint cannot answer.
    let quiet = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let main = quiet.local_addr().unwrap().to_string();
    assert_eq!(Departure::Between.deliver(&seat, None, &main, &main).await.unwrap_err(), NEEDS_ACCOUNT);
    assert!(tokio::time::timeout(Duration::from_millis(50), quiet.accept()).await.is_err());
    assert_eq!(seat.leave_lobby().await.unwrap_err(), CONFLICT);
    Departure::Lobby.deliver(&seat, None, &address, &address).await.unwrap();
}

// Exercise the native client's departure against a real session and both channels.
#[tokio::test]
#[ignore = "disposable loopback PostgreSQL only"]
async fn departure_session_transitions() {
    let (main, beta) = referees().await;
    let (a, main_task) = listen(&main, 0).await;
    let (b, beta_task) = listen(&beta, 0).await;
    let game = main.games().find(|g| g.deck_index("test-red").is_some() && g.deck_index("test-green").is_some()).unwrap();
    for phase in ["finished", "next", "started", "edited"] {
        let host = Seat::enter_session(&a, game, deck(0), None, None, access(0)).await.unwrap();
        if phase == "edited" {
            let generation = host.status().await.unwrap().generation;
            let mut setup = host.session_read(&a).await.unwrap().setup;
            setup.timer = Timer::Custom { minutes: 17 };
            drop(host.edit_session(&a, generation, setup.clone(), deck(0), access(0)).await.unwrap());
            assert_eq!(host.status().await.unwrap().clock.timer, setup.timer);
            Departure::Lobby.deliver(&host, None, &a, &b).await.unwrap();
            assert_eq!(host.status().await.unwrap_err(), NO_ROOM);
            continue;
        }
        let guest = Seat::enter_session(&a, game, deck(1), Some(host.code().into()), None, access(1)).await.unwrap();
        let generation = host.status().await.unwrap().generation;
        host.ready(generation).await.unwrap();
        guest.ready(generation).await.unwrap();
        let seats = [host, guest];
        if phase == "started" {
            Departure::Lobby.deliver(&seats[0], None, &a, &b).await.unwrap();
            assert!(seats[1].read().await.unwrap().unwrap().finished());
        } else {
            play(&seats, 1).await;
            let finished = seats[1].read().await.unwrap().unwrap();
            if phase == "next" {
                let mut setup = seats[0].session_read(&a).await.unwrap().setup;
                assert!(seats[1].session_read(&a).await.unwrap().present);
                setup.manifest = Manifest::new(&beta.catalogs[0].game);
                seats[0].session_act(&b, SessionAction::Offer {
                    share_record: false, program_deck: None, setup: setup.clone(), deck: deck(0),
                }, access(0)).await.unwrap();
                let offer = seats[1].session_read(&b).await.unwrap().offer.unwrap();
                seats[1].session_act(&b, SessionAction::Accept { offer: offer.id, deck: deck(1) }, access(1)).await.unwrap();
                let next = seats[1].session_read(&a).await.unwrap().next.unwrap();
                let other = seats[1].session_next(&b, &next, setup.manifest, access(1)).await.unwrap();
                assert_eq!(Departure::Between.deliver(&seats[0], None, &a, &b).await.unwrap_err(), NEEDS_ACCOUNT);
                assert!(Departure::Between.deliver(&seats[0], access(1), &a, &b).await.is_err());
                assert!(!other.read().await.unwrap().unwrap().finished());
                Departure::Between.deliver(&seats[0], access(0), &a, &b).await.unwrap();
                assert!(other.read().await.unwrap().unwrap().finished());
            } else {
                Departure::Game { revision: 0 }.deliver(&seats[0], access(0), &a, &b).await.unwrap();
                assert_eq!(seats[1].session_read(&a).await.unwrap().ending.as_deref(), Some("left"));
            }
            assert_eq!(seats[1].read().await.unwrap().unwrap().revision, finished.revision);
        }
        assert!(seats[1].session_read(&a).await.unwrap().ending.is_some());
    }
    main_task.abort();
    beta_task.abort();
}
