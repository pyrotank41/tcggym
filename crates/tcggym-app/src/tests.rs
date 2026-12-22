use super::*;
use std::collections::BTreeSet;
use tcggym_engine::observation::Observation;

const SEED: u64 = 4_242_424_242_424_242;

fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/app-test-scratch").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn app(name: &str) -> App {
    App::new(scratch(name)).with_seed_source(|| SEED)
}

fn req(human_seat: usize) -> StartRequest {
    StartRequest { pack_id: "onepiece-ruleset".into(), decks: vec!["test-red".into(), "test-green".into()], human_seat, seed: None }
}

/// Play the human seat with a simple generator of its own (a different one from the programs').
fn human_pick(n: usize, k: &mut u64) -> usize {
    *k = k.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*k >> 33) as usize) % n
}

/// Drive a whole game. `each` sees every snapshot (first the start, then after every move).
fn play_out(a: &mut App, id: u32, mut k: u64, mut each: impl FnMut(&App, &GameSnapshot)) -> GameSnapshot {
    let mut snap = a.game_snapshot(id).unwrap();
    each(a, &snap);
    for _ in 0..100_000 {
        snap = match snap.status {
            Status::Over => return snap,
            Status::WaitingForOpponent => a.program_move(id).unwrap(),
            Status::YourMove => {
                let legal = &snap.observation.view.legal_choices;
                assert!(!legal.is_empty());
                let c = legal[human_pick(legal.len(), &mut k)];
                a.choose(id, c).unwrap()
            }
        };
        each(a, &snap);
    }
    panic!("game did not end");
}

#[test]
fn the_included_pack_loads_with_its_card_catalog() {
    let mut a = app("pack");
    let p = a.load_pack(&PackSource::Onepiece).unwrap();
    assert_eq!(p.pack_id, "onepiece-ruleset");
    assert!(p.bundled);
    assert_eq!(p.cards.len(), 35);
    assert_eq!(p.art, "player-source");
    assert_eq!(p.decks.len(), 2);
    assert!(p.zones.iter().any(|z| z.name == "hand" && z.visibility == "owner"));
    assert!(p.cards.iter().all(|c| c.support.status == "not-started" || c.support.status == "verified" || c.support.status == "needs-block"));
    assert!(p.formats.iter().any(|f| f.effective_on.is_some()));
}

#[test]
fn a_pack_folder_loads_like_the_bundled_game_and_bad_folders_are_refused() {
    let mut a = app("folder");
    let fixture = op_test_pack_dir();
    a.grant_pack_folder(&fixture).unwrap();
    let from_folder = a.load_pack(&PackSource::Folder { path: fixture.display().to_string() }).unwrap();
    let bundled = a.load_pack(&PackSource::Onepiece).unwrap();
    assert_eq!(from_folder.cards, bundled.cards);
    assert!(!from_folder.bundled);
    let empty = scratch("empty");
    a.grant_pack_folder(&empty).unwrap();
    assert!(a.load_pack(&PackSource::Folder { path: empty.display().to_string() }).is_err());
    assert!(a.grant_pack_folder(Path::new("/nonexistent/nothing")).is_err());
    assert!(a.load_pack(&PackSource::Folder { path: "/nonexistent/nothing".into() }).is_err());
}

#[cfg(unix)]
#[test]
fn a_pack_folder_with_a_link_is_refused() {
    let d = scratch("link");
    std::fs::write(d.join("real.json"), "{}").unwrap();
    std::os::unix::fs::symlink(d.join("real.json"), d.join("alias.json")).unwrap();
    let mut la = app("link-app");
    la.grant_pack_folder(&d).unwrap();
    let e = la.load_pack(&PackSource::Folder { path: d.display().to_string() }).unwrap_err();
    assert!(e.contains("symbolic link"), "{e}");
}

#[test]
fn the_seed_stays_private_until_the_game_ends() {
    for seat in 0..2 {
        let mut a = app(&format!("seed{seat}"));
        a.load_pack(&PackSource::Onepiece).unwrap();
        let id = a.start_game(&req(seat)).unwrap().game_id;
        let mut seen = 0;
        let end = play_out(&mut a, id, 9, |_, s| {
            let json = serde_json::to_string(s).unwrap();
            seen += 1;
            if s.status != Status::Over {
                assert!(!json.contains(&SEED.to_string()), "seed shown during play");
                assert!(s.outcome.is_none());
            }
        });
        assert!(seen > 10);
        assert_eq!(end.outcome.unwrap().seed, SEED.to_string(), "revealed at the end");
    }
}

#[test]
fn an_explicit_seed_is_used_and_a_bad_seed_is_refused() {
    let mut a = app("explicit");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let mut r = req(0);
    r.seed = Some("12345".into());
    let one = a.start_game(&r).unwrap();
    let two = a.start_game(&r).unwrap();
    // Same seed, same deal: the human's hand is identical.
    let hand = |s: &GameSnapshot| serde_json::to_string(&s.observation.view.players[0].zones).unwrap();
    assert_eq!(hand(&one), hand(&two));
    r.seed = Some("banana".into());
    assert!(a.start_game(&r).is_err());
    r.seed = Some("-1".into());
    assert!(a.start_game(&r).is_err());
}

/// Every card of the real state as (seat, zone, handle, id), read from the engine's own save.
fn real_cards(state: &State) -> Vec<(usize, usize, u32, String)> {
    let save = state.save();
    let mut out = Vec::new();
    for (seat, p) in save.players.iter().enumerate() {
        for (zi, z) in p.zones.iter().enumerate() {
            out.extend(z.iter().map(|c| (seat, zi, c.handle.0, c.card.clone())));
        }
    }
    out
}

/// Every handle number the observation names outside its `exposed` list (zones, choices,
/// questions, the queue).
fn named_handles(obs: &Observation) -> BTreeSet<u32> {
    fn walk(v: &serde_json::Value, out: &mut BTreeSet<u32>) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, x) in m {
                    if matches!(k.as_str(), "handle" | "card" | "attacker" | "source" | "target") {
                        if let Some(n) = x.as_u64() {
                            out.insert(n as u32);
                        }
                    }
                    walk(x, out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(obs).unwrap();
    v.as_object_mut().unwrap().remove("exposed");
    let mut out = BTreeSet::new();
    walk(&v, &mut out);
    out
}

/// What the real state says `viewer` may not see, checked against what the interface was given:
/// - each zone shows exactly the real cards (same handle and id, same order) or only a count;
/// - no hidden card's handle is named anywhere (zones, choices, questions, queue), except the
///   cards of the viewer's own question (the engine lists those in `exposed`), and the `exposed`
///   list names only handles that something else in the observation really names;
/// - a card id that exists in the whole game only in hidden zones is shown nowhere, not even in
///   the log. (An id that also has a visible copy cannot be told apart by name; those cards are
///   covered by the handle checks above instead.)
/// Returns how many hidden cards were examined.
fn check_view_against_state(state: &State, zone_vis: &[String], viewer: usize, obs: &Observation, log: &[LogEntry], names: &BTreeMap<&str, &str>, seen: &mut BTreeSet<String>) -> usize {
    // Cards the viewer has seen face up at any time (a card can return to a hidden zone later).
    for p in &obs.view.players {
        for z in &p.zones {
            for c in z.cards.iter().flatten() {
                seen.insert(c.id.clone());
                for a in &c.attached {
                    seen.insert(a.id.clone());
                }
            }
        }
    }
    let real = real_cards(state);
    // Cards lying face up inside a hidden zone are public: the view lists them with their position.
    let save = state.save();
    let face_up_real: BTreeSet<u32> = save.players.iter().flat_map(|p| p.zones.iter().flatten()).filter(|c| c.face_up).map(|c| c.handle.0).collect();
    for p in &obs.view.players {
        for (zi, z) in p.zones.iter().enumerate() {
            let truth: Vec<(usize, u32, String)> = save.players[p.seat].zones[zi].iter().enumerate().filter(|(_, c)| c.face_up).map(|(i, c)| (i, c.handle.0, c.card.clone())).collect();
            let shown: Vec<(usize, u32, String)> = z.face_up.iter().map(|f| (f.pos, f.card.handle.0, f.card.id.clone())).collect();
            if z.cards.is_some() {
                assert!(shown.is_empty(), "face-up list for a zone that is shown in full");
            } else {
                assert_eq!(shown, truth, "face-up cards of seat {} zone {zi}", p.seat);
                for (_, _, id) in &shown {
                    seen.insert(id.clone());
                }
            }
        }
    }
    let hidden_for_viewer = |seat: usize, zi: usize| match zone_vis[zi].as_str() {
        "public" => false,
        "owner" => seat != viewer,
        _ => true,
    };
    // 1. Zones.
    for p in &obs.view.players {
        for (zi, z) in p.zones.iter().enumerate() {
            let truth: Vec<(u32, &str)> = real.iter().filter(|c| c.0 == p.seat && c.1 == zi).map(|c| (c.2, c.3.as_str())).collect();
            assert_eq!(z.count, truth.len(), "count of seat {} zone {zi}", p.seat);
            match &z.cards {
                Some(cards) => {
                    assert!(!hidden_for_viewer(p.seat, zi), "contents of a hidden zone were sent (seat {} zone {zi})", p.seat);
                    let shown: Vec<(u32, &str)> = cards.iter().map(|c| (c.handle.0, c.id.as_str())).collect();
                    assert_eq!(shown, truth, "zone contents differ from the real state");
                }
                None => assert!(hidden_for_viewer(p.seat, zi), "a visible zone was withheld"),
            }
        }
    }
    // 2. Handles.
    let named = named_handles(obs);
    let exposed: BTreeSet<u32> = obs.exposed.iter().flatten().flatten().map(|h| h.0).collect();
    let mut examined = 0;
    for (seat, zi, h, _) in &real {
        if !hidden_for_viewer(*seat, *zi) || face_up_real.contains(h) {
            continue;
        }
        examined += 1;
        if *seat != viewer {
            assert!(!named.contains(h) && !exposed.contains(h), "handle {h} of seat {seat}'s hidden zone {zi} reached the viewer");
        } else if named.contains(h) {
            assert!(exposed.contains(h), "the viewer's own hidden card {h} is named without being listed as exposed");
        }
    }
    for h in &exposed {
        assert!(named.contains(h), "exposed handle {h} is named by nothing");
    }
    // 3. Ids that exist only in hidden zones, in the data and in the log.
    let json = serde_json::to_string(obs).unwrap();
    let log_text: String = log.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
    for (seat, zi, hd, cid) in &real {
        if !hidden_for_viewer(*seat, *zi) || *seat == viewer || face_up_real.contains(hd) {
            continue;
        }
        // (a card id the viewer holds itself, even in its own deck, may be named in its own questions)
        let only_hidden = !seen.contains(cid) && real.iter().filter(|c| &c.3 == cid).all(|c| hidden_for_viewer(c.0, c.1) && c.0 != viewer);
        if only_hidden {
            assert!(!json.contains(&format!("\"{cid}\"")), "hidden id {cid} in the observation");
            assert!(!log_text.contains(names[cid.as_str()]), "hidden card name {} in the log: {log_text}", names[cid.as_str()]);
        }
    }
    examined
}

fn zone_visibility(pack: &PackInfo) -> Vec<String> {
    pack.zones.iter().map(|z| z.visibility.clone()).collect()
}

/// The interface must never be handed a hidden card, checked against the real state at every step
/// of live games (both seats), and again for every frame of the replays of those games.
#[test]
fn no_hidden_card_reaches_the_interface_in_play_or_in_replays() {
    let (examined, compared_frames) = leak_run(PackSource::Onepiece, req, 4, "leak");
    assert!(examined > 1000, "the check really ran ({examined})");
    assert!(compared_frames > 100);
}

fn leak_run(source: PackSource, request: fn(usize) -> StartRequest, games: u64, tag: &str) -> (usize, usize) {
    let mut examined = 0usize;
    let mut compared_frames = 0usize;
    for seat in 0..2 {
        for k in 0..games {
            let mut a = app(&format!("{tag}{seat}-{k}"));
            if let PackSource::Folder { path } = &source {
                a.grant_pack_folder(Path::new(path)).unwrap();
            }
            let pack = a.load_pack(&source).unwrap();
            let vis = zone_visibility(&pack);
            let names: BTreeMap<&str, &str> = pack.cards.iter().map(|c| (c.id.as_str(), c.name.as_str())).collect();
            let id = a.start_game(&request(seat)).unwrap().game_id;
            let mut snaps: Vec<GameSnapshot> = Vec::new();
            let mut ever_seen: BTreeSet<String> = BTreeSet::new();
            play_out(&mut a, id, k, |a, s| {
                let sess = a.games.get(&id).unwrap();
                examined += check_view_against_state(&sess.state, &vis, seat, &s.observation, &s.log, &names, &mut ever_seen);
                snaps.push(s.clone());
            });
            // Replay frames: both seats, every step, against a state rebuilt from the replay alone.
            let path = a.export_replay(id, None).unwrap();
            a.grant_replay_file(Path::new(&path)).unwrap();
            let info = a.open_replay(&ReplaySource::Path { path }).unwrap();
            let r = a.replays.get(&info.replay_id).unwrap();
            let mut st = State::new(r.game.clone(), r.replay.seed, &r.replay.decks).unwrap();
            assert_eq!(snaps.len(), info.total_steps + 1, "one snapshot per step");
            let mut replay_seen: [BTreeSet<String>; 2] = [BTreeSet::new(), BTreeSet::new()];
            for step in 0..=info.total_steps {
                if step > 0 {
                    st.apply(r.replay.choices[step - 1]).unwrap();
                }
                for viewer in 0..2 {
                    let f = a.replay_frame(info.replay_id, step, viewer).unwrap();
                    examined += check_view_against_state(&st, &vis, viewer, &f.observation, &f.log, &names, &mut replay_seen[viewer]);
                    if viewer == seat {
                        // The replay shows the human's seat exactly as the live game did.
                        assert_eq!(f.observation, snaps[step].observation, "step {step}");
                        compared_frames += 1;
                    }
                }
            }
            let live_log: Vec<String> = snaps.iter().flat_map(|s| s.log.iter().map(|l| l.text.clone())).collect();
            let frame_log: Vec<String> = a.replay_frame(info.replay_id, info.total_steps, seat).unwrap().log.into_iter().map(|l| l.text).collect();
            assert_eq!(live_log, frame_log);
        }
    }
    (examined, compared_frames)
}

#[test]
fn only_the_humans_own_moves_are_accepted() {
    let mut a = app("moves");
    a.load_pack(&PackSource::Onepiece).unwrap();
    // The seeded flip gives the opening decision to seat one.
    let s = a.start_game(&req(0)).unwrap();
    assert_eq!(s.status, Status::WaitingForOpponent);
    assert!(a.choose(s.game_id, Choice::EndPhase).unwrap_err().contains("not your move"));
    let s = a.start_game(&req(1)).unwrap();
    assert_eq!(s.status, Status::YourMove);
    assert!(a.program_move(s.game_id).is_err());
    // A choice outside the legal list is refused and changes nothing.
    let bad = Choice::Select { card: tcggym_engine::state::Handle(99_999) };
    assert!(a.choose(s.game_id, bad).is_err());
    assert_eq!(a.game_snapshot(s.game_id).unwrap().observation, s.observation);
    assert!(a.choose(77, Choice::Pass).is_err());
}

#[test]
fn every_move_is_logged_in_plain_words() {
    let mut a = app("log");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    let mut lines = Vec::new();
    play_out(&mut a, id, 3, |_, s| lines.extend(s.log.iter().map(|l| l.text.clone())));
    assert!(lines.iter().any(|l| l.starts_with("You play ")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("Opponent ")));
    assert!(lines.iter().any(|l| l.contains("phase")));
}

#[test]
fn conceding_ends_the_game_and_shows_the_seed() {
    let mut a = app("concede");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    let s = a.concede(id).unwrap();
    assert_eq!(s.status, Status::Over);
    let o = s.outcome.unwrap();
    assert_eq!(o.reason, OutcomeReason::Conceded);
    assert_eq!(o.winner, Some(1));
    assert_eq!(o.conceded_by, Some(0));
    assert_eq!(o.seed, SEED.to_string());
    assert!(a.choose(id, Choice::EndPhase).is_err());
    assert!(a.program_move(id).is_err());
    assert!(a.concede(id).is_err());
    assert!(a.save_game(id).is_err());
    // A conceded game can still be exported and watched.
    let path = a.export_replay(id, None).unwrap();
    assert!(path.ends_with(".replay.json"));
}

#[test]
fn a_replay_is_refused_while_the_game_is_running() {
    let mut a = app("early");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    assert!(a.export_replay(id, None).unwrap_err().contains("over"));
    assert!(!scratch_has_replays(&a));
}

fn scratch_has_replays(a: &App) -> bool {
    a.data_dir.join("replays").read_dir().map(|mut r| r.next().is_some()).unwrap_or(false)
}

#[test]
fn a_finished_game_exports_a_replay_the_viewer_can_step_through() {
    let mut a = app("replay");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    let end = play_out(&mut a, id, 5, |_, _| {});
    let path = a.export_replay(id, None).unwrap();
    let listing = a.list_replays().unwrap();
    assert_eq!(listing.len(), 1);
    assert!(listing[0].label.as_ref().and_then(|label| label.detail.as_ref()).is_some());
    // Open it in a fresh app (a different run), by file path.
    let mut b = app("replay-viewer");
    b.grant_replay_file(Path::new(&path)).unwrap();
    let info = b.open_replay(&ReplaySource::Path { path: path.clone() }).unwrap();
    assert_eq!(info.pack_id, "onepiece-ruleset");
    assert_eq!(info.outcome, end.outcome);
    assert_eq!(info.total_steps, listing[0].steps);
    // Also by its name in the app folder.
    assert!(a.open_replay(&ReplaySource::Saved { id: listing[0].id.clone() }).is_ok());
    let first = b.replay_frame(info.replay_id, 0, 0).unwrap();
    assert!(serde_json::to_value(&first).unwrap().get("final_zones").is_none());
    assert!(first.log.is_empty());
    let last = b.replay_frame(info.replay_id, info.total_steps, 0).unwrap();
    assert_eq!(last.final_zones.as_ref().unwrap().len(), 2);
    assert_eq!(last.log.len(), info.total_steps);
    // The final frame is the final table the player saw.
    assert_eq!(last.observation.view.players, end.observation.view.players);
    assert_eq!(last.observation.view.result, end.observation.view.result);
    // The other seat's point of view works too, and the frames step one choice at a time.
    let mid = info.total_steps / 2;
    let f1 = b.replay_frame(info.replay_id, mid, 1).unwrap();
    assert_eq!(f1.observation.view.viewer, 1);
    assert_eq!(f1.log.len(), mid);
    assert!(b.replay_frame(info.replay_id, info.total_steps + 1, 0).is_err());
    assert!(b.replay_frame(info.replay_id, 0, 5).is_err());
    // Writing to a chosen place works; the name must end in .json.
    let to = scratch("export-dest").join("mine.json");
    a.grant_export_dest(&to, false).unwrap();
    a.export_replay(id, Some(&to.display().to_string())).unwrap();
    b.grant_replay_file(&to).unwrap();
    assert!(b.open_replay(&ReplaySource::Path { path: to.display().to_string() }).is_ok());
    let txt = scratch("export-txt").join("x.txt");
    a.grant_export_dest(&txt, false).unwrap();
    assert!(a.export_replay(id, Some(&txt.display().to_string())).is_err());
}

#[test]
fn damaged_or_foreign_replays_are_refused() {
    let mut a = app("badreplay");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    play_out(&mut a, id, 5, |_, _| {});
    let path = a.export_replay(id, None).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let d = scratch("badreplay-files");
    for n in ["a", "b", "c", "d", "nope"] {
        std::fs::write(d.join(format!("{n}.json")), "{}").unwrap();
        a.grant_replay_file(&d.join(format!("{n}.json"))).unwrap();
    }
    // Altered result.
    let altered = text.replace("\"final_turn\"", "\"final_turn_x\"");
    std::fs::write(d.join("a.json"), altered).unwrap();
    assert!(a.open_replay(&ReplaySource::Path { path: d.join("a.json").display().to_string() }).is_err());
    // Truncated.
    std::fs::write(d.join("b.json"), &text[..text.len() / 2]).unwrap();
    assert!(a.open_replay(&ReplaySource::Path { path: d.join("b.json").display().to_string() }).is_err());
    // Another pack.
    std::fs::write(d.join("c.json"), text.replace("onepiece-ruleset", "other-pack")).unwrap();
    assert!(a.open_replay(&ReplaySource::Path { path: d.join("c.json").display().to_string() }).unwrap_err().contains("load that pack"));
    // Not a replay at all, a missing file, a bad name.
    std::fs::write(d.join("d.json"), "[1,2,3]").unwrap();
    assert!(a.open_replay(&ReplaySource::Path { path: d.join("d.json").display().to_string() }).is_err());
    std::fs::remove_file(d.join("nope.json")).unwrap();
    assert!(a.open_replay(&ReplaySource::Path { path: d.join("nope.json").display().to_string() }).is_err());
    assert!(a.open_replay(&ReplaySource::Saved { id: "../x".into() }).is_err());
}

#[test]
fn a_saved_game_resumes_exactly_and_finishes() {
    let mut a = app("save");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    // Play a few moves.
    let mut snap = a.game_snapshot(id).unwrap();
    let mut k = 11;
    for _ in 0..12 {
        snap = match snap.status {
            Status::WaitingForOpponent => a.program_move(id).unwrap(),
            Status::YourMove => {
                let l = &snap.observation.view.legal_choices;
                a.choose(id, l[human_pick(l.len(), &mut k)]).unwrap()
            }
            Status::Over => break,
        };
    }
    assert_ne!(snap.status, Status::Over);
    let info = a.save_game(id).unwrap();
    assert_eq!(info.id, "save-1");
    let second = a.save_game(id).unwrap();
    assert_eq!(second.id, "save-2");
    // The file holds the seed (it is private app data); no snapshot does.
    let file = std::fs::read_to_string(a.data_dir.join("saves/save-1.json")).unwrap();
    assert!(file.contains(&SEED.to_string()));
    // Resume in a fresh app.
    let mut b = App::new(a.data_dir.clone());
    assert_eq!(b.list_saves().unwrap().len(), 2);
    let resumed = b.load_game("save-1").unwrap();
    assert_eq!(resumed.observation, snap.observation);
    assert_eq!(resumed.status, snap.status);
    assert!(!serde_json::to_string(&resumed).unwrap().contains(&SEED.to_string()));
    // Delete works; bad names are refused.
    b.delete_save("save-1").unwrap();
    assert_eq!(b.list_saves().unwrap().len(), 1);
    assert!(b.load_game("../save-2").is_err());
    assert!(b.load_game("save-9").is_err());
    // Both copies, played the same way, end the same way (programs are reproducible per move).
    let end_a = play_out(&mut a, id, 77, |_, _| {});
    let end_b = play_out(&mut b, resumed.game_id, 77, |_, _| {});
    assert_eq!(end_a.outcome, end_b.outcome);
    // A finished game leaves no save behind (see the replay tests below).
    assert!(b.save_game(resumed.game_id).is_err(), "finished game");
    assert!(a.list_saves().unwrap().is_empty());
}

#[test]
fn equal_seeds_and_deck_names_do_not_retire_another_games_saves() {
    let mut a = app("save-pack");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let mut other = bundled_files(ONEPIECE_FILES);
    let manifest = &mut other.iter_mut().find(|(p, _)| p == "manifest.json").unwrap().1;
    *manifest = manifest.replace("onepiece-ruleset", "another-game");
    a.load_pack_files(&other, false).unwrap();
    let first = a.start_game(&req(0)).unwrap().game_id;
    let second = a.start_game(&StartRequest { pack_id: "another-game".into(), ..req(0) }).unwrap().game_id;
    for id in [first, second, first] { a.save_game(id).unwrap(); }
    a.concede(first).unwrap();
    let saves = a.list_saves().unwrap();
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0].pack_id, "another-game");
    a.export_replay(first, None).unwrap();
    assert!(a.load_game(&saves[0].id).is_err());
    a.close_game(second);
    a.load_game(&saves[0].id).unwrap();
}

#[test]
fn saves_die_with_the_game_so_a_replay_cannot_reveal_a_resumable_game() {
    let mut a = app("save-then-concede");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    // Play a little, save (twice), then try the attack: concede, export, view the opponent's seat.
    a.save_game(id).unwrap();
    let mut snap = a.game_snapshot(id).unwrap();
    let mut k = 3;
    for _ in 0..6 {
        snap = match snap.status {
            Status::WaitingForOpponent => a.program_move(id).unwrap(),
            _ => {
                let l = &snap.observation.view.legal_choices;
                a.choose(id, l[human_pick(l.len(), &mut k)]).unwrap()
            }
        };
    }
    a.save_game(id).unwrap();
    assert_eq!(a.list_saves().unwrap().len(), 2);
    // A second copy of the same game cannot be opened while this one is live.
    assert!(a.load_game("save-2").unwrap_err().contains("already open"));
    // While the game is live the replay is refused.
    assert!(a.export_replay(id, None).is_err());
    a.concede(id).unwrap();
    assert!(a.list_saves().unwrap().is_empty(), "conceding deletes the game's saves");
    assert!(a.load_game("save-1").is_err() && a.load_game("save-2").is_err(), "nothing to resume");
    assert!(a.save_game(id).is_err());
    // Now the replay exists (the game is over), and showing both seats is fine.
    let path = a.export_replay(id, None).unwrap();
    let info = a.open_replay(&ReplaySource::Path { path }).unwrap();
    assert!(a.replay_frame(info.replay_id, 0, 1).is_ok());
}

#[test]
fn a_save_written_after_the_game_ended_by_another_route_is_still_refused_for_replays() {
    // Belt and braces: even if a stale save file of a finished game were left on disk (for example
    // a failed delete), its replay is refused until the save is gone.
    let mut a = app("stale-save");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    a.save_game(id).unwrap();
    let kept = std::fs::read_to_string(a.data_dir.join("saves/save-1.json")).unwrap();
    a.concede(id).unwrap();
    std::fs::write(a.data_dir.join("saves/save-1.json"), kept).unwrap();
    assert!(a.game_snapshot(id).unwrap().final_zones.is_none());
    assert!(a.export_replay(id, None).unwrap_err().contains("resumable save"));
    a.delete_save("save-1").unwrap();
    assert!(a.export_replay(id, None).is_ok());
}

#[test]
fn a_replay_of_a_seed_is_refused_while_a_game_with_that_seed_is_live() {
    let mut a = app("live-seed");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    a.concede(id).unwrap();
    let path = a.export_replay(id, None).unwrap();
    let info = a.open_replay(&ReplaySource::Path { path: path.clone() }).unwrap();
    // The player starts a new game with that very seed: the old replay must not show its hidden cards.
    let mut r = req(0);
    r.seed = Some(SEED.to_string());
    let live = a.start_game(&r).unwrap().game_id;
    assert!(a.game_snapshot(id).unwrap().final_zones.is_none());
    assert!(a.replay_frame(info.replay_id, 0, 1).unwrap_err().contains("being played"));
    assert!(a.open_replay(&ReplaySource::Path { path }).unwrap_err().contains("being played"));
    a.concede(live).unwrap();
    assert!(a.replay_frame(info.replay_id, 0, 1).is_ok());
}

#[test]
fn finishing_a_game_naturally_deletes_its_saves_too() {
    let mut a = app("natural-end");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    a.save_game(id).unwrap();
    play_out(&mut a, id, 21, |_, _| {});
    assert!(a.list_saves().unwrap().is_empty());
    assert!(a.export_replay(id, None).is_ok());
}

#[test]
fn a_tampered_save_is_refused() {
    let mut a = app("tamper");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let id = a.start_game(&req(0)).unwrap().game_id;
    a.save_game(id).unwrap();
    let p = a.data_dir.join("saves/save-1.json");
    let text = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, text.replace("\"turn\":1", "\"turn\":2")).unwrap();
    assert!(a.load_game("save-1").is_err());
    std::fs::write(&p, "{").unwrap();
    assert!(a.load_game("save-1").is_err());
    assert!(a.list_saves().unwrap().is_empty(), "unreadable saves are not listed");
}

#[test]
fn local_art_is_read_only_when_the_pack_asks_for_it_and_only_from_the_given_folder() {
    let mut a = app("art");
    a.load_pack_files(&example_files(), false).unwrap();
    let art = scratch("art-files");
    let png = [0x89u8, b'P', b'N', b'G', 1, 2, 3, 4];
    std::fs::write(art.join("PEB-001.png"), png).unwrap();
    // The example pack uses our own faces: no art is read even though a file exists.
    assert_eq!(a.card_art("pebble-pack", &art.display().to_string(), "PEB-001").unwrap(), None);
    // A pack that declares a local art folder.
    let pack = scratch("art-pack");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/pebble-duel");
    for (rel, text) in files::read_pack_files(&fixture).unwrap() {
        let to = pack.join(&rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, if rel == "manifest.json" { text.replace(r#""game":"#, r#""art": "local-folder", "game":"#) } else { text }).unwrap();
    }
    a.grant_pack_folder(&pack).unwrap();
    let p = a.load_pack(&PackSource::Folder { path: pack.display().to_string() }).unwrap();
    assert_eq!(p.art, "local-folder");
    let installed = a.data_dir.join("card-art/pebble-pack");
    assert_eq!(a.card_art("pebble-pack", "", "PEB-001").unwrap(), None);
    assert!(!installed.exists());
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::write(installed.join("PEB-002.png"), &png).unwrap();
    assert_eq!(a.art_status("pebble-pack", "").unwrap().present, 1);
    assert_eq!(a.card_art("pebble-pack", "", "PEB-002").unwrap().unwrap(), format!("data:image/png;base64,{}", b64::encode(&png)));
    assert_eq!(a.card_art("pebble-pack", "", "PEB-001").unwrap(), None);
    // An art folder the player has not chosen is refused, even if it holds a real picture.
    assert!(a.card_art("pebble-pack", &art.display().to_string(), "PEB-001").unwrap_err().contains("not chosen"));
    a.grant_art_folder(&art).unwrap();
    let url = a.card_art("pebble-pack", &art.display().to_string(), "PEB-001").unwrap().unwrap();
    assert_eq!(url, format!("data:image/png;base64,{}", b64::encode(&png)));
    assert_eq!(a.card_art("pebble-pack", &art.display().to_string(), "PEB-002").unwrap(), None);
    // Ids that try to leave the folder, or are not cards, find nothing.
    assert_eq!(a.card_art("pebble-pack", &art.display().to_string(), "../PEB-001").unwrap(), None);
    // A file that is not really a png is refused.
    std::fs::write(art.join("PEB-003.png"), b"hello").unwrap();
    assert!(a.card_art("pebble-pack", &art.display().to_string(), "PEB-003").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(art.join("PEB-001.png"), art.join("PEB-004.png")).unwrap();
        assert_eq!(a.card_art("pebble-pack", &art.display().to_string(), "PEB-004").unwrap(), None, "links are not followed");
    }
}

#[test]
fn a_game_cannot_start_with_wrong_decks_or_seats() {
    let mut a = app("start");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let mut r = req(0);
    r.decks = vec!["test-red".into()];
    assert!(a.start_game(&r).is_err());
    r.decks = vec!["test-red".into(), "nope".into()];
    assert!(a.start_game(&r).is_err());
    assert!(a.start_game(&req(2)).is_err());
    let mut r = req(0);
    r.pack_id = "other".into();
    assert!(a.start_game(&r).is_err());
}

#[test]
fn paths_the_player_did_not_choose_are_refused() {
    let mut a = app("paths");
    a.load_pack(&PackSource::Onepiece).unwrap();
    let outside = scratch("paths-outside");
    // Pack folder: not chosen, so refused (a real pack even); a path chosen for art is not a pack grant.
    let fixture = op_test_pack_dir();
    assert!(a.load_pack(&PackSource::Folder { path: fixture.display().to_string() }).unwrap_err().contains("not chosen"));
    a.grant_art_folder(&fixture).unwrap();
    assert!(a.load_pack(&PackSource::Folder { path: fixture.display().to_string() }).is_err(), "an art grant is not a pack grant");
    // Relative and dotted paths resolve to the real place before they are checked.
    let dotted = format!("{}/../{}", outside.display(), outside.file_name().unwrap().to_string_lossy());
    assert!(a.load_pack(&PackSource::Folder { path: dotted }).is_err());
    // Replay file: any file on disk is refused unless chosen, and its contents are not echoed.
    let secret = outside.join("secret.json");
    std::fs::write(&secret, "TOP-SECRET-CONTENT").unwrap();
    let e = a.open_replay(&ReplaySource::Path { path: secret.display().to_string() }).unwrap_err();
    assert!(e.contains("not chosen") && !e.contains("TOP-SECRET"), "{e}");
    // Even after being chosen, a file that is not a replay is refused without echoing its text.
    a.grant_replay_file(&secret).unwrap();
    let e = a.open_replay(&ReplaySource::Path { path: secret.display().to_string() }).unwrap_err();
    assert!(!e.contains("TOP-SECRET"), "{e}");
    // Export: a destination the player did not pick is refused, and nothing is written.
    let id = a.start_game(&req(0)).unwrap().game_id;
    a.concede(id).unwrap();
    let dest = outside.join("out.json");
    assert!(a.export_replay(id, Some(&dest.display().to_string())).unwrap_err().contains("not chosen"));
    assert!(!dest.exists());
    // A chosen new file works once; the grant is used up.
    a.grant_export_dest(&dest, false).unwrap();
    a.export_replay(id, Some(&dest.display().to_string())).unwrap();
    assert!(a.export_replay(id, Some(&dest.display().to_string())).is_err());
    // An existing file is never replaced unless the dialog confirmed replacing it.
    let existing = outside.join("keep.json");
    std::fs::write(&existing, "mine").unwrap();
    a.grant_export_dest(&existing, false).unwrap();
    assert!(a.export_replay(id, Some(&existing.display().to_string())).unwrap_err().contains("already exists"));
    assert_eq!(std::fs::read_to_string(&existing).unwrap(), "mine");
    a.grant_export_dest(&existing, true).unwrap();
    a.export_replay(id, Some(&existing.display().to_string())).unwrap();
    assert_ne!(std::fs::read_to_string(&existing).unwrap(), "mine");
    // The app's own folders need no grant.
    let own = a.export_replay(id, None).unwrap();
    assert!(a.open_replay(&ReplaySource::Path { path: own }).is_ok());
}

#[test]
fn granted_folders_are_remembered_across_runs_but_a_forged_grant_file_elsewhere_is_not() {
    let mut a = app("remember");
    let art = scratch("remember-art");
    a.grant_art_folder(&art).unwrap();
    let b = App::new(a.data_dir.clone());
    assert!(b.access.art_folder(&art.display().to_string()).is_ok());
    let c = App::new(scratch("remember-other"));
    assert!(c.access.art_folder(&art.display().to_string()).is_err());
}

#[test]
fn file_reading_is_capped_and_refuses_links_and_non_files() {
    let d = scratch("read-capped");
    std::fs::write(d.join("small.json"), "12345").unwrap();
    assert_eq!(files::read_capped(&d.join("small.json"), 10).unwrap(), b"12345");
    assert!(files::read_capped(&d.join("small.json"), 4).unwrap_err().contains("larger"));
    assert!(files::read_capped(&d, 10).unwrap_err().contains("not a regular file"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(d.join("small.json"), d.join("link.json")).unwrap();
        assert!(files::read_capped(&d.join("link.json"), 10).unwrap_err().contains("not a regular file"));
    }
    std::fs::write(d.join("bad.json"), [0xff, 0xfe]).unwrap();
    let e = files::read_capped_text(&d.join("bad.json"), 10).unwrap_err();
    assert!(e.contains("UTF-8"));
}

#[test]
fn a_pack_folder_with_too_many_or_too_large_files_is_refused() {
    let d = scratch("pack-caps");
    for i in 0..5 {
        std::fs::write(d.join(format!("f{i}.json")), "{\"a\":1}").unwrap();
    }
    assert_eq!(files::read_pack_files_limited(&d, 5, 1000).unwrap().len(), 5);
    assert!(files::read_pack_files_limited(&d, 4, 1000).unwrap_err().contains("more than 4 json files"));
    assert!(files::read_pack_files_limited(&d, 5, 20).unwrap_err().contains("MB"));
    assert!(files::MAX_PACK_FILES >= 5000, "a real card set must fit");
}

#[test]
fn errors_about_a_chosen_file_never_repeat_its_contents() {
    let mut a = app("no-echo");
    let d = scratch("no-echo-files");
    // Each of these would make a plain serde message quote the secret text.
    let bodies = [
        r#"{"format":"SECRET-ONE"}"#,
        r#"{"SECRET-TWO":1}"#,
        r#"SECRET-THREE"#,
        r#"{"format":2,"ruleset_id":"x","ruleset_version":"x","pack_id":"SECRET FOUR !!","pack_version":"x","pack_hash":"SECRET-FIVE ??","seed":1,"decks":[],"choices":[],"final_result":null,"final_turn":1,"final_hash":"x"}"#,
    ];
    for (i, body) in bodies.iter().enumerate() {
        let f = d.join(format!("r{i}.json"));
        std::fs::write(&f, body).unwrap();
        a.grant_replay_file(&f).unwrap();
        let e = a.open_replay(&ReplaySource::Path { path: f.display().to_string() }).unwrap_err();
        assert!(!e.contains("SECRET"), "{e}");
    }
    // The same for a damaged save.
    let saves = a.data_dir.join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("save-1.json"), r#"{"app_save_format":"SECRET-SAVE"}"#).unwrap();
    let e = a.load_game("save-1").unwrap_err();
    assert!(!e.contains("SECRET"), "{e}");
}
// ----- One Piece: the public test pack (original cards) and private pack discovery -----

/// The One Piece ruleset with the original test cards, written once as a pack folder in the scratch area.
fn op_test_pack_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/onepiece");
        let dir = scratch("op-test-pack");
        for (src, dst) in [("manifest.json", "manifest.json"), ("ruleset/ruleset.json", "ruleset/ruleset.json"), ("formats/cr-1.2.1.json", "formats/cr-1.2.1.json"), ("ruleset/layout.json", "ruleset/layout.json"), ("ruleset/card_face.json", "ruleset/card_face.json")] {
            let to = dir.join(dst);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(root.join(src), to).unwrap();
        }
        for (sub, to) in [("test-cards/cards/test", "cards/test"), ("test-cards/decks", "decks")] {
            std::fs::create_dir_all(dir.join(to)).unwrap();
            for e in std::fs::read_dir(root.join(sub)).unwrap() {
                let e = e.unwrap();
                std::fs::copy(e.path(), dir.join(to).join(e.file_name())).unwrap();
            }
        }
        dir
    })
    .clone()
}

fn op_source() -> PackSource {
    PackSource::Folder { path: op_test_pack_dir().display().to_string() }
}

fn op_req(human_seat: usize) -> StartRequest {
    StartRequest { pack_id: "onepiece-ruleset".into(), decks: vec!["test-red".into(), "test-green".into()], human_seat, seed: None }
}

#[test]
fn private_packs_are_listed_only_when_their_folder_exists_and_are_loaded_by_name() {
    let dir = scratch("private-root");
    let a = App::new(scratch("private-app")).with_private_root(dir.join("nothing-here"));
    assert!(a.list_private_packs().is_empty(), "no folder, no entry");
    // a pack folder inside the private root is found, by name
    let root = dir.join("packs");
    std::fs::create_dir_all(&root).unwrap();
    let target = root.join("op-test");
    std::fs::create_dir_all(&target).unwrap();
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            if e.path().is_dir() {
                copy(&e.path(), &to.join(e.file_name()));
            } else {
                std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
            }
        }
    }
    copy(&op_test_pack_dir(), &target);
    std::fs::create_dir_all(root.join("not-a-pack")).unwrap();
    let mut a = App::new(scratch("private-app2")).with_private_root(&root);
    let listed = a.list_private_packs();
    assert_eq!(listed, vec![PrivatePackListing { name: "op-test".into(), pack_id: Some("onepiece-ruleset".into()), game: "onepiece".into(), title: Some("One Piece".into()) }]);
    let info = a.load_pack(&PackSource::Private { name: "op-test".into() }).unwrap();
    assert_eq!(info.pack_id, "onepiece-ruleset");
    assert!(!info.bundled);
    // the interface can only name a folder, never a path
    assert!(a.load_pack(&PackSource::Private { name: "../packs/op-test".into() }).unwrap_err().contains("not a private pack name"));
    assert!(a.load_pack(&PackSource::Private { name: "missing".into() }).unwrap_err().contains("no private pack"));
}

#[cfg(unix)]
#[test]
fn private_pack_errors_never_show_a_path_and_a_linked_pack_folder_is_refused() {
    let base = scratch("private-errors");
    let root = base.join("packs-folder-with-a-long-distinct-name");
    let bad = root.join("op-bad");
    std::fs::create_dir_all(bad.join("ruleset")).unwrap();
    std::fs::write(bad.join("ruleset").join("ruleset.json"), "{}").unwrap();
    std::fs::write(bad.join("manifest.json"), "{\"game\":\"x\"}").unwrap();
    // a link inside the pack makes the pack reader refuse it with a message that names the file's full path
    std::os::unix::fs::symlink(base.join("elsewhere"), bad.join("sneaky.json")).unwrap();
    let mut a = App::new(scratch("private-errors-app")).with_private_root(&root);
    let err = a.load_pack(&PackSource::Private { name: "op-bad".into() }).unwrap_err();
    assert!(err.contains("op-bad"), "{err}");
    assert!(!err.contains("packs-folder-with-a-long-distinct-name") && !err.contains(&base.display().to_string()) && !err.contains("/Users") && !err.contains("target/app-test-scratch"), "no path in: {err}");
    // a broken pack (bad data) also carries no path
    std::fs::remove_file(bad.join("sneaky.json")).unwrap();
    let err = a.load_pack(&PackSource::Private { name: "op-bad".into() }).unwrap_err();
    assert!(!err.contains("packs-folder-with-a-long-distinct-name") && !err.contains(&base.display().to_string()), "no path in: {err}");
    // a pack folder that is itself a link is neither listed nor loaded
    let real = base.join("real-pack");
    std::fs::create_dir_all(real.join("ruleset")).unwrap();
    std::fs::write(real.join("ruleset").join("ruleset.json"), "{}").unwrap();
    std::fs::write(real.join("manifest.json"), "{\"game\":\"x\"}").unwrap();
    std::os::unix::fs::symlink(&real, root.join("op-link")).unwrap();
    let names: Vec<String> = a.list_private_packs().into_iter().map(|p| p.name).collect();
    assert_eq!(names, vec!["op-bad".to_string()], "the linked folder is not listed");
    let err = a.load_pack(&PackSource::Private { name: "op-link".into() }).unwrap_err();
    assert!(err.contains("link") && err.contains("op-link") && !err.contains(&base.display().to_string()), "{err}");
}

#[test]
fn the_one_piece_ruleset_loads_in_the_app_and_describes_its_stage_resources_and_windows() {
    let mut a = app("op-pack");
    a.grant_pack_folder(&op_test_pack_dir()).unwrap();
    let p = a.load_pack(&op_source()).unwrap();
    assert_eq!(p.game, "onepiece");
    assert_eq!(p.roles.support_zone.as_deref(), Some("stage"));
    assert_eq!(p.roles.primary_unit.as_deref(), Some("leader"));
    assert_eq!(p.roles.resource_deck.as_deref(), Some("don-deck"));
    assert_eq!(p.attach.as_ref().map(|x| x.pool.as_str()), Some("cost-area"));
    assert!(p.windows.iter().any(|w| w.name == "block" && w.redirect.is_some()));
    assert!(p.windows.iter().any(|w| w.name == "counter"));
    assert!(p.flags.iter().any(|f| f.meaning == "cannot-be-destroyed-by-effects"));
    assert!(p.secret_decks);
    let triggers: BTreeSet<&str> = p.cards.iter().flat_map(|c| c.effects.iter().map(|e| e.trigger.as_str())).collect();
    for t in ["on-battle-end", "on-opponent-attack", "start-of-turn", "end-of-turn", "on-taken", "on-response", "activate"] {
        assert!(triggers.contains(t), "{t} in {triggers:?}");
    }
}

#[test]
fn no_hidden_card_reaches_the_interface_in_one_piece_either() {
    let (examined, compared_frames) = leak_run(op_source(), op_req, 3, "op-leak");
    assert!(examined > 1000, "the check really ran ({examined})");
    assert!(compared_frames > 100);
}

#[test]
fn a_one_piece_game_plays_out_in_the_app_with_both_seats() {
    let mut a = app("op-play");
    a.grant_pack_folder(&op_test_pack_dir()).unwrap();
    a.load_pack(&op_source()).unwrap();
    let mut purposes: BTreeSet<String> = BTreeSet::new();
    for seat in 0..2 {
        for k in 0..4u64 {
            let id = a.start_game(&op_req(seat)).unwrap().game_id;
            let end = play_out(&mut a, id, 5 + k + seat as u64, |_, s| {
                if let Some(p) = &s.observation.view.prompt {
                    purposes.insert(p.purpose.clone());
                }
            });
            assert!(end.outcome.is_some());
        }
    }
    assert!(purposes.contains("respond"), "block and counter steps were asked: {purposes:?}");
}

#[test]
fn both_players_see_the_real_mulligan_answer_before_the_next_choice() {
    let mut app = app("public-mulligan");
    app.grant_pack_folder(&op_test_pack_dir()).unwrap();
    app.load_pack(&op_source()).unwrap();
    for viewer in 0..2 {
        for first in 0..2 {
            for redraw in [false, true] {
                let id = app.start_game(&op_req(viewer)).unwrap().game_id;
                app.apply_and_log(id, Choice::Seat { seat: first }).unwrap();
                for actor in [first, 1 - first] {
                    let before = app.game_snapshot(id).unwrap().observation;
                    assert_eq!(before.view.decision_maker, Some(actor));
                    assert_eq!(before.view.prompt.is_some(), actor == viewer);
                    let (log, moves) = app.apply_and_log(id, Choice::Answer { yes: redraw }).unwrap();
                    assert_eq!(log.len(), 1);
                    let expected = match (actor == viewer, redraw) {
                        (true, true) => "You shuffle your hand back and draw a new one.",
                        (true, false) => "You keep your hand.",
                        (false, true) => "Opponent takes a mulligan.",
                        (false, false) => "Opponent keeps their opening hand.",
                    };
                    assert_eq!(log[0].text, expected);
                    if actor != viewer {
                        assert!(moves.iter().all(|m| m.from.seat != actor || m.handle.is_none() || m.face_from || m.face_to));
                        assert_eq!(moves.iter().any(|m| m.from.seat == actor && m.from.zone == "hand"), redraw);
                    }
                }
                app.close_game(id);
            }
        }
    }
}

#[test]
fn setup_log_lines_use_the_right_verb_and_mulligan_reads_naturally() {
    let mut a = app("op-setup-log");
    a.grant_pack_folder(&op_test_pack_dir()).unwrap();
    a.load_pack(&op_source()).unwrap();
    let mut lines: Vec<String> = Vec::new();
    for seat in 0..2 {
        for k in 0..6u64 {
            let s = a.start_game(&op_req(seat)).unwrap();
            lines.extend(s.log.iter().map(|l| l.text.clone()));
            let id = s.game_id;
            play_out(&mut a, id, 11 + k, |_, s| lines.extend(s.log.iter().map(|l| l.text.clone())));
        }
    }
    assert!(!lines.iter().any(|l| l.contains("you moves")), "{lines:?}");
    let first = |l: &String| l.contains("go first") || l.contains("goes first");
    assert!(lines.iter().any(first), "{lines:?}");
    for l in lines.iter().filter(|l| first(l)) {
        assert!(
            ["You decide to go first.", "You decide that the opponent goes first.", "Opponent decides to go first.", "Opponent decides that you go first."].contains(&l.as_str()),
            "{l}"
        );
    }
    assert!(lines.iter().any(|l| l == "You keep your hand." || l == "You shuffle your hand back and draw a new one."), "{lines:?}");
    assert!(lines.iter().any(|l| l == "Opponent keeps their opening hand." || l == "Opponent takes a mulligan."), "{lines:?}");
}

// ----- board layout (ruleset/layout.json) -----

fn example_files() -> Vec<(String, String)> {
    files::read_pack_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/pebble-duel")).unwrap()
}

fn example_with_layout(text: Option<&str>) -> Result<Game, String> {
    let mut files = example_files();
    if let Some(t) = text {
        files.push(("ruleset/layout.json".to_string(), t.to_string()));
    }
    Game::load(&files).map(|g| g).map_err(|e| e.to_string())
}

const EXAMPLE_LAYOUT: &str = r#"{"layout_version":1,"columns":[1,1,1,1],"rows":[1,1],
  "zones":[{"zone":"field","col":0,"row":0,"col_span":4,"draw":"row","slots":4},
           {"zone":"hand","col":0,"row":1,"col_span":3,"draw":"fan"},
           {"zone":"discard","col":3,"row":1,"draw":"pile"}]}"#;

#[test]
fn a_pack_without_layout_json_has_no_layout_and_a_valid_one_reaches_the_interface_without_changing_the_pack_hash() {
    let plain = example_with_layout(None).unwrap();
    assert!(plain.layout.is_none());
    let with = example_with_layout(Some(EXAMPLE_LAYOUT)).unwrap();
    assert_eq!(with.pack_hash, plain.pack_hash, "layout is display data: saves must not depend on it");
    let l = with.layout.as_ref().unwrap();
    assert_eq!((l.columns.len(), l.rows.len(), l.zones.len()), (4, 2, 3));
    let info = pack_info(&with, true);
    let json = serde_json::to_value(&info).unwrap();
    assert_eq!(json["layout"]["zones"][0]["draw"], "row");
    assert_eq!(json["layout"]["zones"][2]["draw"], "pile");
    assert!(serde_json::to_value(pack_info(&plain, true)).unwrap().get("layout").is_none());
}

#[test]
fn bad_layouts_are_rejected_with_the_field_named() {
    let bad = |t: &str, needle: &str| {
        let e = example_with_layout(Some(t)).expect_err(t);
        assert!(e.contains("layout.json") && e.contains(needle), "{e} should mention {needle}");
    };
    let z = r#""zones":[{"zone":"field","col":0,"row":0,"draw":"row"},{"zone":"hand","col":0,"row":1,"draw":"fan"}]"#;
    // unknown field, at the top and in a placement
    bad(&format!(r#"{{"layout_version":1,"columns":[1],"rows":[1,1],"css":"x",{z}}}"#), "css");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1,1],"zones":[{"zone":"field","col":0,"row":0,"draw":"row","url":"x"},{"zone":"hand","col":0,"row":1,"draw":"fan"}]}"#, "url");
    // duplicate key
    bad(&format!(r#"{{"layout_version":1,"columns":[1],"columns":[2],"rows":[1,1],{z}}}"#), "duplicate key");
    // wrong version, unknown zone, zone twice, outside the grid, overlap, bad numbers, missing hand/board, slots on a non-row
    bad(&format!(r#"{{"layout_version":2,"columns":[1],"rows":[1,1],{z}}}"#), "layout_version");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1,1],"zones":[{"zone":"nope","col":0,"row":0,"draw":"row"}]}"#, "unknown zone");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1,1],"zones":[{"zone":"field","col":0,"row":0,"draw":"row"},{"zone":"field","col":0,"row":1,"draw":"row"}]}"#, "placed twice");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1,1],"zones":[{"zone":"field","col":1,"row":0,"draw":"row"},{"zone":"hand","col":0,"row":1,"draw":"fan"}]}"#, "outside the grid");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1,1],"zones":[{"zone":"field","col":0,"row":0,"draw":"row"},{"zone":"hand","col":0,"row":0,"draw":"fan"}]}"#, "overlaps");
    bad(&format!(r#"{{"layout_version":1,"columns":[0],"rows":[1,1],{z}}}"#), "columns[0]");
    bad(&format!(r#"{{"layout_version":1,"columns":[1],"rows":[1,1e9],{z}}}"#), "rows[1]");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1,1],"zones":[{"zone":"field","col":0,"row":0,"draw":"row","card_size":9},{"zone":"hand","col":0,"row":1,"draw":"fan"}]}"#, "card_size");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1],"zones":[{"zone":"field","col":0,"row":0,"draw":"row"}]}"#, "hand");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1,1],"zones":[{"zone":"field","col":0,"row":0,"draw":"fan","slots":3},{"zone":"hand","col":0,"row":1,"draw":"fan"}]}"#, "slots");
    bad(r#"{"layout_version":1,"columns":[1],"rows":[1,1],"zones":[{"zone":"field","col":0,"row":0,"draw":"sparkle"}]}"#, "draw");
    // size cap
    let big = format!(r#"{{"layout_version":1,"columns":[1],"rows":[1,1],{z},"pad":"{}"}}"#, "x".repeat(20_000));
    bad(&big, "larger than");
    // too many columns
    bad(&format!(r#"{{"layout_version":1,"columns":[{}],"rows":[1,1],{z}}}"#, ["1"; 13].join(",")), "columns");
}

const SIDEBAR_Z: &str = r#""zones":[{"zone":"field","col":0,"row":0,"draw":"row","slots":3}]"#;

#[test]
fn the_page_structure_and_new_placement_fields_are_accepted_and_checked() {
    let ok = |t: &str| example_with_layout(Some(t)).unwrap_or_else(|e| panic!("{e}\n{t}"));
    let g = ok(&format!(
        r#"{{"layout_version":1,"columns":[1,1],"rows":[1],
        "sidebars":{{"left":["opponent_hand","log","hand"],"right":["session","preview","prompt","controls"]}},
        "zones":[{{"zone":"field","col":0,"row":0,"draw":"row","slots":3,"overlap":0.5,"attached":"under","orientation":"upright"}},
                 {{"zone":"discard","col":1,"row":0,"draw":"stack","orientation":"sideways","card_size":0.8,"overlap":0.8}}]}}"#
    ));
    let l = g.layout.unwrap();
    assert_eq!(l.sidebars.as_ref().unwrap().left.len(), 3);
    assert_eq!(l.zones[0].overlap, Some(0.5));
    let json = serde_json::to_value(&l).unwrap();
    assert_eq!(json["sidebars"]["right"][3], "controls");
    assert_eq!(json["zones"][0]["attached"], "under");
    assert_eq!(json["zones"][1]["orientation"], "sideways");
    // an old layout (hand on the board, no sidebars) still loads, and its JSON has none of the new keys
    let old = serde_json::to_value(example_with_layout(Some(EXAMPLE_LAYOUT)).unwrap().layout.unwrap()).unwrap();
    assert!(old.get("sidebars").is_none() && old["zones"][0].get("overlap").is_none() && old["zones"][0].get("orientation").is_none());

    let bad = |t: &str, needle: &str| {
        let e = example_with_layout(Some(t)).expect_err(t);
        assert!(e.contains("layout.json") && e.contains(needle), "{e} should mention {needle}");
    };
    let bars = |b: &str| format!(r#"{{"layout_version":1,"columns":[1],"rows":[1],"sidebars":{b},{SIDEBAR_Z}}}"#);
    // unknown section, duplicate section, missing prompt / controls, unknown field in sidebars
    bad(&bars(r#"{"left":["hand","sparkle"],"right":["prompt","controls"]}"#), "sparkle");
    bad(&bars(r#"{"left":["hand","log","log"],"right":["prompt","controls"]}"#), "only once");
    bad(&bars(r#"{"left":["hand"],"right":["log","controls"]}"#), "prompt");
    bad(&bars(r#"{"left":["hand"],"right":["log","prompt"]}"#), "controls");
    bad(&bars(r#"{"left":["hand"],"right":["prompt","controls"],"top":[]}"#), "top");
    // the hand zone may not be on the board and in a sidebar; without a hand section it must still be placed
    bad(&format!(r#"{{"layout_version":1,"columns":[1,1],"rows":[1],"sidebars":{{"left":["hand"],"right":["prompt","controls"]}},"zones":[{{"zone":"field","col":0,"row":0,"draw":"row"}},{{"zone":"hand","col":1,"row":0,"draw":"fan"}}]}}"#), "too");
    bad(&bars(r#"{"left":["log"],"right":["prompt","controls"]}"#), "hand");
    // bad overlap, orientation, attached; duplicate keys inside sidebars
    let z = |extra: &str| format!(r#"{{"layout_version":1,"columns":[1,1],"rows":[1],"sidebars":{{"left":["hand"],"right":["prompt","controls"]}},"zones":[{{"zone":"field","col":0,"row":0,"draw":"row",{extra}}}]}}"#);
    bad(&z(r#""overlap":0.95"#), "overlap");
    bad(&z(r#""overlap":-0.1"#), "overlap");
    bad(&z(r#""orientation":"diagonal""#), "orientation");
    bad(&z(r#""attached":"over""#), "attached");
    bad(&bars(r#"{"left":["hand"],"left":["log"],"right":["prompt","controls"]}"#), "duplicate key");
}

#[test]
fn the_play_screen_layout_fields_are_accepted_and_checked() {
    let base = |zone_extra: &str, top: &str| format!(
        r#"{{"layout_version":1,{top}"columns":[1,1,1],"rows":[1,1],"sidebars":{{"left":["opponent_hand","log","hand"],"right":["session","preview","prompt","controls"]}},
        "zones":[{{"zone":"field","col":1,"row":0,"draw":"row","slots":3,"attached":"behind"}},
                 {{"zone":"discard","col":0,"row":0,"row_span":2,"draw":"stack"{zone_extra}}}]}}"#
    );
    // good: natural fit, row hand, overhang on an edge column, attached behind
    let g = example_with_layout(Some(&base(r#","overhang":0.25"#, r#""fit":"natural","hand_style":"row","#))).unwrap_or_else(|e| panic!("{e}"));
    let l = g.layout.unwrap();
    assert_eq!(l.zones[1].overhang, Some(0.25));
    let json = serde_json::to_value(&l).unwrap();
    assert_eq!(json["fit"], "natural");
    assert_eq!(json["hand_style"], "row");
    assert_eq!(json["zones"][0]["attached"], "behind");
    // old layouts carry none of the new keys
    let old = serde_json::to_value(example_with_layout(Some(EXAMPLE_LAYOUT)).unwrap().layout.unwrap()).unwrap();
    assert!(old.get("fit").is_none() && old.get("hand_style").is_none() && old["zones"][0].get("overhang").is_none());
    let bad = |t: String, needle: &str| {
        let e = example_with_layout(Some(&t)).expect_err(&t);
        assert!(e.contains("layout.json") && e.contains(needle), "{e} should mention {needle}");
    };
    bad(base(r#","overhang":0.9"#, ""), "overhang");
    bad(base(r#","overhang":-0.1"#, ""), "overhang");
    // the middle column cannot hang outside the board
    bad(base("", "").replace(r#""zone":"field","col":1"#, r#""zone":"field","overhang":0.2,"col":1"#), "first or the last column");
    // overhang has an effect only on a stack
    bad(base(r#","overhang":0.2"#, "").replace(r#""draw":"stack""#, r#""draw":"pile""#), "stack");
    // a stack in the last column may hang out of the right edge
    example_with_layout(Some(&base("", "").replace(r#""zone":"discard","col":0,"row":0,"row_span":2,"draw":"stack""#, r#""zone":"discard","col":2,"row":0,"row_span":2,"draw":"stack","overhang":0.25"#).replace(r#""draw":"row","slots":3,"attached":"behind""#, r#""draw":"row","slots":2,"attached":"behind""#))).unwrap_or_else(|e| panic!("{e}"));
    bad(base("", r#""fit":"huge","#), "fit");
    bad(base("", r#""hand_style":"carousel","#), "hand_style");
    // `row` hands need a hand section
    bad(
        r#"{"layout_version":1,"hand_style":"row","columns":[1],"rows":[1,1],"zones":[{"zone":"field","col":0,"row":0,"draw":"row"},{"zone":"hand","col":0,"row":1,"draw":"fan"}]}"#.to_string(),
        "hand_style",
    );
}

#[test]
fn unofficial_is_optional_display_metadata_for_any_game() {
    for mut files in [example_files(), bundled_files(GIN_RUMMY_FILES), bundled_files(ONEPIECE_FILES)] {
        let original = Game::load(&files).unwrap();
        let at = files.iter().position(|(p, _)| p == "manifest.json").unwrap();
        let mut manifest: serde_json::Value = serde_json::from_str(&files[at].1).unwrap();
        if manifest.get("unofficial").is_none() {
            assert!(!pack_info(&original, true).unofficial);
        }
        for value in [true, false] {
            manifest["unofficial"] = value.into();
            files[at].1 = manifest.to_string();
            let game = Game::load(&files).unwrap();
            assert_eq!(game.pack_hash, original.pack_hash);
            assert_eq!(game.supports_online_rooms(), original.supports_online_rooms());
            assert_eq!(game.manifest.title, original.manifest.title);
            let info = serde_json::to_value(pack_info(&game, false)).unwrap();
            assert_eq!(info.get("unofficial").and_then(|v| v.as_bool()), value.then_some(true));
        }
        for invalid in [serde_json::json!("true"), serde_json::json!(1), serde_json::Value::Null] {
            manifest["unofficial"] = invalid;
            files[at].1 = manifest.to_string();
            assert!(Game::load(&files).is_err());
        }
    }
}

#[test]
fn a_manifest_title_reaches_the_interface_and_never_changes_the_pack_hash() {
    let plain = example_with_layout(None).unwrap();
    let t = plain.manifest.title.clone().expect("the example manifest has a title");
    assert_eq!(pack_info(&plain, true).title.as_deref(), Some(t.as_str()));
    // the same pack under another title has the same hash (saves must not depend on a display name)
    let mut files = example_files();
    let at = files.iter().position(|(p, _)| p == "manifest.json").unwrap();
    files[at].1 = files[at].1.replace(&t, "Another name");
    let other = Game::load(&files).unwrap();
    assert_eq!(other.manifest.title.as_deref(), Some("Another name"));
    assert_eq!(other.pack_hash, plain.pack_hash);
    // a bad title is refused
    files[at].1 = files[at].1.replace("Another name", "");
    assert!(Game::load(&files).unwrap_err().to_string().contains("title"));
}

#[test]
fn the_one_piece_layout_is_valid_and_places_the_playmat_zones() {
    let g = Game::load(&files::read_pack_files(&op_test_pack_dir()).unwrap()).unwrap();
    let l = g.layout.as_ref().expect("the One Piece pack ships a layout");
    assert!(l.sidebars.as_ref().is_some_and(|s| s.left.contains(&tcggym_engine::layout::Section::Hand)));
    let damage = g.ruleset.damage_zone.and_then(|zone| g.ruleset.zones[zone].damage).unwrap();
    let resolving = damage.reveal_to.filter(|_| damage.finish_to.is_some());
    for (_, z) in g.ruleset.zones.iter().enumerate().filter(|(index, zone)| zone.name != "hand" && Some(*index) != resolving && Some(*index) != damage.check_in) {
        assert!(l.zones.iter().any(|p| p.zone == z.name), "zone {} is not placed", z.name);
    }
    assert!(damage.check_in.is_some_and(|zone| g.ruleset.zones[zone].visibility == tcggym_engine::catalog::Visibility::Owner));
    assert_eq!(l.zones.iter().find(|p| p.zone == "character").unwrap().slots, Some(5));
    // The play screen keeps Life within the mat and draws one attached card behind its unit.
    assert_eq!(l.fit, tcggym_engine::layout::Fit::Natural);
    assert_eq!(l.hand_style, tcggym_engine::layout::HandStyle::Row);
    assert_eq!(l.zones.iter().find(|p| p.zone == "life").unwrap().overhang, None);
    assert_eq!(l.zones.iter().find(|p| p.zone == "leader").unwrap().attached, Some(tcggym_engine::layout::Attached::Behind));
}

// ----- card face hints (ruleset/card_face.json) -----

fn example_with_card_face(text: Option<&str>) -> Result<Game, String> {
    let mut files = example_files();
    if let Some(t) = text {
        files.push(("ruleset/card_face.json".to_string(), t.to_string()));
    }
    Game::load(&files).map_err(|e| e.to_string())
}

#[test]
fn a_valid_card_face_file_reaches_the_interface_without_changing_the_pack_hash_and_a_pack_without_one_has_none() {
    let plain = example_with_card_face(None).unwrap();
    assert!(plain.card_face.is_none());
    let with = example_with_card_face(Some(r##"{"card_face_version":1,"stats":{"cost":"cost","power":"power"},"colors":{"red":"#c0392b"},"resource_kinds":["pebble"]}"##)).unwrap();
    assert_eq!(with.pack_hash, plain.pack_hash, "card face is display data: saves must not depend on it");
    let face = with.card_face.as_ref().unwrap();
    assert_eq!(face.stats.cost.as_deref(), Some("cost"));
    assert_eq!(face.colors["red"], "#c0392b");
    let json = serde_json::to_value(face).unwrap();
    assert_eq!(json["stats"]["power"], "power");
    assert!(json["stats"].get("counter").is_none());
}

#[test]
fn card_face_terms_reach_the_interface_and_do_not_change_the_pack_hash() {
    let plain = example_with_card_face(Some(r#"{"card_face_version":1}"#)).unwrap();
    let with = example_with_card_face(Some(r#"{"card_face_version":1,"terms":{"trigger":"Spark","trigger_none":"no Spark"}}"#)).unwrap();
    assert_eq!(with.pack_hash, plain.pack_hash);
    let json = serde_json::to_value(with.card_face.as_ref().unwrap()).unwrap();
    assert_eq!(json["terms"]["trigger"], "Spark");
    assert_eq!(json["terms"]["trigger_none"], "no Spark");
    assert!(serde_json::to_value(plain.card_face.as_ref().unwrap()).unwrap().get("terms").is_none());
}

#[test]
fn card_face_art_covers_reaches_the_interface_and_defaults_to_nothing() {
    let plain = example_with_card_face(Some(r#"{"card_face_version":1}"#)).unwrap();
    let whole = example_with_card_face(Some(r#"{"card_face_version":1,"art_covers":"whole-card"}"#)).unwrap();
    let window = example_with_card_face(Some(r#"{"card_face_version":1,"art_covers":"art-window"}"#)).unwrap();
    assert_eq!(whole.pack_hash, plain.pack_hash);
    assert!(serde_json::to_value(plain.card_face.as_ref().unwrap()).unwrap().get("art_covers").is_none());
    assert_eq!(serde_json::to_value(whole.card_face.as_ref().unwrap()).unwrap()["art_covers"], "whole-card");
    assert_eq!(serde_json::to_value(window.card_face.as_ref().unwrap()).unwrap()["art_covers"], "art-window");
    assert!(example_with_card_face(Some(r#"{"card_face_version":1,"art_covers":"poster"}"#)).is_err());
}

#[test]
fn bad_card_face_files_are_rejected_with_the_field_named() {
    let bad = |t: &str, needle: &str| {
        let e = example_with_card_face(Some(t)).expect_err(t);
        assert!(e.contains("card_face.json") && e.contains(needle), "{e} should mention {needle}");
    };
    bad(r#"{"card_face_version":2}"#, "card_face_version");
    bad(r#"{"card_face_version":1,"css":"x"}"#, "css");
    bad(r#"{"card_face_version":1,"stats":{"cost":"mana"}}"#, "stats.cost");
    bad(r#"{"card_face_version":1,"stats":{"url":"x"}}"#, "url");
    bad(r##"{"card_face_version":1,"colors":{"red":"red"}}"##, "colors.red");
    bad(r##"{"card_face_version":1,"colors":{"red":"#c0392"}}"##, "colors.red");
    bad(r##"{"card_face_version":1,"colors":{"red":"#c0392b","red":"#c0392c"}}"##, "duplicate key");
    bad(r#"{"card_face_version":1,"resource_kinds":["nope"]}"#, "resource_kinds[0]");
    bad(r#"{"card_face_version":1,"terms":{"trigger":""}}"#, "terms.trigger");
    bad(r#"{"card_face_version":1,"terms":{"trigger_none":" padded "}}"#, "terms.trigger_none");
    bad(&format!(r#"{{"card_face_version":1,"terms":{{"trigger":"{}"}}}}"#, "x".repeat(25)), "terms.trigger");
    bad(r#"{"card_face_version":1,"terms":{"mystery":"x"}}"#, "mystery");
    bad(r#"{"card_face_version":1,"terms":{"trigger":1}}"#, "terms");
    let many: String = (0..17).map(|i| format!(r##""c{i}":"#000000""##)).collect::<Vec<_>>().join(",");
    bad(&format!(r#"{{"card_face_version":1,"colors":{{{many}}}}}"#), "colors");
    bad(&format!(r#"{{"card_face_version":1,"pad":"{}"}}"#, "x".repeat(5000)), "KB");
}

#[test]
fn the_one_piece_pack_ships_card_face_hints_for_every_colour_word_of_its_cards() {
    let g = Game::load(&files::read_pack_files(&op_test_pack_dir()).unwrap()).unwrap();
    let face = g.card_face.as_ref().expect("the One Piece pack ships card face hints");
    assert_eq!(face.resource_kinds, vec!["don".to_string()]);
    for c in g.cards.iter() {
        for w in &c.colors {
            assert!(face.colors.contains_key(w), "no frame colour for `{w}`");
        }
    }
}

// ----- card moves for the interface's animations -----

/// Handles the snapshot's own view shows (every card of every visible zone, face-up cards and attached cards).
fn shown_handles(s: &GameSnapshot) -> BTreeSet<u32> {
    fn add(c: &tcggym_engine::view::CardView, out: &mut BTreeSet<u32>) {
        out.insert(c.handle.0);
        for a in &c.attached {
            add(a, out);
        }
    }
    let mut out = BTreeSet::new();
    for p in &s.observation.view.players {
        for z in &p.zones {
            z.cards.iter().flatten().for_each(|c| add(c, &mut out));
            z.face_up.iter().for_each(|f| add(&f.card, &mut out));
        }
    }
    out
}

#[test]
fn moves_name_a_card_only_when_the_viewer_may_see_it_and_match_the_public_counts() {
    let mut a = app("op-moves");
    a.grant_pack_folder(&op_test_pack_dir()).unwrap();
    a.load_pack(&op_source()).unwrap();
    let (mut total, mut hidden_moves, mut attached_moves, mut flips) = (0, 0, 0, 0);
    for seat in 0..2 {
        for k in 0..4u64 {
            let id = a.start_game(&op_req(seat)).unwrap().game_id;
            let mut prev = a.game_snapshot(id).unwrap();
            assert!(prev.moves.is_empty(), "a new game has no moves");
            let mut guard = 0;
            while prev.status != Status::Over && guard < 100_000 {
                guard += 1;
                let next = match prev.status {
                    Status::WaitingForOpponent => a.program_move(id).unwrap(),
                    _ => {
                        let legal = &prev.observation.view.legal_choices;
                        let mut kk = 7 + k + guard;
                        a.choose(id, legal[human_pick(legal.len(), &mut kk)]).unwrap()
                    }
                };
                let (shown_before, shown_after) = (shown_handles(&prev), shown_handles(&next));
                for m in &next.moves {
                    total += 1;
                    assert!((m.from.seat, &m.from.zone, m.from.host) != (m.to.seat, &m.to.zone, m.to.host));
                    match m.handle {
                        Some(h) => {
                            // a handle is only ever given for a card the viewer sees before or after
                            assert!(m.face_from || m.face_to);
                            assert_eq!(m.face_from, shown_before.contains(&h.0), "face_from must say whether the viewer saw the card before");
                            assert_eq!(m.face_to, shown_after.contains(&h.0), "face_to must say whether the viewer sees the card after");
                            if m.face_to && !m.face_from {
                                flips += 1;
                            }
                        }
                        None => {
                            assert!(!m.face_from && !m.face_to);
                            hidden_moves += 1;
                        }
                    }
                    if m.to.host.is_some() {
                        attached_moves += 1;
                    }
                }
                // The serialised step never contains a handle the viewer is not shown.
                let json = serde_json::to_value(&next).unwrap();
                for m in json["moves"].as_array().into_iter().flatten() {
                    if let Some(h) = m.get("handle").and_then(|h| h.as_u64()) {
                        assert!(shown_before.contains(&(h as u32)) || shown_after.contains(&(h as u32)));
                    }
                    if let Some(h) = m["to"].get("host").and_then(|h| h.as_u64()) {
                        assert!(shown_after.contains(&(h as u32)), "a host is named only when visible");
                    }
                }
                // Net hidden-zone counts agree with the moves: what a hidden zone gained or lost is exactly the moves into and out of it.
                for p in &next.observation.view.players {
                    for z in p.zones.iter().filter(|z| z.cards.is_none()) {
                        let before = prev.observation.view.players[p.seat].zones.iter().find(|x| x.name == z.name).unwrap().count as i64;
                        let out = next.moves.iter().filter(|m| m.from.seat == p.seat && m.from.zone == z.name).count() as i64;
                        let inn = next.moves.iter().filter(|m| m.to.seat == p.seat && m.to.zone == z.name).count() as i64;
                        assert_eq!(z.count as i64 - before, inn - out, "zone {} of seat {}: {:?}", z.name, p.seat, next.moves);
                    }
                }
                prev = next;
            }
        }
    }
    assert!(total > 500, "the check really ran ({total})");
    assert!(hidden_moves > 50, "hidden-to-hidden moves exist and carry no handle ({hidden_moves})");
    assert!(attached_moves > 20, "giving a resource is a move onto a unit ({attached_moves})");
    assert!(flips > 20, "cards that become visible are reported ({flips})");
}


// ----- art source (ruleset/art_source.json) and the download plan -----

const EXAMPLE_ART: &str = r#"{"art_source_version":1,"title":"Example images","url_template":"https://img.example.invalid/c/{id}.png","extension":"png","notice":"Images belong to their owners."}"#;

/// The example pack with its manifest saying `player-source` (a pack with an art source cannot draw only its own faces).
fn example_player_source() -> Vec<(String, String)> {
    let mut files = example_files();
    for (p, t) in files.iter_mut() {
        if p == "manifest.json" {
            *t = t.replace("\"game\":", "\"art\": \"player-source\", \"game\":");
        }
    }
    files
}

fn example_with_art(name: &str, art: Option<&str>) -> (App, PackInfo) {
    let mut files = example_player_source();
    if let Some(t) = art {
        files.push(("ruleset/art_source.json".to_string(), t.to_string()));
    }
    let mut a = app(name);
    let info = a.load_pack_files(&files, true).unwrap();
    (a, info)
}

#[test]
fn an_art_source_is_display_data_and_its_address_never_reaches_the_interface() {
    let (_, plain) = example_with_art("art-plain", None);
    assert!(plain.art_source.is_none());
    assert!(serde_json::to_value(&plain).unwrap().get("art_source").is_none());
    let (_, with) = example_with_art("art-with", Some(EXAMPLE_ART));
    let mut files = example_player_source();
    let h0 = Game::load(&files).unwrap().pack_hash;
    files.push(("ruleset/art_source.json".to_string(), EXAMPLE_ART.to_string()));
    assert_eq!(Game::load(&files).unwrap().pack_hash, h0, "art source is not part of the pack hash");
    let json = serde_json::to_string(&with).unwrap();
    assert!(json.contains("Example images") && json.contains("Images belong to their owners."));
    assert!(!json.contains("example.invalid") && !json.contains("url_template"));
}

#[test]
fn a_bad_art_source_stops_the_pack_loading_and_names_the_file() {
    let mut files = example_player_source();
    files.push(("ruleset/art_source.json".to_string(), EXAMPLE_ART.replace("https", "http")));
    let e = app("art-bad").load_pack_files(&files, true).unwrap_err();
    assert!(e.contains("art_source.json") && e.contains("https"), "{e}");
    let mut own = example_files();
    own.push(("ruleset/art_source.json".to_string(), EXAMPLE_ART.to_string()));
    let e = app("art-own").load_pack_files(&own, true).unwrap_err();
    assert!(e.contains("own-faces"), "{e}");
}

#[test]
fn the_art_plan_lists_every_card_once_and_uses_the_apps_own_folder_when_none_is_chosen() {
    let (mut a, info) = example_with_art("art-plan", Some(EXAMPLE_ART));
    let plan = a.art_plan(&info.pack_id, "").unwrap();
    assert!(plan.default_folder && plan.folder.is_dir());
    assert!(plan.folder.starts_with(std::fs::canonicalize(scratch("art-plan-x").parent().unwrap().join("art-plan")).unwrap()));
    assert_eq!(plan.items.len() + plan.invalid.len(), info.cards.len());
    let first = &plan.items[0];
    assert_eq!(first.url, format!("https://img.example.invalid/c/{}.png", first.id));
    assert_eq!(a.art_status(&info.pack_id, "").unwrap().present, 0);
    std::fs::write(plan.folder.join(format!("{}.png", first.id)), b"x").unwrap();
    let st = a.art_status(&info.pack_id, &plan.folder.display().to_string()).unwrap();
    assert_eq!((st.total, st.present), (info.cards.len(), 1));
}

#[test]
fn the_art_plan_refuses_packs_without_a_source_and_folders_nobody_chose() {
    let (mut a, info) = example_with_art("art-none", None);
    assert!(a.art_plan(&info.pack_id, "").unwrap_err().contains("no card art source"));
    let (mut b, info) = example_with_art("art-refuse", Some(EXAMPLE_ART));
    let other = scratch("art-elsewhere");
    assert!(b.art_plan(&info.pack_id, &other.display().to_string()).unwrap_err().contains("not chosen"));
    assert!(b.art_status(&info.pack_id, &other.display().to_string()).is_err());
    assert!(b.art_plan("nope", "").is_err());
}

#[test]
fn web_play_fixture_matches_the_engine() {
    let mut app = app("web-play-fixture");
    app.grant_pack_folder(&op_test_pack_dir()).unwrap();
    let pack = app.load_pack(&op_source()).unwrap();
    let mut state = State::new(app.packs[&pack.pack_id].0.clone(), SEED, &op_req(0).decks).unwrap();
    let first = state.view(state.decision_maker().unwrap());
    assert_eq!(first.prompt.as_ref().unwrap().purpose, "first-player");
    let mut random = 19;
    let attack = loop {
        let view = state.view(state.decision_maker().expect("game ended before an attack was legal"));
        if view.legal_choices.iter().any(|c| matches!(c, Choice::Attack { .. })) {
            break view;
        }
        state.apply(view.legal_choices[human_pick(view.legal_choices.len(), &mut random)]).unwrap();
    };
    // The web shell goes through serde_json::Value, whose object fields are sorted.
    let actual = serde_json::json!({"pack": pack, "first": first, "attack": attack});
    let expected = include_str!("../../../apps/desktop/src/test/fixtures/engine-play.json");
    if std::env::var_os("UPDATE_ENGINE_PLAY_FIXTURE").is_some() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/test/fixtures/engine-play.json");
        std::fs::write(path, format!("{actual}\n")).unwrap();
    } else {
        assert_eq!(actual, serde_json::from_str::<serde_json::Value>(expected).unwrap());
    }
}

#[test]
fn effect_cues_follow_the_public_action_index() {
    let mut a = app("effect-cues");
    a.grant_pack_folder(&op_test_pack_dir()).unwrap();
    let p = a.load_pack(&op_source()).unwrap();
    let watcher = p.cards.iter().find(|c| c.id == "TC-R12").unwrap();
    assert_eq!(watcher.effects[0].steps, ["Draw 1 card"]);
}
