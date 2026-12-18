//! Tests that need to set up exact situations by hand (hand-worked card examples) and
//! the hidden-information test, which rearranges the other player's secret cards.

use crate::catalog::Game;
use crate::state::*;

use crate::{Choice, EndReason};
use std::path::Path;
use std::sync::Arc;


const HAND: usize = 1;
const FIELD: usize = 2;
const GRAVE: usize = 3;
const DECK: usize = 0;

fn put(st: &mut State, p: usize, zone: usize, card: &str) {
    let def = st.game.0.card_index[card];
    // A fresh handle: above every handle in use.
    let top = st.players.iter().flat_map(|pl| pl.zones.iter().flatten()).map(|c| c.handle.0).max().unwrap_or(0);
    st.players[p].zones[zone].push(CardInst::new(def, Handle(top + 1)));
}

fn life(st: &State, p: usize) -> i64 {
    st.players[p].counters[0]
}

fn h(st: &State, p: usize, zone: usize, i: usize) -> Handle {
    st.players[p].zones[zone][i].handle
}

/// Play the card at position `hand_index` of seat 0's hand (by its handle).
fn play(st: &mut State, hand_index: usize) {
    let card = h(st, st.active, HAND, hand_index);
    st.apply(Choice::Play { action: 0, card }).unwrap();
}

fn scramble_hidden(st: &mut State, seat: usize, rng: &mut crate::Rng, include_hand: bool) {
    let n = st.game.0.cards.len() as u64;
    let rs = st.game.0.ruleset.clone();
    for (zi, z) in rs.zones.iter().enumerate() {
        let hidden = match z.visibility {
            crate::catalog::Visibility::Hidden => true,
            crate::catalog::Visibility::Owner => include_hand,
            crate::catalog::Visibility::Public => false,
        };
        if hidden {
            for c in &mut st.players[seat].zones[zi] {
                c.def = rng.below(n) as usize;
                // Face-down cards may also differ in tiredness and in temporary bonuses.
                c.rested = rng.below(2) == 1;
                c.mods = (0..rng.below(3)).map(|_| (rng.below(2) as usize, rng.below(7) as i64 - 3)).collect();
            }
            // Positions on the board are public structure (attacks and questions refer to
            // them), so only the identities of face-down board cards are changed, not their order.
            if zi != rs.roles.board {
                rng.shuffle(&mut st.players[seat].zones[zi]);
            }
        }
    }
}

/// Give the cards of `seat` that sit in zones the viewer cannot see new handle numbers (a
/// permutation among themselves), except handles that something the viewer is shown names
/// (`protected`). The identities of hidden cards are not part of what a viewer may know,
/// and neither are the numbers of the handles nobody was shown.
fn renumber_hidden(st: &mut State, viewer: usize, seat: usize, protected: &std::collections::BTreeSet<Handle>, rng: &mut crate::Rng) {
    let rs = st.game.0.ruleset.clone();
    let mut slots: Vec<(usize, usize)> = Vec::new();
    for zi in 0..rs.zones.len() {
        if st.can_see(viewer, zi, seat) {
            continue;
        }
        for (i, c) in st.players[seat].zones[zi].iter().enumerate() {
            if !protected.contains(&c.handle) {
                slots.push((zi, i));
            }
        }
    }
    let mut handles: Vec<Handle> = slots.iter().map(|&(z, i)| st.players[seat].zones[z][i].handle).collect();
    rng.shuffle(&mut handles);
    for (&(z, i), h) in slots.iter().zip(handles) {
        st.players[seat].zones[z][i].handle = h;
    }
}

/// Handles the stack and the open question refer to (they must stay put when handles are renumbered).
fn referenced_handles(st: &State) -> std::collections::BTreeSet<Handle> {
    let mut out = std::collections::BTreeSet::new();
    for t in &st.stack {
        match t {
            Task::Effect(e) => {
                out.insert(e.source);
            }
            Task::Taken { source, .. } | Task::FinishTaken { source, .. } => {
                out.insert(*source);
            }
            Task::ClearReveals(cards) => out.extend(cards.iter().copied()),
            Task::Battle { source, target, .. } => {
                out.insert(*source);
                if let TargetRef::Unit(h) = target {
                    out.insert(*h);
                }
            }
            Task::AttackCost { attacker, target, .. } => {
                out.insert(*attacker);
                if let TargetRef::Unit(h) = target {
                    out.insert(*h);
                }
            }
            Task::AttackPayment { attacker, target, cursor, .. } => {
                out.insert(*attacker);
                if let TargetRef::Unit(card) = target {
                    out.insert(*card);
                }
                out.extend(cursor.chosen);
            }
            Task::Window { .. } | Task::Setup { .. } | Task::Damage { .. } | Task::DestroyGroup { .. } | Task::DamageTriggers(_) | Task::EntryTriggers(_) => {}
            Task::Enter { card, .. } => {
                out.insert(*card);
            }
            Task::Replace { target, .. } => {
                out.insert(*target);
            }
            Task::Order { chosen, rest, .. } => {
                out.extend(chosen.iter().chain(rest.iter()).map(|t| t.source));
            }
        }
    }
    if let Some(p) = &st.prompt {
        for o in &p.options {
            if let Opt::Card(h) = o {
                out.insert(*h);
            }
        }
    }
    out
}


#[test]
fn views_never_leak_in_a_three_player_game() {
    let trio = Arc::new(Game::load(&trio_files()).unwrap());
    leak_check(trio, &["trio-deck", "trio-deck", "trio-deck"], 40);
}

#[test]
fn views_never_leak_in_a_three_player_game_with_response_windows() {
    let trio = Arc::new(Game::load(&trio_window_files()).unwrap());
    leak_check(trio, &["trio-deck", "trio-deck", "trio-deck"], 40);
}

fn trio_window_files() -> Vec<(String, String)> {
    let mut files = Vec::new();
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "json") {
                out.push((p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/packs/trio-window");
    walk(&dir, &dir, &mut files);
    files
}


fn leak_check(g: Arc<Game>, decks: &[&str], games: u64) {
    let mut rng = crate::Rng::new(4242);
    let seats = decks.len();
    let mut renumbered = 0u32;
    for seed in 0..games {
        let mut st = State::new(g.clone(), seed, decks).unwrap();
        let mut choice_rng = crate::Rng::new(seed + 5);
        while !st.is_over() {
            for viewer in 0..seats {
                let base = serde_json::to_string(&st.view(viewer)).unwrap();
                let obs = st.observe(viewer);
                let base_obs = serde_json::to_string(&obs).unwrap();
                // Every other player's hidden cards are different cards (other identities, tiredness,
                // bonuses and handle numbers): nothing the viewer sees may change.
                let mut alt = st.clone();
                let mut protected = referenced_handles(&st);
                for seat in &obs.exposed {
                    for zone in seat {
                        protected.extend(zone.iter().copied());
                    }
                }
                for other in (0..seats).filter(|&o| o != viewer) {
                    scramble_hidden(&mut alt, other, &mut rng, true);
                    let before: Vec<Handle> = alt.players[other].zones.iter().flatten().map(|c| c.handle).collect();
                    renumber_hidden(&mut alt, viewer, other, &protected, &mut rng);
                    let after: Vec<Handle> = alt.players[other].zones.iter().flatten().map(|c| c.handle).collect();
                    renumbered += (before != after) as u32;
                }
                // The random generator state is secret too (it decides future shuffles).
                alt.rng = crate::Rng::new(rng.next_u64());
                assert_eq!(base, serde_json::to_string(&alt.view(viewer)).unwrap(), "leak to seat {viewer}, seed {seed}");
                assert_eq!(base_obs, serde_json::to_string(&alt.observe(viewer)).unwrap(), "observation leak to seat {viewer}, seed {seed}");
                // The viewer's own deck order is secret too (unless a look-at question is open).
                if st.prompt.is_none() {
                    let mut alt = st.clone();
                    let rs = alt.game.0.ruleset.clone();
                    alt.rng = crate::Rng::new(rng.next_u64());
                    // (What the viewer has learned about the bottom of it, `known_order`, is theirs to see:
                    // only the part they do not know is scrambled.)
                    let unknown = alt.players[viewer].zones[rs.roles.library].len() - alt.players[viewer].known_bottom.len();
                    rng.shuffle(&mut alt.players[viewer].zones[rs.roles.library][..unknown]);
                    for c in &mut alt.players[viewer].zones[rs.roles.library][..unknown] {
                        c.def = rng.below(alt.game.0.cards.len() as u64) as usize;
                    }
                    assert_eq!(base, serde_json::to_string(&alt.view(viewer)).unwrap(), "own deck order leaked, seed {seed}");
                    assert_eq!(base_obs, serde_json::to_string(&alt.observe(viewer)).unwrap(), "observation leaked own deck order, seed {seed}");
                }
            }
            let legal = st.legal_choices();
            st.apply(legal[choice_rng.below(legal.len() as u64) as usize]).unwrap();
        }
    }
    assert!(renumbered > 100, "the test really changed handle numbers ({renumbered})");
}


fn trio_table(mana: i64) -> State {
    trio_table_with(mana, None)
}

fn trio_files() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/packs/trio");
    let mut files = Vec::new();
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "json") {
                out.push((p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    walk(&dir, &dir, &mut files);
    files
}

fn trio_table_with(mana: i64, patch: Option<(&str, &str)>) -> State {
    let mut files = trio_files();
    if let Some((from, to)) = patch {
        let f = files.iter_mut().find(|(p, _)| p == "ruleset/ruleset.json").unwrap();
        assert!(f.1.contains(from));
        f.1 = f.1.replace(from, to);
    }
    trio_table_from(files, mana)
}

fn trio_table_from(files: Vec<(String, String)>, mana: i64) -> State {
    let g = Arc::new(Game::load(&files).unwrap());
    let mut st = State::new(g, 1, &["trio-deck", "trio-deck", "trio-deck"]).unwrap();
    for p in 0..3 {
        for z in 0..4 {
            st.players[p].zones[z].clear();
        }
    }
    st.players[0].counters[2] = mana;
    assert_eq!(st.phase_name(), "main");
    // Enough cards in every deck that nobody decks out during a short test.
    for p in 0..3 {
        for _ in 0..6 {
            put(&mut st, p, DECK, "TRIO-001");
        }
    }
    st
}

#[test]
fn who_opponent_means_every_other_player_in_a_three_player_game() {
    let mut st = trio_table(2);
    put(&mut st, 0, HAND, "TRIO-002"); // every opponent loses 2
    play(&mut st, 0);
    assert_eq!((life(&st, 0), life(&st, 1), life(&st, 2)), (8, 6, 6));
    // random discard from every opponent
    let mut st = trio_table(1);
    put(&mut st, 0, HAND, "TRIO-003");
    for p in 1..3 {
        put(&mut st, p, HAND, "TRIO-001");
        put(&mut st, p, HAND, "TRIO-001");
    }
    play(&mut st, 0);
    assert_eq!((st.players[1].zones[HAND].len(), st.players[2].zones[HAND].len()), (1, 1));
    assert_eq!((st.players[1].zones[GRAVE].len(), st.players[2].zones[GRAVE].len()), (1, 1));
}

#[test]
fn attacks_can_target_each_opposing_player_and_unit() {
    let mut st = trio_table(0);
    put(&mut st, 0, FIELD, "TRIO-004");
    put(&mut st, 2, FIELD, "TRIO-001");
    let a = h(&st, 0, FIELD, 0);
    let legal = st.legal_choices();
    for target in [AttackTarget::Player { seat: 1 }, AttackTarget::Player { seat: 2 }, AttackTarget::Unit { card: h(&st, 2, FIELD, 0) }] {
        assert!(legal.contains(&Choice::Attack { action: 1, attacker: a, target }), "{target:?}");
    }
    assert!(!legal.contains(&Choice::Attack { action: 1, attacker: a, target: AttackTarget::Player { seat: 0 } }), "no attacking yourself");
    st.apply(Choice::Attack { action: 1, attacker: a, target: AttackTarget::Player { seat: 2 } }).unwrap();
    assert_eq!((life(&st, 1), life(&st, 2)), (8, 4));
}

#[test]
fn turn_order_follows_the_seats_and_skips_eliminated_players() {
    let mut st = trio_table(0);
    let mut order = vec![st.active_player()];
    for _ in 0..3 {
        st.apply(Choice::EndPhase).unwrap();
        order.push(st.active_player());
    }
    assert_eq!(order, [0, 1, 2, 0]);
    // Seat 2 is knocked out during seat 0's turn: the game goes on between seats 0 and 1.
    let mut st = trio_table(0);
    put(&mut st, 0, FIELD, "TRIO-004");
    st.players[2].counters[0] = 4;
    let a = h(&st, 0, FIELD, 0);
    st.apply(Choice::Attack { action: 1, attacker: a, target: AttackTarget::Player { seat: 2 } }).unwrap();
    assert!(!st.is_over(), "two players are still in the game");
    assert!(!st.view(0).players[2].alive && st.view(0).players[0].alive && st.view(0).players[1].alive);
    st.apply(Choice::EndPhase).unwrap();
    assert_eq!(st.active_player(), 1);
    st.apply(Choice::EndPhase).unwrap();
    assert_eq!(st.active_player(), 0, "seat 2 is skipped");
}

#[test]
fn the_last_player_standing_wins_and_simultaneous_losses_draw() {
    let mut st = trio_table(0);
    put(&mut st, 0, FIELD, "TRIO-004");
    st.players[1].counters[0] = 4;
    st.players[2].counters[0] = 4;
    let a = h(&st, 0, FIELD, 0);
    st.apply(Choice::Attack { action: 1, attacker: a, target: AttackTarget::Player { seat: 1 } }).unwrap();
    assert!(!st.is_over());
    st.players[0].zones[FIELD][0].rested = false;
    st.apply(Choice::Attack { action: 1, attacker: a, target: AttackTarget::Player { seat: 2 } }).unwrap();
    let r = st.result().unwrap();
    assert_eq!((r.winner, &r.reason), (Some(0), &EndReason::CounterLoss { counter: "life".into() }));
    // All remaining players lose at the same moment: a draw.
    let mut st = trio_table(0);
    for p in 0..3 {
        st.players[p].counters[0] = 0;
    }
    st.apply(Choice::EndPhase).unwrap();
    let r = st.result().unwrap();
    assert_eq!((r.winner, &r.reason), (None, &EndReason::CounterLoss { counter: "life".into() }));
}

#[test]
fn the_next_seat_rule_makes_only_one_player_the_opponent() {
    let mut st = trio_table_with(2, Some(("\"opponents\": \"all-others\"", "\"opponents\": \"next-seat\"")));
    put(&mut st, 0, HAND, "TRIO-002");
    put(&mut st, 0, FIELD, "TRIO-004");
    let a = h(&st, 0, FIELD, 0);
    st.players[0].zones[FIELD][0].rested = false;
    let legal = st.legal_choices();
    assert!(legal.contains(&Choice::Attack { action: 1, attacker: a, target: AttackTarget::Player { seat: 1 } }));
    assert!(!legal.contains(&Choice::Attack { action: 1, attacker: a, target: AttackTarget::Player { seat: 2 } }));
    play(&mut st, 0);
    assert_eq!((life(&st, 1), life(&st, 2)), (6, 8), "only the next seat is hit");
}


#[test]
fn several_responders_are_asked_in_turn_order_and_everyone_must_pass_in_a_row() {
    // Three players: after an attack, seats 1 and 2 may both respond. Add a window and a
    // cancel card to the trio pack.
    let mut files = trio_files();
    let f = files.iter_mut().find(|(p, _)| p == "ruleset/ruleset.json").unwrap();
    f.1 = f.1.replace("  \"end\": {", "  \"windows\": [{\"name\": \"w\", \"after\": \"attack\", \"responders\": \"opponents\", \"from\": \"hand\", \"pay\": \"mana\", \"cost_stat\": \"cost\"}],\n  \"end\": {");
    files.push((
        "cards/base/TRIO-005.json".into(),
        r#"{"id": "TRIO-005", "name": "Test Veil", "kind": "spell", "stats": {"cost": 0},
            "effects": [{"trigger": "on-response", "window": "w", "actions": [{"block": "damage", "counter": "life", "amount": 1, "who": "opponent"}]}],
            "text": "Response: every opponent loses 1 life.", "verified": null}"#
            .into(),
    ));
    let mut st = trio_table_from(files, 0);
    put(&mut st, 0, FIELD, "TRIO-004");
    put(&mut st, 1, HAND, "TRIO-005");
    put(&mut st, 2, HAND, "TRIO-005");
    attack_nowait3(&mut st, 0, 2);
    // Turn order after seat 0: seat 1 first, then seat 2.
    assert_eq!(st.decision_maker(), Some(1));
    st.apply(Choice::Pass).unwrap();
    assert_eq!(st.decision_maker(), Some(2));
    let r2 = h(&st, 2, HAND, 0);
    st.apply(Choice::Select { card: r2 }).unwrap(); // seat 2 responds: everybody loses 1 life but seat 2
    assert_eq!((life(&st, 0), life(&st, 1), life(&st, 2)), (7, 7, 8));
    // After a response the cycle starts again: seat 0 is not asked (not a responder), seat 1 then seat 2.
    assert_eq!(st.decision_maker(), Some(1));
    let r1 = h(&st, 1, HAND, 0);
    st.apply(Choice::Select { card: r1 }).unwrap();
    assert_eq!(st.decision_maker(), Some(2));
    st.apply(Choice::Pass).unwrap();
    assert_eq!(st.decision_maker(), Some(1), "one pass is not enough: seat 1 must pass too");
    st.apply(Choice::Pass).unwrap();
    assert_eq!(life(&st, 2), 8 - 1 - 4, "responses and the attack all resolved, once everybody passed");
    assert!(st.stack.is_empty());
}

fn attack_nowait3(st: &mut State, attacker: usize, seat: usize) {
    let a = h(st, st.active, FIELD, attacker);
    st.apply(Choice::Attack { action: 1, attacker: a, target: AttackTarget::Player { seat } }).unwrap();
}

#[test]
fn every_listed_trigger_name_parses() {
    for name in crate::pack::TRIGGER_NAMES {
        assert!(crate::pack::trigger_by_name(name).is_some(), "{name} is listed but does not parse");
    }
    assert!(crate::pack::trigger_by_name("on-plya").is_none());
}
