//! Gin Rummy (a rules-family game) through the app layer: matches finish, nothing hidden reaches the interface,
//! replay frames equal the live views, and a save resumes mid-hand.

use super::*;
use serde_json::Value;
use std::collections::BTreeSet;
use tcggym_engine::knock_rummy_program_choice;
use tcggym_engine::view::{CardView, View};

fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/app-test-scratch").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn gin_app(name: &str) -> App {
    let mut a = App::new(scratch(name));
    a.load_pack(&PackSource::GinRummy).unwrap();
    a
}

fn gin_req(human_seat: usize, seed: u64) -> StartRequest {
    StartRequest { pack_id: "gin-rummy".into(), decks: vec!["standard".into(), "standard".into()], human_seat, seed: Some(seed.to_string()) }
}

/// The human seat plays the built-in program's own choice from its own view, except every seventh move, which is the
/// first legal choice (so the two seats do not mirror each other).
fn human_choice(view: &View, n: usize) -> tcggym_engine::state::Choice {
    if n % 7 == 6 { view.legal_choices[0] } else { knock_rummy_program_choice(view) }
}

fn play_out(a: &mut App, id: u32, mut each: impl FnMut(&App, &GameSnapshot)) -> GameSnapshot {
    let mut snap = a.game_snapshot(id).unwrap();
    each(a, &snap);
    for n in 0..30_000 {
        snap = match snap.status {
            Status::Over => return snap,
            Status::WaitingForOpponent => a.program_move(id).unwrap(),
            Status::YourMove => {
                let view = &snap.observation.view;
                assert!(!view.legal_choices.is_empty());
                let c = human_choice(view, n);
                a.choose(id, c).unwrap()
            }
        };
        each(a, &snap);
    }
    panic!("the match did not end");
}

fn own_hand(v: &View, seat: usize) -> Vec<CardView> {
    v.players.iter().find(|p| p.seat == seat).and_then(|p| p.zones.iter().find(|z| z.name == "hand")).and_then(|z| z.cards.clone()).unwrap_or_default()
}

fn word_in(text: &str, id: &str) -> bool {
    text.match_indices(id).any(|(i, _)| {
        let before = text[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let after = text[i + id.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
        before && after
    })
}

fn has_handle(json: &str, h: u32) -> bool {
    ["\"handle\":", "\"card\":"].iter().any(|key| {
        json.match_indices(&format!("{key}{h}")).any(|(i, m)| !json[i + m.len()..].starts_with(|c: char| c.is_ascii_digit()))
    })
}

/// What the viewer has legitimately seen of the cards in the current hand (own hand, discard pile).
#[derive(Default)]
struct Seen {
    hand_no: u32,
    ids: BTreeSet<String>,
    handles: BTreeSet<u32>,
}

fn check_snapshot(a: &App, id: u32, seat: usize, snap: &GameSnapshot, seen: &mut Seen) -> usize {
    let state = &a.games.get(&id).unwrap().state;
    let v = &snap.observation.view;
    assert_eq!(v.viewer, seat);
    if let Some(d) = &v.deal {
        if d.hand != seen.hand_no {
            *seen = Seen { hand_no: d.hand, ..Seen::default() };
        }
    }
    for c in own_hand(v, seat).iter().chain(v.table.iter().filter(|z| z.name == "discard").flat_map(|z| z.cards.iter().flatten())) {
        seen.ids.insert(c.id.clone());
        seen.handles.insert(c.handle.0);
    }
    // The opponent's hand and the stock are never listed.
    for p in v.players.iter().filter(|p| p.seat != seat) {
        assert!(p.zones.iter().all(|z| z.cards.is_none()), "the opponent's cards are listed");
    }
    assert!(v.table.iter().filter(|z| z.name == "stock").all(|z| z.cards.is_none()), "the stock is listed");
    if let Some(m) = &v.melds {
        let mine: BTreeSet<_> = own_hand(v, seat).iter().map(|c| c.handle).collect();
        assert!(m.melds.iter().flat_map(|x| &x.cards).chain(&m.deadwood).all(|c| mine.contains(&c.handle)), "melds name a card that is not in the viewer's hand");
    }
    // The real opponent hand, from the opponent's own view of the real state.
    let other = 1 - seat;
    let theirs = own_hand(&state.view(other), other);
    // The summary of a finished hand is public and may name any card of that hand, so it is left out here.
    let mut value = serde_json::to_value(&snap.observation).unwrap();
    for key in ["round", "tally"] {
        value["view"].as_object_mut().unwrap().remove(key);
    }
    let json = value.to_string();
    let log: String = snap.log.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
    let mut examined = 0;
    for c in &theirs {
        if seen.ids.contains(&c.id) && seen.handles.contains(&c.handle.0) {
            continue;
        }
        examined += 1;
        assert!(!json.contains(&format!("\"id\":\"{}\"", c.id)), "hidden card {} in the observation", c.id);
        assert!(!has_handle(&json, c.handle.0), "hidden handle {} in the observation", c.handle.0);
        assert!(!word_in(&log, &c.id), "hidden card {} named in the log: {log}", c.id);
    }
    examined
}

#[test]
fn gin_rummy_loads_as_a_bundled_family_game() {
    let mut a = App::new(scratch("gin-load"));
    let p = a.load_pack(&PackSource::GinRummy).unwrap();
    assert_eq!(p.pack_id, "gin-rummy");
    let rules = p.rules_markdown.as_deref().expect("the bundled rules are shipped with the game");
    assert!(rules.starts_with("# Gin Rummy") && rules.contains("ties go to the defender"));
    assert_eq!(a.pack_info("gin-rummy").unwrap().rules_markdown.as_deref(), Some(rules));
    assert_eq!(p.family.as_deref(), Some("knock-rummy"));
    assert!(p.bundled);
    assert_eq!(p.players, 2);
    assert_eq!(p.cards.len(), 52);
    assert_eq!(p.art, "own-faces");
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["family"], "knock-rummy");
}

#[test]
fn full_gin_matches_against_the_program_finish_for_either_seat() {
    for seat in 0..2 {
        for k in 0..3u64 {
            let mut a = gin_app(&format!("gin-full{seat}{k}"));
            let id = a.start_game(&gin_req(seat, 1000 + k * 77 + seat as u64)).unwrap().game_id;
            let mut lines = 0;
            let end = play_out(&mut a, id, |_, s| lines += s.log.len());
            assert_eq!(end.status, Status::Over);
            let o = end.outcome.expect("an outcome");
            assert_eq!(o.reason, OutcomeReason::Score);
            assert!(o.winner.is_some());
            assert!(end.final_zones.is_none());
            let tally = end.observation.view.tally.as_ref().expect("the final tally");
            assert!(tally.seats.iter().any(|s| s.total >= tally.target));
            assert!(lines > 20, "the log has lines ({lines})");
            assert!(a.save_game(id).is_err(), "a finished game cannot be saved");
        }
    }
}

#[test]
fn no_hidden_gin_card_reaches_the_interface_and_replay_frames_equal_the_live_views() {
    let mut examined = 0;
    let mut compared = 0;
    for seat in 0..2 {
        let mut a = gin_app(&format!("gin-leak{seat}"));
        let id = a.start_game(&gin_req(seat, 31_337 + seat as u64)).unwrap().game_id;
        let mut seen = Seen::default();
        let mut views: Vec<Value> = Vec::new();
        play_out(&mut a, id, |app, s| {
            examined += check_snapshot(app, id, seat, s, &mut seen);
            views.push(serde_json::to_value(&s.observation.view).unwrap());
        });
        let (text, _) = a.replay_json(id).unwrap();
        let info = a.open_replay_json(&text).unwrap();
        assert_eq!(info.total_steps + 1, views.len());
        let every = (info.total_steps / 40).max(1);
        let steps: Vec<usize> = (0..=info.total_steps).step_by(every).chain([info.total_steps]).collect();
        for step in steps {
            let frame = a.replay_frame(info.replay_id, step, seat).unwrap();
            assert_eq!(serde_json::to_value(&frame.observation.view).unwrap(), views[step], "seat {seat} step {step}");
            assert!(frame.final_zones.is_none());
            // The other seat's frame lists only that seat's own hand.
            let theirs = a.replay_frame(info.replay_id, step, 1 - seat).unwrap();
            let mine_in_theirs = theirs.observation.view.players.iter().find(|p| p.seat == seat).unwrap();
            assert!(mine_in_theirs.zones.iter().all(|z| z.cards.is_none()));
            let ids: Vec<String> = own_hand(&frame.observation.view, seat).iter().map(|c| c.id.clone()).collect();
            let their_json = serde_json::to_string(&{
                let mut v = serde_json::to_value(&theirs.observation.view).unwrap();
                for key in ["round", "tally"] {
                    v.as_object_mut().unwrap().remove(key);
                }
                v
            }).unwrap();
            let discard: BTreeSet<String> = theirs.observation.view.table.iter().filter(|z| z.name == "discard").flat_map(|z| z.cards.iter().flatten()).map(|c| c.id.clone()).collect();
            for id in ids.iter().filter(|i| !discard.contains(*i)) {
                assert!(!their_json.contains(&format!("\"id\":\"{id}\"")), "{id} leaked into the other seat's frame at step {step}");
            }
            compared += 1;
        }
    }
    assert!(examined > 300, "the check really ran ({examined})");
    assert!(compared > 60);
}

#[test]
fn a_gin_save_resumes_mid_hand_and_the_match_finishes() {
    let mut a = gin_app("gin-save");
    let id = a.start_game(&gin_req(0, 2024)).unwrap().game_id;
    let mut snap = a.game_snapshot(id).unwrap();
    let mut n = 0;
    while n < 40 && snap.status != Status::Over {
        snap = match snap.status {
            Status::WaitingForOpponent => a.program_move(id).unwrap(),
            _ => a.choose(id, human_choice(&snap.observation.view, n)).unwrap(),
        };
        n += 1;
    }
    assert_eq!(snap.status != Status::Over, true);
    let info = a.save_game(id).unwrap();
    a.close_game(id);
    let resumed = a.load_game(&info.id).unwrap();
    assert_eq!(serde_json::to_value(&resumed.observation.view).unwrap(), serde_json::to_value(&snap.observation.view).unwrap());
    assert_eq!(resumed.status, snap.status);
    let rid = resumed.game_id;
    let end = play_out(&mut a, rid, |_, _| {});
    assert_eq!(end.outcome.unwrap().reason, OutcomeReason::Score);
    assert!(a.list_saves().unwrap().is_empty(), "a finished game deletes its saves");
}

#[test]
fn gin_log_lines_name_only_what_the_viewer_may_know() {
    let mut a = gin_app("gin-log");
    let id = a.start_game(&gin_req(0, 5)).unwrap().game_id;
    let mut all = Vec::new();
    play_out(&mut a, id, |_, s| all.extend(s.log.clone()));
    assert!(all.iter().any(|l| l.text.starts_with("You drew ") && l.text.ends_with("from the stock.")));
    assert!(all.iter().any(|l| l.text == "Built-in program drew from the stock." || l.text.starts_with("Built-in program took")));
    assert!(all.iter().all(|l| !l.text.contains("Opponent") && !l.text.contains("Player 1")));
    assert!(all.iter().any(|l| l.text.starts_with("Hand 1:")));
}

fn check_round_privacy(v: &View, seat: usize, laid_off_as_defender: &mut u32, void_seen: &mut u32) {
    let Some(r) = &v.round else { return };
    match r.status {
        tcggym_engine::family::knock_rummy::view::RoundStatus::LayingOff => {
            assert!(r.knocker.is_some());
            if r.knocker != Some(seat) {
                assert!(r.knock_card.is_none(), "the knock discard reached the defender");
                *laid_off_as_defender += 1;
            } else {
                assert!(r.knock_card.is_some(), "the knocker sees their own knock discard");
            }
        }
        tcggym_engine::family::knock_rummy::view::RoundStatus::Scored => assert!(r.knock_card.is_some()),
        tcggym_engine::family::knock_rummy::view::RoundStatus::Void => {
            *void_seen += 1;
            let theirs = &r.seats[1 - seat];
            assert!(!theirs.revealed && theirs.melds.is_empty() && theirs.deadwood.is_empty());
            assert!(r.seats[seat].revealed);
        }
    }
}

#[test]
fn the_knock_discard_stays_face_down_for_the_defender_in_live_views_and_replay_frames() {
    let (mut defended, mut voids) = (0, 0);
    for seat in 0..2 {
        for k in 0..3u64 {
            let mut a = gin_app(&format!("gin-knock{seat}{k}"));
            let id = a.start_game(&gin_req(seat, 77 + k * 13 + seat as u64)).unwrap().game_id;
            play_out(&mut a, id, |_, s| check_round_privacy(&s.observation.view, seat, &mut defended, &mut voids));
            let (text, _) = a.replay_json(id).unwrap();
            let info = a.open_replay_json(&text).unwrap();
            for step in (0..=info.total_steps).step_by(3) {
                for viewer in 0..2 {
                    let frame = a.replay_frame(info.replay_id, step, viewer).unwrap();
                    check_round_privacy(&frame.observation.view, viewer, &mut defended, &mut voids);
                }
            }
        }
    }
    assert!(defended > 10, "defender positions were checked ({defended})");
}

#[test]
fn a_resumed_or_replayed_log_is_the_log_live_play_had_and_a_concession_names_who_gave_up() {
    let mut a = gin_app("gin-rebuild");
    let first = a.start_game(&gin_req(1, 99)).unwrap();
    let id = first.game_id;
    let mut live: Vec<String> = first.log.iter().map(|l| l.text.clone()).collect();
    assert!(live[0].starts_with("Hand 1 \u{2014} "));
    let mut snap = a.game_snapshot(id).unwrap();
    for n in 0..60 {
        if snap.status == Status::Over {
            break;
        }
        snap = match snap.status {
            Status::WaitingForOpponent => a.program_move(id).unwrap(),
            _ => a.choose(id, human_choice(&snap.observation.view, n)).unwrap(),
        };
        live.extend(snap.log.iter().map(|l| l.text.clone()));
    }
    let names = describe::family_names(2, Some(1));
    let rebuilt: Vec<String> = rebuild_log(&a.games.get(&id).unwrap().state, 1, &names).unwrap().into_iter().map(|l| l.text).collect();
    assert_eq!(rebuilt, live);
    let over = a.concede(id).unwrap();
    assert_eq!(over.status, Status::Over);
    let o = over.outcome.unwrap();
    assert_eq!((o.reason, o.winner, o.conceded_by), (OutcomeReason::Conceded, Some(0), Some(1)));
}
