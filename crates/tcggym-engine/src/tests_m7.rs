//! Milestone 7 tests: the One Piece ruleset (`tests/fixtures/onepiece/ruleset/ruleset.json`) and the engine features it needed,
//! proven on **original** test cards shaped like the real ones (`tests/fixtures/onepiece/test-cards/`). No private file is read.
//! Each scenario cites the comprehensive-rules numbers (version 1.2.1) it checks; the rules text itself is never copied.

use crate::catalog::Game;
use crate::state::*;
use crate::Choice;
use std::path::Path;
use std::sync::Arc;

// zones of the ruleset, in declaration order
const DECK: usize = 0;
const HAND: usize = 1;
const TRASH: usize = 2;
const LIFE: usize = 3;
const LEADER: usize = 4;
const CHAR: usize = 5;
const STAGE: usize = 6;
const DON_DECK: usize = 7;
const COST: usize = 8;
// actions
const PLAY: usize = 0;
const ATTACH: usize = 1;
const ATTACK: usize = 2;
// stats
const POWER: usize = 1;
// phases
const MAIN: usize = 4;

fn read_dir(root: &Path) -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "json") {
                out.push((p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

pub(crate) fn op_files() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/onepiece");
    let mut files = Vec::new();
    for (p, t) in read_dir(&root) {
        if let Some(rest) = p.strip_prefix("test-cards/") {
            files.push((rest.to_string(), t));
        } else {
            files.push((p, t));
        }
    }
    files
}

pub(crate) fn op() -> Arc<Game> {
    Arc::new(Game::load(&op_files()).unwrap_or_else(|e| panic!("{e}")))
}

/// The pack files with extra cards (JSON text) added, for rules that need a card the shared test set does not have.
pub(crate) fn with_cards(extra: &[&str]) -> Arc<Game> {
    let mut files = op_files();
    for t in extra {
        let v: serde_json::Value = serde_json::from_str(t).unwrap();
        let id = v["id"].as_str().unwrap().to_string();
        files.push((format!("cards/test/{id}.json"), t.to_string()));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

const DECKS: [&str; 2] = ["test-red", "test-green"];

pub(crate) fn start(g: &Arc<Game>, seed: u64) -> State {
    let mut st = State::new(g.clone(), seed, &DECKS).unwrap();
    // the chooser (decided by the seeded flip) goes first; nobody redraws
    while let Some(p) = st.prompt.as_ref().filter(|p| matches!(p.purpose, Purpose::Mulligan | Purpose::FirstPlayer)) {
        let c = if p.purpose == Purpose::FirstPlayer { Choice::Seat { seat: p.player } } else { Choice::Answer { yes: false } };
        st.apply(c).unwrap();
    }
    st
}

pub(crate) fn put(st: &mut State, p: usize, zone: usize, card: &str) -> Handle {
    let def = st.game.0.card_index[card];
    let top = st
        .players
        .iter()
        .flat_map(|pl| pl.zones.iter().flatten().flat_map(|c| std::iter::once(c.handle).chain(c.attached.iter().map(|a| a.handle))))
        .map(|h| h.0)
        .max()
        .unwrap_or(0);
    let handle = Handle(top + 1);
    st.players[p].zones[zone].push(CardInst::new(def, handle));
    handle
}

/// A blank table in the main phase of turn 5, seat 0 to move: leaders in play (seat 0 `TC-L01`, seat 1 `TC-L02`), five life
/// cards and 12 spare cards in each deck, no DON.
pub(crate) fn table_in(g: &Arc<Game>) -> State {
    let mut st = start(g, 1);
    for p in 0..2 {
        for z in 0..st.players[p].zones.len() {
            st.players[p].zones[z].clear();
        }
        st.players[p].known_bottom.clear();
    }
    st.active = 0;
    st.turn = 5;
    st.turns_taken = vec![3, 2];
    st.first_seat = 0;
    st.used.clear();
    st.actions_this_turn = 0;
    st.stack.clear();
    st.prompt = None;
    st.ending = false;
    st.phase = MAIN;
    st.phase_started = true;
    put(&mut st, 0, LEADER, "TC-L01");
    put(&mut st, 1, LEADER, "TC-L02");
    for p in 0..2 {
        for _ in 0..12 {
            put(&mut st, p, DECK, "TC-R01");
        }
        for _ in 0..5 {
            put(&mut st, p, LIFE, "TC-R01");
        }
    }
    st
}

pub(crate) fn table() -> State {
    table_in(&op())
}

pub(crate) fn dons(st: &mut State, p: usize, n: usize) {
    for _ in 0..n {
        put(st, p, COST, "TC-DON");
    }
}

pub(crate) fn unit(st: &mut State, p: usize, card: &str) -> Handle {
    let h = put(st, p, CHAR, card);
    // not fresh: it arrived in an earlier turn
    st.players[p].zones[CHAR].last_mut().unwrap().entered = 1;
    h
}

pub(crate) fn hand(st: &mut State, p: usize, card: &str) -> Handle {
    put(st, p, HAND, card)
}

pub(crate) fn inst(st: &State, h: Handle) -> &CardInst {
    let (o, z, i) = st.locate(h).unwrap();
    &st.players[o].zones[z][i]
}

pub(crate) fn where_is(st: &State, h: Handle) -> Option<(usize, usize)> {
    st.locate(h).map(|(o, z, _)| (o, z))
}

pub(crate) fn n(st: &State, p: usize, zone: usize) -> usize {
    st.players[p].zones[zone].len()
}

pub(crate) fn ready_dons(st: &State, p: usize) -> usize {
    st.players[p].zones[COST].iter().filter(|c| !c.rested).count()
}

pub(crate) fn rested_dons(st: &State, p: usize) -> usize {
    st.players[p].zones[COST].iter().filter(|c| c.rested).count()
}

pub(crate) fn play(st: &mut State, h: Handle) {
    st.apply(Choice::Play { action: PLAY, card: h }).unwrap_or_else(|e| panic!("play {h:?}: {e}"));
}

pub(crate) fn can_play(st: &State, h: Handle) -> bool {
    st.legal_choices().contains(&Choice::Play { action: PLAY, card: h })
}

pub(crate) fn purpose(st: &State) -> Option<Purpose> {
    st.prompt.as_ref().map(|p| p.purpose)
}

pub(crate) fn options(st: &State) -> Vec<Opt> {
    st.prompt.as_ref().map(|p| p.options.clone()).unwrap_or_default()
}

pub(crate) fn card_options(st: &State) -> Vec<Handle> {
    options(st).iter().filter_map(|o| if let Opt::Card(h) = o { Some(*h) } else { None }).collect()
}

pub(crate) fn choose(st: &mut State, h: Handle) {
    st.apply(Choice::Select { card: h }).unwrap_or_else(|e| panic!("choose {h:?}: {e}"));
}

pub(crate) fn say(st: &mut State, yes: bool) {
    st.apply(Choice::Answer { yes }).unwrap_or_else(|e| panic!("answer: {e}"));
}

pub(crate) fn end_phase(st: &mut State) {
    st.apply(Choice::EndPhase).unwrap();
}

pub(crate) fn attack_unit(st: &mut State, attacker: Handle, target: Handle) {
    st.apply(Choice::Attack { action: ATTACK, attacker, target: AttackTarget::Unit { card: target } }).unwrap_or_else(|e| panic!("attack: {e}"));
}

fn can_attack(st: &State, attacker: Handle) -> bool {
    st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { attacker: a, .. } if *a == attacker))
}

fn can_attack_target(st: &State, attacker: Handle, target: Handle) -> bool {
    st.legal_choices().contains(&Choice::Attack { action: ATTACK, attacker, target: AttackTarget::Unit { card: target } })
}

pub(crate) fn pass_all(st: &mut State) {
    while purpose(st) == Some(Purpose::Respond) {
        st.apply(Choice::Pass).unwrap();
    }
}

pub(crate) fn leader(st: &State, p: usize) -> Handle {
    st.players[p].zones[LEADER][0].handle
}

pub(crate) fn power(st: &State, h: Handle) -> i64 {
    let (o, z, i) = st.locate(h).unwrap();
    st.ctx().stat(o, z, &st.players[o].zones[z][i], POWER)
}

pub(crate) fn has_flag(st: &State, h: Handle, name: &str) -> bool {
    let (o, z, i) = st.locate(h).unwrap();
    st.ctx().flag_names(None, o, z, &st.players[o].zones[z][i]).iter().any(|f| f == name)
}

/// Attach `k` DON from the player's cost area to a unit (no question), taking ready ones first.
pub(crate) fn give(st: &mut State, p: usize, target: Handle, k: usize) {
    for _ in 0..k {
        let i = st.players[p].zones[COST].iter().position(|c| !c.rested).expect("a ready DON to give");
        let c = st.players[p].zones[COST].remove(i);
        let (o, z, j) = st.locate(target).unwrap();
        assert_eq!(o, p);
        st.players[o].zones[z][j].attached.push(c);
    }
}

/// Pass the rest of the turn and every automatic step until `seat` is the active player in its main phase.
fn pass_until_main_of(st: &mut State, seat: usize) {
    end_phase(st);
    for _ in 0..60 {
        if st.active == seat && st.phase_name() == "main" && st.prompt.is_none() {
            return;
        }
        if st.prompt.is_some() {
            panic!("a question is open while passing the turn: {:?}", st.prompt);
        }
        end_phase(st);
    }
    panic!("never reached the main phase of seat {seat}");
}

/// Answer ordering questions with their first option.
pub(crate) fn settle(st: &mut State) {
    while purpose(st) == Some(Purpose::Order) {
        let c = options(st)[0].choice();
        st.apply(c).unwrap();
    }
}

// =========================================================================================

#[test]
fn the_one_piece_ruleset_loads_with_the_test_cards() {
    let g = op();
    assert_eq!(g.manifest.game, "onepiece");
    assert!(g.cards.len() >= 30);
    assert_eq!(g.decks.len(), 2);
    assert!(g.cards.iter().all(|c| c.needs.is_empty()), "{:?}", g.cards.iter().filter(|c| !c.needs.is_empty()).map(|c| (&c.id, &c.needs)).collect::<Vec<_>>());
    let f = &g.formats[0];
    assert_eq!(f.rules_version.as_deref(), Some("1.2.1"));
    assert_eq!(f.rules_sha256.as_deref(), Some("4709b6327b396ffa3cff9f773adfa560d4be66a3162aa4176b4523a552161bd0"));
}

// ---------------------------------------------------------------------------------------------
// Game setup (rules 5-2-1, 2-9-2, 5-1-2) and the first turns (6-3-1, 6-4-1, 6-5-6-1)

#[test]
fn setup_deals_five_cards_asks_the_mulligan_in_turn_order_and_puts_life_below_the_leader_life_value() {
    // 5-2-1-6: five cards, the first player may redraw first. 5-2-1-7 / 2-9-2: life cards equal to the leader's life value.
    let g = op();
    let mut st = State::new(g, 11, &DECKS).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::FirstPlayer));
    let chooser = st.prompt.as_ref().unwrap().player;
    st.apply(Choice::Seat { seat: chooser }).unwrap();
    let first = st.active;
    assert_eq!(first, chooser);
    assert_eq!(purpose(&st), Some(Purpose::Mulligan));
    assert_eq!(st.prompt.as_ref().unwrap().player, first, "the first player is asked first");
    assert_eq!(n(&st, first, HAND), 5);
    // The first player returns the hand: still five cards, a new hand.
    let before: Vec<Handle> = st.players[first].zones[HAND].iter().map(|c| c.handle).collect();
    say(&mut st, true);
    assert_eq!(st.prompt.as_ref().unwrap().player, 1 - first, "then the other player");
    assert_eq!(n(&st, first, HAND), 5);
    assert_ne!(before, st.players[first].zones[HAND].iter().map(|c| c.handle).collect::<Vec<_>>());
    say(&mut st, false);
    // Both leaders have 5 life; the decks are 50 cards, so 50 - 5 - 5 are left. The DON deck holds 10 cards.
    for p in 0..2 {
        assert_eq!(n(&st, p, LIFE), 5);
        assert_eq!(n(&st, p, DECK) + n(&st, p, HAND) + n(&st, p, LIFE), 50, "the deck is 50 cards in all (turn-1 draws included)");
        assert_eq!(n(&st, p, LEADER), 1);
    }
    assert_eq!(n(&st, first, DON_DECK) + n(&st, first, COST), 10);
}

#[test]
fn the_first_player_does_not_draw_and_gets_one_don_on_their_first_turn_and_nobody_attacks_on_their_first_turn() {
    // 6-3-1, 6-4-1, 6-5-6-1.
    let g = op();
    let mut st = start(&g, 5);
    let first = st.active;
    assert_eq!(st.phase_name(), "main");
    assert_eq!(n(&st, first, HAND), 5, "no draw on the first turn of the first player");
    assert_eq!(n(&st, first, COST), 1, "one DON on the first turn of the first player");
    assert!(!st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { .. })), "no battle on the first turn");
    // The second player: draws, gets two DON, and still cannot attack on their first turn.
    pass_until_main_of(&mut st, 1 - first);
    assert_eq!(n(&st, 1 - first, HAND), 6);
    assert_eq!(n(&st, 1 - first, COST), 2);
    assert!(!st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { .. })));
    // The first player's second turn: draws and gets two more DON; attacks are allowed from now on.
    pass_until_main_of(&mut st, first);
    assert_eq!(n(&st, first, HAND), 6);
    assert_eq!(n(&st, first, COST), 3);
}

#[test]
fn the_don_phase_places_one_card_when_one_is_left_and_none_when_the_don_deck_is_empty() {
    // 6-4-2, 6-4-3.
    let mut st = table();
    for _ in 0..1 {
        put(&mut st, 1, DON_DECK, "TC-DON");
    }
    pass_until_main_of(&mut st, 1);
    assert_eq!((n(&st, 1, COST), n(&st, 1, DON_DECK)), (1, 0), "only one card was left to place");
    pass_until_main_of(&mut st, 0);
    pass_until_main_of(&mut st, 1);
    assert_eq!(n(&st, 1, COST), 1, "an empty DON deck places nothing");
}

// ---------------------------------------------------------------------------------------------
// Giving DON (6-5-5), power from DON (6-5-5-2), return and refresh (6-2-3, 6-2-4, 6-5-5-4)

#[test]
fn giving_a_don_adds_1000_power_on_your_turn_only_and_only_active_don_can_be_given_to_leaders_and_characters() {
    let mut st = table();
    dons(&mut st, 0, 3);
    st.players[0].zones[COST][2].rested = true;
    let c = unit(&mut st, 0, "TC-R01");
    let stg = put(&mut st, 0, STAGE, "TC-S02");
    let attach_targets: Vec<Handle> = st
        .legal_choices()
        .iter()
        .filter_map(|c| if let Choice::Attach { target, .. } = c { Some(*target) } else { None })
        .collect();
    assert!(attach_targets.contains(&c) && attach_targets.contains(&leader(&st, 0)));
    assert!(!attach_targets.contains(&stg), "a Stage cannot be given DON");
    // Only the two active DON are offered, one choice per target (they are interchangeable).
    assert_eq!(attach_targets.len(), 2);
    let don = st.players[0].zones[COST][0].handle;
    st.apply(Choice::Attach { action: ATTACH, card: don, target: c }).unwrap();
    assert_eq!(power(&st, c), 3000);
    assert_eq!(n(&st, 0, COST), 2);
    // On the opponent's turn the card has the DON but not the power.
    pass_until_main_of(&mut st, 1);
    assert_eq!(inst(&st, c).attached.len(), 1);
    assert_eq!(power(&st, c), 2000, "the 1000 power counts only during your own turn");
}

#[test]
fn given_don_return_rested_at_refresh_and_everything_becomes_active() {
    // 6-2-3, 6-2-4.
    let mut st = table();
    dons(&mut st, 0, 4);
    let c = unit(&mut st, 0, "TC-R01");
    give(&mut st, 0, c, 2);
    st.players[0].zones[CHAR][0].rested = true;
    st.players[0].zones[COST][0].rested = true;
    pass_until_main_of(&mut st, 1);
    pass_until_main_of(&mut st, 0);
    assert_eq!(inst(&st, c).attached.len(), 0, "given DON came back");
    assert_eq!(ready_dons(&st, 0), 4);
    assert_eq!(rested_dons(&st, 0), 0);
    assert!(!inst(&st, c).rested, "rested cards were set active");
}

#[test]
fn a_card_that_leaves_the_field_returns_its_don_rested() {
    // 6-5-5-4: the DON go to the cost area, rested.
    let mut st = table();
    dons(&mut st, 0, 2);
    dons(&mut st, 1, 4);
    let c = unit(&mut st, 0, "TC-R01");
    give(&mut st, 0, c, 2);
    st.players[0].zones[CHAR][0].rested = true;
    let atk = unit(&mut st, 1, "TC-R04");
    pass_until_main_of(&mut st, 1);
    // seat 1 attacks the rested Dockhand (power 2000) with Twin Fang (5000); no blocks, no counters.
    attack_unit(&mut st, atk, c);
    pass_all(&mut st);
    assert_eq!(where_is(&st, c), Some((0, TRASH)));
    assert_eq!(st.players[0].zones[COST].iter().filter(|d| d.rested).count(), 2, "the two DON are back, rested");
}

// ---------------------------------------------------------------------------------------------
// Main phase: playing cards (6-5-3, 2-7-2..2-7-4, 3-7-4, 3-7-5, 10-1-1), the board limit (3-7-6, 3-8-5)

#[test]
fn playing_a_character_rests_don_equal_to_its_cost_and_it_cannot_attack_that_turn_unless_it_has_rush() {
    let mut st = table();
    dons(&mut st, 0, 5);
    let slow = hand(&mut st, 0, "TC-R01");
    let fast = hand(&mut st, 0, "TC-R03");
    let big = hand(&mut st, 0, "TC-R24");
    assert!(!can_play(&st, big), "cost 8 with 5 DON");
    play(&mut st, slow);
    assert_eq!(ready_dons(&st, 0), 4);
    assert_eq!(where_is(&st, slow), Some((0, CHAR)));
    assert!(!inst(&st, slow).rested, "3-7-5: enters active");
    assert!(!can_attack(&st, slow), "3-7-4: no attack in the turn it is played");
    play(&mut st, fast);
    assert_eq!(ready_dons(&st, 0), 2);
    assert!(can_attack(&st, fast), "10-1-1: Rush");
}

#[test]
fn a_rush_granted_by_a_don_condition_works_only_while_the_don_are_given() {
    // 8-3-2-3: [DON!! x2] is a condition on the DON given to the card.
    let mut st = table();
    dons(&mut st, 0, 6);
    let c = hand(&mut st, 0, "TC-R17");
    play(&mut st, c);
    assert!(!can_attack(&st, c));
    give(&mut st, 0, c, 1);
    assert!(!can_attack(&st, c), "one DON is not enough");
    give(&mut st, 0, c, 1);
    assert!(has_flag(&st, c, "rush") && can_attack(&st, c));
}

#[test]
fn an_event_costs_don_is_trashed_and_then_its_main_effect_resolves_and_counter_events_cannot_be_played_in_the_main_phase() {
    // 2-7-3, 6-5-3-1, 10-2-3, 10-2-4.
    let mut st = table();
    dons(&mut st, 0, 5);
    let victim = unit(&mut st, 1, "TC-R23");
    let ev = hand(&mut st, 0, "TC-E02");
    let brace = hand(&mut st, 0, "TC-E01");
    assert!(can_play(&st, ev) && !can_play(&st, brace), "a counter-step event cannot be played in the main phase");
    play(&mut st, ev);
    assert_eq!(ready_dons(&st, 0), 1);
    assert_eq!(where_is(&st, ev), Some((0, TRASH)));
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, victim);
    assert_eq!(where_is(&st, victim), Some((1, TRASH)), "K.O. puts the character in its owner's trash");
}

#[test]
fn a_sixth_character_makes_you_trash_one_of_your_characters_as_rule_processing_with_no_leave_effect() {
    // 3-7-6-1, 3-7-6-1-1.
    let leaver = r#"{"id":"TX-LEAVE","name":"Leaver","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],
        "effects":[{"trigger":"on-leave","actions":[{"block":"draw","count":1}]}],"text":"When it leaves play, draw."}"#;
    let g = with_cards(&[leaver]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 5);
    let units: Vec<Handle> = (0..5).map(|_| unit(&mut st, 0, "TX-LEAVE")).collect();
    let newcomer = hand(&mut st, 0, "TC-R01");
    let hand_before = n(&st, 0, HAND);
    play(&mut st, newcomer);
    assert_eq!(purpose(&st), Some(Purpose::Replace));
    assert_eq!(card_options(&st), units);
    choose(&mut st, units[2]);
    assert_eq!(where_is(&st, units[2]), Some((0, TRASH)));
    assert_eq!(where_is(&st, newcomer), Some((0, CHAR)));
    assert_eq!(n(&st, 0, HAND), hand_before - 1, "no 'leaves play' effect fired, so nothing was drawn");
    assert_eq!(n(&st, 0, CHAR), 5);
}

#[test]
fn a_second_stage_replaces_the_first_one_without_a_question() {
    // 3-8-5-1.
    let mut st = table();
    dons(&mut st, 0, 4);
    let old = put(&mut st, 0, STAGE, "TC-S02");
    let new = hand(&mut st, 0, "TC-S01");
    play(&mut st, new);
    assert!(st.prompt.is_none());
    assert_eq!(where_is(&st, old), Some((0, TRASH)));
    assert_eq!(where_is(&st, new), Some((0, STAGE)));
}

// ---------------------------------------------------------------------------------------------
// Attacks and battles (7-1), blockers (10-1-4), counters (7-1-3), damage (4-6, 7-1-4), keywords (10-1)

pub(crate) fn attack_leader(st: &mut State, attacker: Handle, defender_seat: usize) {
    let l = leader(st, defender_seat);
    attack_unit(st, attacker, l);
}

#[test]
fn an_attack_rests_the_attacker_and_may_only_target_the_leader_or_a_rested_character() {
    // 7-1, 7-1-1-1, 7-1-1-2.
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R23");
    let ready_def = unit(&mut st, 1, "TC-R01");
    let rested_def = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR][1].rested = true;
    assert!(can_attack_target(&st, a, leader(&st, 1)));
    assert!(can_attack_target(&st, a, rested_def));
    assert!(!can_attack_target(&st, a, ready_def), "an active character cannot be attacked");
    assert!(!st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { target: AttackTarget::Player { .. }, .. })), "there is no way to attack the player directly");
    attack_unit(&mut st, a, rested_def);
    assert!(inst(&st, a).rested);
    pass_all(&mut st);
}

#[test]
fn the_higher_power_wins_a_tie_goes_to_the_attacker_and_a_losing_attacker_is_not_destroyed() {
    // 7-1-4-1, 7-1-4-2.
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R01"); // 2000
    let tie = unit(&mut st, 1, "TC-R01");
    let strong = unit(&mut st, 1, "TC-R23"); // 6000
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    attack_unit(&mut st, a, tie);
    pass_all(&mut st);
    assert_eq!(where_is(&st, tie), Some((1, TRASH)), "2000 against 2000: the attacker wins");
    let b = unit(&mut st, 0, "TC-R01");
    attack_unit(&mut st, b, strong);
    pass_all(&mut st);
    assert_eq!(where_is(&st, strong), Some((1, CHAR)));
    assert_eq!(where_is(&st, b), Some((0, CHAR)), "a lost battle does nothing to the attacker");
}

#[test]
fn a_hit_on_the_leader_moves_the_top_life_card_to_the_hand_and_the_leader_is_never_destroyed() {
    // 4-6-2-1, 7-1-4-1-1.
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R23");
    let top = st.players[1].zones[LIFE][0].handle;
    attack_leader(&mut st, a, 1);
    pass_all(&mut st);
    // The taken-card question is always asked, whatever the card is (nothing is revealed by being asked).
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    say(&mut st, false);
    assert_eq!(n(&st, 1, LIFE), 4);
    assert_eq!(where_is(&st, top), Some((1, HAND)));
    assert_eq!(where_is(&st, leader(&st, 1)), Some((1, LEADER)));
}

#[test]
fn a_leader_hit_with_no_life_loses_the_game() {
    // 1-2-1-1-1, 7-1-4-1-1-1, 9-2-1-1.
    let mut st = table();
    st.players[1].zones[LIFE].clear();
    let a = unit(&mut st, 0, "TC-R23");
    attack_leader(&mut st, a, 1);
    pass_all(&mut st);
    let r = st.result().expect("the game is over");
    assert_eq!(r.winner, Some(0));
    assert_eq!(r.reason, EndReason::DamageOut);
}

#[test]
fn a_leader_survives_an_attack_with_less_power() {
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R01"); // 2000 against a 5000 leader
    attack_leader(&mut st, a, 1);
    pass_all(&mut st);
    assert_eq!(n(&st, 1, LIFE), 5);
    assert!(st.prompt.is_none());
}

#[test]
fn double_attack_at_two_life_takes_both_cards_and_asks_both_trigger_questions() {
    // 10-1-2, 4-6-2-2, 7-1-4-1-1-3.
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R04"); // Twin Fang
    attack_leader(&mut st, a, 1);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    say(&mut st, false);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    say(&mut st, false);
    assert_eq!(n(&st, 1, LIFE), 3, "two life cards left in one hit");
    assert!(st.result().is_none());
}

#[test]
fn double_attack_at_one_life_takes_one_card_asks_its_trigger_and_does_not_lose_then_a_later_hit_at_zero_loses() {
    // Owner ruling 2026-11-17 (open question 21): 10-1-2, 7-1-4-1-1-3, 1-2-1-1-1. With one Life card left only that card is
    // taken, its Trigger question is asked and resolved, the second point does nothing, and the defender does not lose.
    let mut st = table();
    st.players[1].zones[LIFE].clear();
    let ev = put(&mut st, 1, LIFE, "TC-E02");
    let a = unit(&mut st, 0, "TC-R04"); // Twin Fang
    attack_leader(&mut st, a, 1);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken), "the trigger question is asked");
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    assert!(st.result().is_none(), "no loss while the question is open");
    say(&mut st, false);
    assert_eq!(n(&st, 1, LIFE), 0);
    assert_eq!(where_is(&st, ev), Some((1, HAND)), "the one card was taken");
    assert!(st.result().is_none(), "the second point of damage is wasted and the defender survives");
    assert!(st.prompt.is_none());
    // A later successful attack on the Leader with 0 Life loses.
    let b = unit(&mut st, 0, "TC-R23");
    attack_leader(&mut st, b, 1);
    pass_all(&mut st);
    let r = st.result().expect("the hit on a leader with no life");
    assert_eq!((r.winner, r.reason.clone()), (Some(0), EndReason::DamageOut));
}

#[test]
fn banish_trashes_the_life_card_with_no_trigger() {
    // 10-1-3.
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R05");
    st.players[0].zones[CHAR][0].entered = 1;
    // a Reaper has 4000 power: give it two DON to beat the 5000 leader
    dons(&mut st, 0, 2);
    give(&mut st, 0, a, 2);
    let top = st.players[1].zones[LIFE][0].handle;
    attack_leader(&mut st, a, 1);
    pass_all(&mut st);
    assert!(st.prompt.is_none(), "no taken-card question for a banished card");
    assert_eq!(where_is(&st, top), Some((1, TRASH)));
    assert_eq!(n(&st, 1, LIFE), 4);
    assert_eq!(n(&st, 1, HAND), 0);
}

#[test]
fn a_blocker_rests_to_become_the_new_target_once_and_the_blocked_battle_is_fought_against_it() {
    // 10-1-4-1, 7-1-2-1, 7-1-2-2.
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R23"); // 6000
    let b1 = unit(&mut st, 1, "TC-R02"); // blocker 4000
    let b2 = unit(&mut st, 1, "TC-R02");
    attack_leader(&mut st, a, 1);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    assert!(options(&st).contains(&Opt::Redirect(b1)) && options(&st).contains(&Opt::Redirect(b2)));
    st.apply(Choice::Redirect { card: b1 }).unwrap();
    assert!(inst(&st, b1).rested);
    // One block per battle: the block step is over; the counter step comes next and offers no second block.
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(_))));
    pass_all(&mut st);
    assert_eq!(where_is(&st, b1), Some((1, TRASH)), "6000 beats the 4000 blocker");
    assert_eq!(n(&st, 1, LIFE), 5, "the leader was not hit");
    // A rested blocker cannot block.
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R23");
    let b = unit(&mut st, 1, "TC-R02");
    st.players[1].zones[CHAR][0].rested = true;
    attack_leader(&mut st, a, 1);
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(h) if *h == b)));
}

#[test]
fn an_unblockable_attacker_gives_the_defender_no_block_step() {
    // 10-1-7: Smoke Screen (Main) makes a Crew leader or character unblockable this turn.
    let mut st = table();
    dons(&mut st, 0, 3);
    let ev = hand(&mut st, 0, "TC-E03");
    let a = unit(&mut st, 0, "TC-R23"); // a Crew character
    let _b = unit(&mut st, 1, "TC-R02");
    play(&mut st, ev);
    choose(&mut st, a);
    assert!(has_flag(&st, a, "unblockable"));
    attack_leader(&mut st, a, 1);
    // the first question is the counter step: no redirect option exists in it, and the block step was skipped
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(_))));
    assert!(options(&st).iter().all(|o| matches!(o, Opt::Pass)), "only Pass: the hand has nothing to counter with");
}

#[test]
fn big_blockers_cannot_block_an_attacker_with_the_conditional_blocker_lock() {
    // Hexer: with two DON on it, when it attacks, big opposing blockers (5000 power or more) cannot block during this battle.
    let mut st = table();
    dons(&mut st, 0, 2);
    let a = unit(&mut st, 0, "TC-R07");
    give(&mut st, 0, a, 2);
    let big = unit(&mut st, 1, "TC-R20"); // blocker 7000
    let small = unit(&mut st, 1, "TC-R02"); // blocker 4000
    attack_leader(&mut st, a, 1);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert!(options(&st).contains(&Opt::Redirect(small)));
    assert!(!options(&st).contains(&Opt::Redirect(big)), "7000 power: locked out for this battle");
    pass_all(&mut st);
    // the lock ended with the battle
    assert!(!has_flag(&st, big, "cannot-block"));
}

#[test]
fn counter_cards_add_their_value_in_the_counter_step_and_counter_events_pay_their_cost() {
    // 7-1-3-1-1, 7-1-3-1-2, 2-10-1.
    let mut st = table();
    dons(&mut st, 1, 3);
    let a = unit(&mut st, 0, "TC-R23"); // 6000 against the 5000 leader
    let c1 = hand(&mut st, 1, "TC-R09"); // counter 2000
    let ev = hand(&mut st, 1, "TC-E01"); // counter event: +3000 for 1 DON
    attack_leader(&mut st, a, 1);
    // no blocker: the block step is not asked (nobody holds a card that could respond in it); the counter step is
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert!(options(&st).contains(&Opt::Counter(c1)) && options(&st).contains(&Opt::Card(ev)));
    // the event is played as a response (a Select of the card), paying 1 DON; it goes to the trash
    st.apply(Choice::Select { card: ev }).unwrap();
    assert_eq!(ready_dons(&st, 1), 2);
    assert_eq!(where_is(&st, ev), Some((1, TRASH)));
    // 6000 against 5000 + 3000: the leader holds, whatever the discard counter would add
    st.apply(Choice::Pass).unwrap();
    assert_eq!(n(&st, 1, LIFE), 5);
    assert_eq!(where_is(&st, c1), Some((1, HAND)));
    // The battle bonus is gone with the battle (7-1-5-3): a second attack meets a plain 5000 again and hits.
    let b = unit(&mut st, 0, "TC-R23");
    attack_leader(&mut st, b, 1);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
}

#[test]
fn a_discard_counter_character_raises_the_defence_by_its_counter_value() {
    // 7-1-3-1-1: a Character card with a counter value is trashed from the hand.
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R23"); // 6000
    let c1 = hand(&mut st, 1, "TC-R09"); // 2000
    attack_leader(&mut st, a, 1);
    st.apply(Choice::Counter { card: c1 }).unwrap();
    assert_eq!(where_is(&st, c1), Some((1, TRASH)));
    pass_all(&mut st);
    assert_eq!(n(&st, 1, LIFE), 5, "5000 + 2000 holds against 6000");
}

#[test]
fn a_counter_event_that_readies_a_don_does_so_after_its_power_bonus() {
    // Refocus: +2000 this battle, then set 1 DON active.
    let mut st = table();
    dons(&mut st, 1, 2);
    let a = unit(&mut st, 0, "TC-R23");
    let ev = hand(&mut st, 1, "TC-E04");
    attack_leader(&mut st, a, 1);
    st.apply(Choice::Select { card: ev }).unwrap();
    assert_eq!(ready_dons(&st, 1), 2, "paid 1, then one DON was set active again");
    pass_all(&mut st);
    assert_eq!(n(&st, 1, LIFE), 5);
}

// ---------------------------------------------------------------------------------------------
// Trigger effects of damaged life cards (4-6-3, 10-1-5, 8-6-2), deck-out (1-2-1-1-2), loops (11-1)

/// Put a card on top of seat `p`'s life pile and attack their leader with a 6000 power character; stop at the taken-card question.
fn hit_leader_with_top_life(st: &mut State, victim: usize, card: &str) -> Handle {
    let h = put(st, victim, LIFE, card);
    let last = st.players[victim].zones[LIFE].pop().unwrap();
    st.players[victim].zones[LIFE].insert(0, last);
    let a = unit(st, 1 - victim, "TC-R23");
    attack_leader(st, a, victim);
    pass_all(st);
    assert_eq!(purpose(st), Some(Purpose::Taken));
    h
}

#[test]
fn a_trigger_event_taken_as_damage_may_be_activated_instead_of_going_to_the_hand_and_is_then_trashed() {
    // 10-1-5-1, 10-1-5-3, 7-1-4-1-1-2: Strike Order's life-damage effect does its main effect.
    let mut st = table();
    let victim = unit(&mut st, 0, "TC-R04"); // seat 0's own character is the target of the K.O. choice below
    let target = unit(&mut st, 0, "TC-R01");
    let _ = victim;
    let ev = hit_leader_with_top_life(&mut st, 1, "TC-E02");
    // seat 1 owns the trigger; their opponent (seat 0) has the characters. They say yes and K.O. the 2000 character.
    say(&mut st, true);
    assert_eq!(where_is(&st, ev), Some((1, 9)), "the card is revealed in the resolving zone while its effect resolves");
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    choose(&mut st, target);
    assert_eq!(where_is(&st, ev), Some((1, TRASH)));
    assert_eq!(where_is(&st, target), Some((0, TRASH)));
    assert_eq!(n(&st, 1, HAND), 0, "it did not go to the hand");
    assert_eq!(n(&st, 1, LIFE), 5, "six life cards were set up, one was taken");
}

#[test]
fn declining_a_trigger_adds_the_card_to_the_hand_without_revealing_it() {
    // 10-1-5-2.
    let mut st = table();
    let ev = hit_leader_with_top_life(&mut st, 1, "TC-E02");
    say(&mut st, false);
    assert_eq!(where_is(&st, ev), Some((1, HAND)));
}

#[test]
fn a_character_with_a_play_trigger_enters_the_field_for_free() {
    // Snare's life-damage effect: it is played from the life area.
    let mut st = table();
    let h = hit_leader_with_top_life(&mut st, 1, "TC-R08");
    say(&mut st, true);
    // its own enter-play K.O. effect runs, with nothing to hit it does not ask
    assert_eq!(where_is(&st, h), Some((1, CHAR)));
    assert_eq!(ready_dons(&st, 1), 0, "no DON were paid");
}

#[test]
fn a_counter_event_with_a_trigger_effect_does_its_trigger_when_taken_as_damage() {
    // Brace: +3000 in the counter step; as a damaged life card it gives +1000 for the turn.
    let mut st = table();
    let mate = unit(&mut st, 1, "TC-R01");
    let _ev = hit_leader_with_top_life(&mut st, 1, "TC-E01");
    say(&mut st, true);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, mate);
    assert_eq!(power(&st, mate), 3000);
}

#[test]
fn a_player_with_no_cards_left_in_the_deck_loses_at_the_next_rule_processing_after_drawing_the_last_one() {
    // 1-2-1-1-2, 1-2-2, 9-2-1-2: the loss comes when the deck is empty, i.e. in the draw phase that takes the last card, not before.
    let mut st = table();
    st.players[1].zones[DECK].truncate(1);
    // seat 0 finishes its turn: seat 1 still holds a card in the deck, so nothing has happened
    while st.active == 0 {
        assert!(st.result().is_none(), "no loss while the deck still holds a card");
        end_phase(&mut st);
    }
    assert_eq!(st.active, 1);
    let r = st.result().expect("the game ended as soon as seat 1 took the last card");
    assert_eq!((r.winner, r.reason.clone()), (Some(0), EndReason::DeckOut));
    assert_eq!(n(&st, 1, DECK), 0);
    assert_eq!(n(&st, 1, HAND), 1, "the last card was drawn first");
    assert_ne!(st.phase_name(), "main", "it never got to play");
    // a deck with two cards left survives its next draw
    let mut st = table();
    st.players[1].zones[DECK].truncate(2);
    pass_until_main_of(&mut st, 1);
    assert!(st.result().is_none());
    assert_eq!(n(&st, 1, DECK), 1);
}

#[test]
fn effects_that_trigger_each_other_forever_end_the_game_in_a_draw() {
    // 11-1-1-1: nobody can stop the loop, so the game is a draw.
    let phoenix = r#"{"id":"TX-LOOP","name":"Loop","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],
        "effects":[{"trigger":"on-play","actions":[{"block":"remove","filter":{"side":"self","zone":"character","names":{"any":["Loop"]}},"chooser":"all"}]},
                   {"trigger":"on-destroyed","actions":[{"block":"play","source":"self"}]}],"text":"Loops."}"#;
    let g = with_cards(&[phoenix]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let h = hand(&mut st, 0, "TX-LOOP");
    play(&mut st, h);
    let r = st.result().expect("the loop ended the game");
    assert_eq!(r.winner, None);
    assert_eq!(r.reason, EndReason::Loop);
}

// ---------------------------------------------------------------------------------------------
// Rule areas that needed new generic engine features (see docs/RULESET_OP.md)

fn drive_until_prompt(st: &mut State) {
    for _ in 0..80 {
        if st.prompt.is_some() || st.result().is_some() {
            return;
        }
        end_phase(st);
    }
    panic!("no question came up");
}

#[test]
fn start_of_turn_effects_resolve_before_the_refresh_step_returns_the_don() {
    // 6-2-2 comes before 6-2-3 and 6-2-4: a tired DON can still be given at the start of the turn, and then comes back with the others.
    let mut st = table();
    let bearer = unit(&mut st, 0, "TC-R13");
    dons(&mut st, 0, 3);
    st.players[0].zones[COST].iter_mut().for_each(|c| c.rested = true);
    pass_until_main_of(&mut st, 1);
    end_phase(&mut st);
    drive_until_prompt(&mut st);
    assert_eq!(st.phase_name(), "start", "the effect is waiting before the refresh phase");
    assert_eq!(st.active, 0);
    assert_eq!(rested_dons(&st, 0), 3, "nothing has been refreshed yet");
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, bearer);
    // the rest of the turn start follows at once: the given DON returns and every DON is active (the question could only
    // be asked because tired DON still existed, i.e. before the refresh step)
    assert_eq!(st.phase_name(), "main");
    assert_eq!(ready_dons(&st, 0), 3);
    assert_eq!(inst(&st, bearer).attached.len(), 0);
}

#[test]
fn a_leader_ability_gives_a_tired_don_once_per_turn_and_an_on_play_effect_gives_up_to_two_to_one_card() {
    // A once-per-turn main-phase ability (6-5-4, 10-2-13), give by effect (8-4-4-1).
    let mut st = table();
    dons(&mut st, 0, 4);
    st.players[0].zones[COST][0].rested = true;
    st.players[0].zones[COST][1].rested = true;
    let l = leader(&st, 0);
    st.apply(Choice::Activate { card: l, effect: 0 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, l);
    assert_eq!(inst(&st, l).attached.len(), 1);
    assert_eq!(rested_dons(&st, 0), 1, "the DON given came from the tired ones");
    assert!(!st.legal_choices().contains(&Choice::Activate { card: l, effect: 0 }), "once per turn");
    // Quartermaster: on play, up to 2 tired DON to the leader or one character.
    st.players[0].zones[COST].iter_mut().for_each(|c| c.rested = true);
    let q = hand(&mut st, 0, "TC-R09");
    st.players[0].zones[COST].iter_mut().take(2).for_each(|c| c.rested = false);
    play(&mut st, q);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, q);
    assert_eq!(inst(&st, q).attached.len(), 2);
}

#[test]
fn another_card_means_the_source_is_not_among_the_choices() {
    // Rallying Drummer (with a DON on it, on attack): the +1000 goes to a different leader or character, never to the attacker itself.
    let mut st = table();
    dons(&mut st, 0, 1);
    let d = unit(&mut st, 0, "TC-R06");
    let mate = unit(&mut st, 0, "TC-R01");
    give(&mut st, 0, d, 1);
    attack_leader(&mut st, d, 1);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let c = card_options(&st);
    assert!(c.contains(&mate) && c.contains(&leader(&st, 0)) && !c.contains(&d));
    choose(&mut st, mate);
    assert_eq!(power(&st, mate), 3000);
}

#[test]
fn name_and_type_contain_filters_and_several_attributes_are_filter_data() {
    // 2-1-2-1, 2-4-3-1, 2-5-3, 2-5-4.
    let fan = r#"{"id":"TX-FAN","name":"Fan","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],
        "continuous":[
          {"filter":{"side":"self","zone":"character","name_contains":["FANG"]},"stat":"power","amount":1000},
          {"filter":{"side":"self","zone":"character","trait_contains":["rew"]},"stat":"power","amount":200},
          {"filter":{"side":"self","zone":"leader","attributes":{"all":["strike","special"]}},"stat":"power","amount":300},
          {"filter":{"side":"self","zone":"leader","attributes":{"all":["slash","strike"]}},"stat":"power","amount":7}],"text":"test"}"#;
    let g = with_cards(&[fan]);
    let mut st = table_in(&g);
    let fang = unit(&mut st, 1, "TC-R04"); // name contains "Fang" (case ignored), no types
    let crew = unit(&mut st, 1, "TC-R01"); // type "Crew"
    let _fan = unit(&mut st, 1, "TX-FAN");
    assert_eq!(power(&st, fang), 6000);
    assert_eq!(power(&st, crew), 2200);
    // the leader of seat 1 has the attributes strike and special; it has no slash
    assert_eq!(power(&st, leader(&st, 1)), 5300);
}

#[test]
fn an_opponents_attack_trigger_resolves_after_the_attackers_own_attack_effects() {
    // 10-2-16, 7-1-1-3, 8-6-1: the turn player's effects first.
    let mut st = table();
    dons(&mut st, 0, 1);
    let d = unit(&mut st, 0, "TC-R06");
    give(&mut st, 0, d, 1);
    let _watcher = unit(&mut st, 1, "TC-R12");
    let before = n(&st, 1, HAND);
    attack_leader(&mut st, d, 1);
    assert_eq!(purpose(&st), Some(Purpose::Pick), "the attacker's own on-attack effect asks first");
    assert_eq!(n(&st, 1, HAND), before, "the opponent's effect has not resolved yet");
    st.apply(Choice::Answer { yes: false }).unwrap();
    assert_eq!(n(&st, 1, HAND), before + 1, "then the defender's reaction to the attack drew a card");
}

#[test]
fn when_both_players_have_triggers_the_turn_player_resolves_theirs_first() {
    // 8-6-1, 6-6-1-1-2.
    let eot = r#"{"id":"TX-EOT","name":"Eot","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],
        "effects":[{"trigger":"end-of-turn","actions":[{"block":"bonus","stat":"power","amount":1000,"target":"chosen","filter":{"side":"self","zones":["character","leader"]},"chooser":"self","pick":{"min":0,"max":1}}]},
                   {"trigger":"end-of-opponent-turn","actions":[{"block":"bonus","stat":"power","amount":1000,"target":"chosen","filter":{"side":"self","zones":["character","leader"]},"chooser":"self","pick":{"min":0,"max":1}}]}],"text":"test"}"#;
    let g = with_cards(&[eot]);
    let mut st = table_in(&g);
    unit(&mut st, 0, "TX-EOT");
    unit(&mut st, 1, "TX-EOT");
    end_phase(&mut st); // the main phase is over; the end phase and the end-of-turn effects follow
    drive_until_prompt(&mut st);
    assert_eq!(st.prompt.as_ref().unwrap().player, 0, "the turn player's end-of-own-turn effect first");
    assert_eq!(purpose(&st), Some(Purpose::Pick), "an up-to-one pick: it is stopped with a no");
    st.apply(Choice::Answer { yes: false }).unwrap();
    drive_until_prompt(&mut st);
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    // The ruleset's other value keeps the older order: the group queued last (the opponent's) resolves first.
    let g2 = {
        let mut files = op_files();
        files.push(("cards/test/TX-EOT.json".into(), eot.into()));
        let f = files.iter_mut().find(|(p, _)| p == "ruleset/ruleset.json").unwrap();
        f.1 = f.1.replace("\"trigger_priority\": \"turn-player-first\"", "\"trigger_priority\": \"fixed\"");
        Arc::new(Game::load(&files).unwrap())
    };
    let mut st = table_in(&g2);
    unit(&mut st, 0, "TX-EOT");
    unit(&mut st, 1, "TX-EOT");
    end_phase(&mut st);
    drive_until_prompt(&mut st);
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
}

#[test]
fn a_battle_ends_with_no_result_when_the_attacker_leaves_play_during_the_attack_step() {
    // 7-1-1-4: no block step, no counter step, no damage.
    let fickle = r#"{"id":"TX-FICKLE","name":"Fickle","kind":"character","stats":{"cost":1,"power":9000},"colors":["red"],
        "effects":[{"trigger":"on-attack","actions":[{"block":"remove","filter":{"side":"self","zone":"character","names":{"any":["Fickle"]}},"chooser":"all"}]}],"text":"test"}"#;
    let g = with_cards(&[fickle]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-FICKLE");
    attack_leader(&mut st, a, 1);
    assert!(st.prompt.is_none(), "nobody is asked to block or counter an attack that no longer exists");
    assert_eq!(where_is(&st, a), Some((0, TRASH)));
    assert_eq!(n(&st, 1, LIFE), 5);
}

#[test]
fn a_character_that_cannot_be_ko_d_by_effects_can_be_selected_and_still_loses_battles() {
    let mut st = table();
    dons(&mut st, 0, 4);
    let iron = unit(&mut st, 1, "TC-R10");
    let other = unit(&mut st, 1, "TC-R23");
    let ev = hand(&mut st, 0, "TC-E02");
    play(&mut st, ev);
    assert_eq!(card_options(&st), vec![iron, other]);
    choose(&mut st, iron);
    assert_eq!(where_is(&st, iron), Some((1, CHAR)));
    // a battle still K.O.s it
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    let a = unit(&mut st, 0, "TC-R23");
    attack_unit(&mut st, a, iron);
    pass_all(&mut st);
    assert_eq!(where_is(&st, iron), Some((1, TRASH)));
}

#[test]
fn after_fighting_an_opposing_character_a_fighter_stands_up_once_per_turn_but_not_after_hitting_a_leader() {
    // Second Wind Fighter: with a DON on it, once in your turn, after it fought an opposing character it stands up again (end of battle, 7-1-5-2).
    let mut st = table();
    dons(&mut st, 0, 1);
    let h = unit(&mut st, 0, "TC-R11");
    give(&mut st, 0, h, 1);
    let v1 = unit(&mut st, 1, "TC-R01");
    let v2 = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    attack_unit(&mut st, h, v1);
    pass_all(&mut st);
    assert!(!inst(&st, h).rested, "set active at the end of the battle");
    attack_unit(&mut st, h, v2);
    pass_all(&mut st);
    assert!(inst(&st, h).rested, "the second time in a turn it does not");
    // against a leader it never triggers
    let mut st = table();
    dons(&mut st, 0, 1);
    let h = unit(&mut st, 0, "TC-R11");
    give(&mut st, 0, h, 1);
    attack_leader(&mut st, h, 1);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken), "the leader was hit");
    say(&mut st, false);
    assert!(inst(&st, h).rested, "it stays tired after hitting a leader");
}

#[test]
fn a_stage_is_a_unit_for_its_ability_and_the_refresh_but_never_attacks_or_takes_don() {
    // 3-8, 2-2-6, 6-2-4: Banner Hall (tire this stage in the main phase: +1000 power to a Crew leader or character).
    let mut st = table();
    let stg = put(&mut st, 0, STAGE, "TC-S01");
    let l = leader(&st, 0);
    assert!(!can_attack(&st, stg));
    st.apply(Choice::Activate { card: stg, effect: 0 }).unwrap();
    assert!(inst(&st, stg).rested, "tired as its cost");
    choose(&mut st, l);
    assert_eq!(power(&st, l), 6000);
    assert!(!st.legal_choices().contains(&Choice::Activate { card: stg, effect: 0 }), "a tired stage cannot pay again");
    pass_until_main_of(&mut st, 1);
    pass_until_main_of(&mut st, 0);
    assert!(!inst(&st, stg).rested, "set active in the refresh phase");
    // it cannot be attacked either, even while tired, though a tired character can
    let a = unit(&mut st, 1, "TC-R23");
    let tired_char = unit(&mut st, 0, "TC-R01");
    st.players[0].zones[CHAR][0].rested = true;
    st.players[0].zones[STAGE][0].rested = true;
    pass_until_main_of(&mut st, 1);
    st.players[0].zones[STAGE][0].rested = true;
    assert!(can_attack(&st, a), "the attacker can attack");
    assert!(can_attack_target(&st, a, tired_char), "a tired character is a legal target");
    assert!(can_attack_target(&st, a, leader(&st, 0)));
    assert!(!can_attack_target(&st, a, stg), "a tired Stage is not a legal target");
    assert!(!st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { target: AttackTarget::Unit { card }, .. } if *card == stg)));
}

#[test]
fn a_continuous_effect_can_depend_on_the_card_being_tired_and_on_whose_turn_it_is() {
    // Standard Bearer: with a DON on it, in its owner's turn, while tired, your Wanderer leaders and characters get +1000.
    let mut st = table();
    dons(&mut st, 0, 1);
    let sb = unit(&mut st, 0, "TC-R16");
    give(&mut st, 0, sb, 1);
    let l = leader(&st, 0); // TC-L01 is a Wanderer
    assert_eq!(power(&st, l), 5000, "the Bearer is active");
    st.players[0].zones[CHAR][0].rested = true;
    assert_eq!(power(&st, l), 6000);
    assert_eq!(power(&st, sb), 7000, "it applies to itself too (5000 + 1000 DON + 1000)");
    pass_until_main_of(&mut st, 1);
    assert_eq!(power(&st, l), 5000, "not on the opponent's turn");
}

#[test]
fn an_attack_effect_can_rest_an_opponents_don_and_a_leader_can_set_itself_active_for_a_cost() {
    let mut st = table();
    dons(&mut st, 0, 1);
    dons(&mut st, 1, 3);
    let w = unit(&mut st, 0, "TC-R19");
    give(&mut st, 0, w, 1);
    attack_leader(&mut st, w, 1);
    pass_all(&mut st);
    assert_eq!(rested_dons(&st, 1), 1, "Tide Warden rested one of the opponent's DON");
    // Admiral Vale: rest 3 DON and trash a card: set this leader active.
    let mut st = table();
    st.active = 1;
    dons(&mut st, 1, 3);
    let c = hand(&mut st, 1, "TC-R01");
    let l = leader(&st, 1);
    st.players[1].zones[LEADER][0].rested = true;
    st.apply(Choice::Activate { card: l, effect: 0 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::CostDiscard));
    choose(&mut st, c);
    assert!(!inst(&st, l).rested);
    assert_eq!(ready_dons(&st, 1), 0);
    assert_eq!(where_is(&st, c), Some((1, TRASH)));
}

#[test]
fn an_end_of_turn_effect_with_a_don_condition_sets_the_card_active_before_the_next_turn() {
    // Dusk Sentry: with a DON on it, it stands up again when its owner's turn ends.
    let mut st = table();
    dons(&mut st, 0, 1);
    let g = unit(&mut st, 0, "TC-R20");
    give(&mut st, 0, g, 1);
    st.players[0].zones[CHAR][0].rested = true;
    pass_until_main_of(&mut st, 1);
    assert!(!inst(&st, g).rested, "with a DON on it, it stood up at the end of its owner's turn");
    // without a DON on it, the same card stays tired through the end of the turn (it is only set active by the next refresh)
    let mut st = table();
    let g2 = unit(&mut st, 0, "TC-R20");
    st.players[0].zones[CHAR][0].rested = true;
    pass_until_main_of(&mut st, 1);
    assert!(inst(&st, g2).rested, "no DON, no effect: still tired when the opponent's turn begins");
}

#[test]
fn a_card_an_effect_adds_from_the_deck_to_the_hand_is_revealed() {
    // 11-2-1: moving a card between two secret areas reveals it. Sage: look at 5, take a Wanderer, bottom the rest in any order.
    let mut st = table();
    dons(&mut st, 0, 2);
    let sage = unit(&mut st, 0, "TC-R14");
    let top: Vec<Handle> = (0..5).map(|k| {
        st.players[0].zones[DECK][k] = CardInst::new(st.game.0.card_index[if k == 2 { "TC-R22" } else { "TC-R01" }], st.players[0].zones[DECK][k].handle);
        st.players[0].zones[DECK][k].handle
    }).collect();
    st.apply(Choice::Activate { card: sage, effect: 0 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::TakeTop));
    assert_eq!(card_options(&st), vec![top[2]], "only the Wanderer may be taken");
    choose(&mut st, top[2]);
    let c = inst(&st, top[2]);
    assert!(c.face_up, "the card lies face up in the hand: the opponent saw it");
    // the opponent's own view shows it, and a card that was only drawn is not shown
    let v = st.view(1);
    let hand_view = &v.players[0].zones[HAND];
    assert!(hand_view.cards.is_none());
    assert_eq!(hand_view.face_up.len(), 1);
    assert_eq!(hand_view.face_up[0].card.id, "TC-R22");
    // the other four go to the bottom in an order the player chooses; the taken card is still shown while the effect runs
    while purpose(&st) == Some(Purpose::BottomOrder) {
        assert!(inst(&st, top[2]).face_up);
        let o = card_options(&st)[0];
        choose(&mut st, o);
    }
    assert!(st.prompt.is_none());
    // 11-2-2: once the effect has finished the card is hidden again
    assert!(!inst(&st, top[2]).face_up);
    assert!(st.view(1).players[0].zones[HAND].face_up.is_empty());
}

#[test]
fn a_life_card_can_be_added_face_up_and_stays_known_to_both_players() {
    // 3-10-2-1: an effect may add a card to the Life area face up; it is treated as being in an open area.
    let beacon = r#"{"id":"TX-BEACON","name":"Beacon","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],
        "effects":[{"trigger":"on-play","actions":[{"block":"add-to-damage","from":"deck","count":1,"face_up":true}]}],"text":"test"}"#;
    let g = with_cards(&[beacon]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let b = hand(&mut st, 0, "TX-BEACON");
    play(&mut st, b);
    assert_eq!(n(&st, 0, LIFE), 6);
    assert!(st.players[0].zones[LIFE][0].face_up);
    let v = st.view(1);
    assert_eq!(v.players[0].zones[LIFE].face_up.len(), 1, "the opponent sees it");
    assert!(v.players[1].zones[LIFE].face_up.is_empty());
    // damage takes it from the top: it goes to the hand face down
    let top = st.players[0].zones[LIFE][0].handle;
    let a = unit(&mut st, 1, "TC-R23");
    st.active = 1;
    attack_leader(&mut st, a, 0);
    pass_all(&mut st);
    say(&mut st, false);
    assert_eq!(where_is(&st, top), Some((0, HAND)));
    assert!(!inst(&st, top).face_up);
}

#[test]
fn face_up_life_cards_are_marked_for_both_players_and_face_down_ones_stay_hidden() {
    let beacon = r#"{"id":"TX-BEACON","name":"Beacon","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],
        "effects":[{"trigger":"on-play","actions":[{"block":"add-to-damage","from":"deck","count":1,"face_up":true}]}],"text":"test"}"#;
    let g = with_cards(&[beacon]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let b = hand(&mut st, 0, "TX-BEACON");
    play(&mut st, b);
    let up = st.players[0].zones[LIFE][0].handle;
    assert!(st.players[0].zones[LIFE][0].face_up);
    for viewer in 0..2 {
        let v = st.view(viewer);
        let z = &v.players[0].zones[LIFE];
        assert!(z.cards.is_none(), "the Life area is hidden from seat {viewer}, face-up card aside");
        assert_eq!(z.count, 6);
        assert_eq!(z.face_up.len(), 1);
        assert_eq!((z.face_up[0].pos, z.face_up[0].card.handle), (0, up));
        assert!(z.face_up[0].card.face_up, "the card says it lies face up");
        assert!(z.face_up[0].card.effective.is_empty(), "no stats are given for a card of the Life area");
        // the five face-down cards are not named: no handle, no id
        let text = serde_json::to_string(z).unwrap();
        assert_eq!(text.matches("\"handle\"").count(), 1, "{text}");
        assert_eq!(text.matches("\"face_up\":true").count(), 1, "{text}");
        for c in st.players[0].zones[LIFE].iter().skip(1) {
            assert!(!text.contains(&format!("\"handle\":{}", c.handle.0)));
        }
        // the other seat's face-down Life is untouched
        assert!(v.players[1].zones[LIFE].face_up.is_empty());
        // the observation carries the marked card
        assert!(st.observe(viewer).view.players[0].zones[LIFE].face_up[0].card.face_up);
    }
}

#[test]
fn a_face_up_card_of_the_hand_is_marked_and_only_the_owner_reads_its_current_stats() {
    // Sage looks at 5 cards and takes a Wanderer: it lies face up in the hand while the effect runs.
    let mut st = table();
    dons(&mut st, 0, 2);
    let sage = unit(&mut st, 0, "TC-R14");
    let top: Vec<Handle> = (0..5).map(|k| {
        st.players[0].zones[DECK][k] = CardInst::new(st.game.0.card_index[if k == 2 { "TC-R22" } else { "TC-R01" }], st.players[0].zones[DECK][k].handle);
        st.players[0].zones[DECK][k].handle
    }).collect();
    let quiet = hand(&mut st, 0, "TC-R01");
    st.apply(Choice::Activate { card: sage, effect: 0 }).unwrap();
    choose(&mut st, top[2]);
    assert!(inst(&st, top[2]).face_up);
    // the owner reads the whole hand, with the face-up card marked and current stats on every card
    let own = st.view(0);
    let cards = own.players[0].zones[HAND].cards.as_ref().unwrap();
    assert_eq!(cards.iter().filter(|c| c.face_up).map(|c| c.handle).collect::<Vec<_>>(), vec![top[2]]);
    assert!(cards.iter().all(|c| !c.effective.is_empty()));
    assert!(!cards.iter().find(|c| c.handle == quiet).unwrap().face_up);
    // the opponent sees the face-up card, marked, and nothing else of the hand, and no current stats
    let other = st.view(1);
    let z = &other.players[0].zones[HAND];
    assert!(z.cards.is_none());
    assert_eq!(z.face_up.len(), 1);
    assert!(z.face_up[0].card.face_up && z.face_up[0].card.handle == top[2] && z.face_up[0].card.effective.is_empty());
    let text = serde_json::to_string(z).unwrap();
    assert!(!text.contains(&format!("\"handle\":{}", quiet.0)));
    // (sampling of face-up cards is checked in `sampling_keeps_face_up_cards_of_the_hand_and_the_life_area_face_up`)
}

#[test]
fn sampling_keeps_face_up_cards_of_the_hand_and_the_life_area_face_up() {
    // a real game (so the cards match the decks), with some cards turned face up the way revealing effects leave them
    let g = op();
    let mut st = start(&g, 8);
    let (own_hand, own_life, other_life) = (st.players[0].zones[HAND][0].handle, st.players[0].zones[LIFE][1].handle, st.players[1].zones[LIFE][2].handle);
    st.players[0].zones[HAND][0].face_up = true;
    st.players[0].zones[LIFE][1].face_up = true;
    st.players[1].zones[LIFE][2].face_up = true;
    for viewer in 0..2 {
        let obs = st.observe(viewer);
        let s = obs.sample(g.clone(), 11).unwrap();
        assert_eq!(s.observe(viewer), obs, "viewer {viewer}");
        for (h, seat, zone) in [(own_hand, 0, HAND), (own_life, 0, LIFE), (other_life, 1, LIFE)] {
            let (o, zi, i) = s.locate(h).unwrap();
            assert_eq!((o, zi), (seat, zone));
            assert!(s.players[o].zones[zi][i].face_up, "viewer {viewer}: the face-up card of seat {seat} stays face up");
        }
        let up = |seat: usize, zone: usize| s.players[seat].zones[zone].iter().filter(|c| c.face_up).count();
        assert_eq!((up(0, HAND), up(0, LIFE), up(1, LIFE), up(1, HAND)), (1, 1, 1, 0), "no other card turns face up");
    }
}

// ---------------------------------------------------------------------------------------------
// Bad data in the new fields is refused with the file and field named

fn load_err(files: Vec<(String, String)>) -> String {
    match Game::load(&files) {
        Ok(_) => panic!("the pack should have been refused"),
        Err(e) => e.to_string(),
    }
}

fn edit_ruleset(f: impl FnOnce(&mut serde_json::Value)) -> Vec<(String, String)> {
    let mut files = op_files();
    let file = files.iter_mut().find(|(p, _)| p == "ruleset/ruleset.json").unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&file.1).unwrap();
    f(&mut v);
    file.1 = serde_json::to_string(&v).unwrap();
    files
}

fn edit_card(id: &str, f: impl FnOnce(&mut serde_json::Value)) -> Vec<(String, String)> {
    let mut files = op_files();
    let path = format!("cards/test/{id}.json");
    let file = files.iter_mut().find(|(p, _)| *p == path).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&file.1).unwrap();
    f(&mut v);
    file.1 = serde_json::to_string(&v).unwrap();
    files
}

#[test]
fn new_ruleset_fields_report_errors_with_file_and_field() {
    let e = load_err(edit_ruleset(|v| v["trigger_priority"] = "sideways".into()));
    assert!(e.contains("ruleset") && e.contains("trigger_priority"), "{e}");
    let e = load_err(edit_ruleset(|v| v["roles"]["stage"] = "hand".into()));
    assert!(e.contains("roles.support_zone"), "{e}");
    let e = load_err(edit_ruleset(|v| v["zones"][6]["visibility"] = "hidden".into()));
    assert!(e.contains("roles.support_zone"), "{e}");
    let e = load_err(edit_ruleset(|v| v["replace_zones"] = serde_json::json!(["hand"])));
    assert!(e.contains("replace_zones[0]"), "{e}");
    let e = load_err(edit_ruleset(|v| {
        v.as_object_mut().unwrap().remove("replace_on_play");
        v["replace_silent"] = true.into();
    }));
    assert!(e.contains("replace"), "{e}");
    let mut files = op_files();
    let f = files.iter_mut().find(|(p, _)| p == "formats/cr-1.2.1.json").unwrap();
    f.1 = f.1.replace("4709b632", "zz09b632");
    let e = load_err(files);
    assert!(e.contains("rules_sha256"), "{e}");
}

#[test]
fn new_card_fields_report_errors_with_file_and_field() {
    // `other_than_source` only makes sense where an effect has a source card
    let e = load_err(edit_card("TC-R11", |v| v["effects"][0]["when"] = serde_json::json!({"other_than_source": true})));
    assert!(e.contains("TC-R11") && e.contains("other_than_source"), "{e}");
    let e = load_err(edit_card("TC-R06", |v| v["effects"][0]["trigger"] = "on-attack-by-nobody".into()));
    assert!(e.contains("TC-R06") && e.contains("on-opponent-attack"), "{e}");
    // a give may pick several units, but not more than a pick allows
    let e = load_err(edit_card("TC-L01", |v| v["effects"][0]["actions"][0]["pick"]["max"] = 61.into()));
    assert!(e.contains("TC-L01") && e.contains("pick"), "{e}");
    let e = load_err(edit_card("TC-L02", |v| v["effects"][0]["actions"][0] = serde_json::json!({"block": "ready", "target": "other"})));
    assert!(e.contains("TC-L02") && e.contains("target"), "{e}");
    let e = load_err(edit_card("TC-R11", |v| v["effects"][0]["trigger"] = "on-play".into()));
    assert!(e.contains("TC-R11") && e.contains("when"), "{e}");
    let e = load_err(edit_card("TC-R19", |v| v["effects"][0]["actions"][0]["count"] = 0.into()));
    assert!(e.contains("TC-R19") && e.contains("count"), "{e}");
    // a card may name a window only for on-response
    let e = load_err(edit_card("TC-R08", |v| v["effects"][1]["cost"] = serde_json::json!({"return_resources": 0})));
    assert!(e.contains("TC-R08") && e.contains("return_resources"), "{e}");
}


// =========================================================================================
// Random play on the test pack: finish, legal moves, hidden information, replay, save and load, sampling

fn random_games_in(g: Arc<Game>, seeds: std::ops::Range<u64>, mut f: impl FnMut(&State, Option<Choice>)) {
    for seed in seeds {
        let decks = if seed % 2 == 0 { DECKS } else { [DECKS[1], DECKS[0]] };
        let mut st = State::new(g.clone(), seed, &decks).unwrap();
        let mut rng = crate::Rng::new(seed.wrapping_mul(77) + 3);
        let mut steps = 0;
        loop {
            if st.is_over() {
                f(&st, None);
                break;
            }
            let legal = st.legal_choices();
            assert!(!legal.is_empty(), "seed {seed}: no legal choice in a game that is not over");
            let c = legal[rng.below(legal.len() as u64) as usize];
            f(&st, Some(c));
            st.apply(c).unwrap();
            steps += 1;
            assert!(steps < 20000, "seed {seed}: game did not finish");
        }
    }
}

fn random_games(seeds: std::ops::Range<u64>, f: impl FnMut(&State, Option<Choice>)) {
    random_games_in(op(), seeds, f)
}

#[test]
fn random_one_piece_games_finish_and_every_legal_choice_can_be_applied() {
    let mut rng = crate::Rng::new(1);
    let mut ended = std::collections::BTreeMap::new();
    random_games(0..30, |st, _| {
        if let Some(r) = st.result() {
            *ended.entry(format!("{:?}", r.reason)).or_insert(0usize) += 1;
            return;
        }
        let legal = st.legal_choices();
        let dm = st.decision_maker().unwrap();
        assert_eq!(st.view(dm).legal_choices, legal);
        assert!(st.view(1 - dm).legal_choices.is_empty());
        let c = legal[rng.below(legal.len() as u64) as usize];
        let mut copy = st.clone();
        copy.apply(c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    });
    let finished: usize = ended.values().sum();
    assert_eq!(finished, 30, "{ended:?}");
}

#[test]
fn random_one_piece_games_replay_exactly_and_saves_load_at_every_step() {
    let g = op();
    for seed in 0..6u64 {
        let mut last = None;
        random_games_in(g.clone(), seed..seed + 1, |st, c| {
            let text = st.save_string();
            let mut loaded = State::load_save_str(g.clone(), &text).unwrap_or_else(|e| panic!("seed {seed} turn {} phase {}: {e}", st.turn(), st.phase_name()));
            assert_eq!(loaded.state_hash(), st.state_hash());
            assert_eq!(loaded.legal_choices(), st.legal_choices());
            assert_eq!(loaded.observe(0), st.observe(0));
            assert_eq!(loaded.observe(1), st.observe(1));
            if let Some(c) = c {
                let mut original = st.clone();
                original.apply(c).unwrap();
                loaded.apply(c).unwrap();
                assert_eq!(loaded.state_hash(), original.state_hash());
            } else {
                last = Some(st.clone());
            }
        });
        let st = last.unwrap();
        let rec = st.replay();
        let back: crate::Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        let again = back.run(g.clone()).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(again.state_hash(), st.state_hash());
        let mut cut = rec.clone();
        cut.choices.pop();
        assert!(cut.run(g.clone()).is_err());
    }
}

/// Every (handle, card id) pair an observation states, anywhere in it: card views, face-up cards, options naming a card with its
/// id, trigger options, and effect details. Found by walking the serialised observation, so a new field cannot hide a leak.
pub(crate) fn stated_cards(obs: &crate::Observation) -> std::collections::BTreeMap<u64, std::collections::BTreeSet<String>> {
    fn walk(v: &serde_json::Value, out: &mut std::collections::BTreeMap<u64, std::collections::BTreeSet<String>>) {
        match v {
            serde_json::Value::Object(m) => {
                let handle = ["handle", "card", "source"].iter().find_map(|k| m.get(*k).and_then(|x| x.as_u64()));
                let id = ["id", "card"].iter().find_map(|k| m.get(*k).and_then(|x| x.as_str()));
                if let (Some(h), Some(id)) = (handle, id) {
                    out.entry(h).or_default().insert(id.to_string());
                }
                m.values().for_each(|x| walk(x, out));
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(&serde_json::to_value(obs).unwrap(), &mut out);
    out
}

/// A leak check by handle and position: a face-down card of a zone the viewer cannot see may have its handle stated with an id
/// only if the observation names it (the `exposed` list). Comparing handles, not ids, means a card whose id is visible on another
/// card (a duplicate) cannot hide a leak of the hidden one.
pub(crate) fn assert_no_hidden_card_stated(st: &State, viewer: usize) {
    check_observation(st, &st.observe(viewer), viewer);
}

fn check_observation(st: &State, obs: &crate::Observation, viewer: usize) {
    let stated = stated_cards(obs);
    let save = st.save();
    for (seat, ps) in save.players.iter().enumerate() {
        if seat == viewer {
            continue;
        }
        for (zi, z) in ps.zones.iter().enumerate() {
            if obs.view.players[seat].zones[zi].cards.is_some() {
                continue; // the viewer sees this whole zone
            }
            for (pos, c) in z.iter().enumerate() {
                if c.face_up || obs.exposed[seat][zi].contains(&c.handle) {
                    continue;
                }
                assert!(
                    !stated.contains_key(&(c.handle.0 as u64)),
                    "the hidden card {} ({}) at position {pos} of zone {zi} of seat {seat} is stated to viewer {viewer}: {:?}",
                    c.handle.0,
                    c.card,
                    stated[&(c.handle.0 as u64)]
                );
            }
        }
    }
}

#[test]
fn nobody_ever_sees_a_hidden_card_in_random_one_piece_games() {
    random_games(0..6, |st, _| {
        for viewer in 0..2usize {
            assert_no_hidden_card_stated(st, viewer);
        }
    });
}

#[test]
fn the_handle_leak_check_catches_a_hidden_card_that_shares_its_id_with_a_visible_one() {
    // The old id-based check skipped a hidden card whose id was visible elsewhere. This one compares handles.
    let mut st = table();
    let h = hand(&mut st, 0, "TC-R01");
    let visible_twin = unit(&mut st, 0, "TC-R01"); // the same id, face up on the board
    assert_no_hidden_card_stated(&st, 1);
    // a forged observation that states the hidden card (same id as the visible twin) in the opponent's hand view
    let mut obs = st.observe(1);
    let mut twin = obs.view.players[0].zones[CHAR].cards.as_ref().unwrap()[0].clone();
    assert_eq!(twin.handle, visible_twin);
    twin.handle = h;
    obs.view.players[0].zones[HAND].cards = Some(vec![twin]);
    // (a zone shown in full is not checked, so make the forged zone look hidden again but state the card elsewhere)
    obs.view.players[0].zones[HAND].cards = None;
    let mut twin2 = obs.view.players[0].zones[CHAR].cards.as_ref().unwrap()[0].clone();
    twin2.handle = h;
    obs.view.players[0].zones[HAND].face_up.push(crate::view::FaceUpCard { pos: 0, card: twin2 });
    assert!(stated_cards(&obs).contains_key(&(h.0 as u64)));
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check_observation(&st, &obs, 1)));
    assert!(caught.is_err(), "the forged statement of a hidden card is caught although its id is visible on the board");
}

#[test]
fn a_sampled_one_piece_state_reproduces_the_observation_at_every_step() {
    let g = op();
    let mut tried = 0usize;
    let mut worked = 0usize;
    let mut by_prompt: std::collections::BTreeMap<String, (usize, usize)> = std::collections::BTreeMap::new();
    random_games_in(g, 0..10, |st, _| {
        if st.is_over() {
            return;
        }
        for viewer in 0..2 {
            let obs = st.observe(viewer);
            tried += 1;
            let key = st.prompt.as_ref().map_or("none".to_string(), |p| format!("{:?}", p.purpose));
            let e = by_prompt.entry(key).or_insert((0, 0));
            e.0 += 1;
            match obs.sample(st.game().clone(), tried as u64) {
                Ok(s) => {
                    worked += 1;
                    e.1 += 1;
                    assert_eq!(s.observe(viewer), obs, "turn {} phase {} prompt {:?}", st.turn(), st.phase_name(), st.prompt.as_ref().map(|p| p.purpose));
                    if st.decision_maker() == Some(viewer) {
                        assert_eq!(s.legal_choices(), st.legal_choices());
                    }
                }
                Err(crate::SampleError::Unsupported(_)) => {}
                Err(e) => panic!("turn {} phase {} viewer {viewer} prompt {:?}: {e}", st.turn(), st.phase_name(), st.prompt),
            }
        }
    });
    eprintln!("sampled {worked} of {tried}: {by_prompt:?}");
    assert!(worked * 100 >= tried * 85, "only {worked} of {tried} observations could be sampled: {by_prompt:?}");
}

// ---------------------------------------------------------------------------------------------
// "DON!! -X" style costs and the ready/rest resource blocks

#[test]
fn a_return_resources_cost_sends_don_back_to_the_don_deck_tired_ones_first_and_needs_enough_of_them() {
    // 8-3-1-6, 10-2-10: return a number of DON from the cost area, the leader and the characters to the DON deck.
    let minus = r#"{"id":"TX-MINUS","name":"Minus","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],
        "effects":[{"trigger":"activate","cost":{"return_resources":3},"actions":[{"block":"draw","count":1}]}],"text":"test"}"#;
    let g = with_cards(&[minus]);
    let mut st = table_in(&g);
    let m = unit(&mut st, 0, "TX-MINUS");
    dons(&mut st, 0, 2);
    assert!(!st.legal_choices().contains(&Choice::Activate { card: m, effect: 0 }), "only 2 DON in all: not payable");
    dons(&mut st, 0, 1);
    st.players[0].zones[COST][0].rested = true;
    give(&mut st, 0, m, 1); // the first ready DON goes onto the character
    assert_eq!((n(&st, 0, COST), inst(&st, m).attached.len()), (2, 1));
    let before = n(&st, 0, HAND);
    st.apply(Choice::Activate { card: m, effect: 0 }).unwrap();
    assert_eq!(n(&st, 0, DON_DECK), 3);
    assert_eq!((n(&st, 0, COST), inst(&st, m).attached.len()), (0, 0));
    assert_eq!(n(&st, 0, HAND), before + 1, "and the effect ran");
}

#[test]
fn ready_and_rest_resource_blocks_change_only_cards_that_are_not_already_in_that_state() {
    let mut st = table();
    dons(&mut st, 0, 3);
    dons(&mut st, 1, 3);
    st.players[0].zones[COST][0].rested = true;
    // Refocus (green events share the test set): Counter event, so set the state by playing it as a response instead.
    let a = unit(&mut st, 1, "TC-R23");
    let ev = hand(&mut st, 0, "TC-E04");
    st.active = 1;
    st.players[1].zones[CHAR][0].entered = 1;
    attack_leader(&mut st, a, 0);
    st.apply(Choice::Select { card: ev }).unwrap();
    // paid 1 (a ready DON was tired) and then 1 tired DON was set active: 3 - 1 tired (the pre-tired one) -> net ready 2 + 1
    assert_eq!(rested_dons(&st, 0) + ready_dons(&st, 0), 3);
    assert_eq!(rested_dons(&st, 0), 1);
}

#[test]
fn a_window_that_is_skipped_when_only_pass_is_left_must_not_depend_on_a_hidden_hand() {
    // The block window has no response cards, so skipping it when nobody can block shows nothing about any hand.
    let e = load_err(edit_ruleset(|v| v["windows"][1]["skip_if_only_pass"] = true.into()));
    assert!(e.contains("windows[1].skip_if_only_pass") && e.contains("counter"), "{e}");
    let e = load_err(edit_card("TC-E01", |v| v["effects"][0]["window"] = "block".into()));
    assert!(e.contains("windows[0].skip_if_only_pass") && e.contains("TC-E01"), "{e}");
    // it is the window of the defender who has no blocker: nobody is asked, the counter step comes straight away
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R23");
    attack_leader(&mut st, a, 1);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert_eq!(st.prompt.as_ref().unwrap().options.len(), 1, "the counter step: Pass only, but asked, since the hand decides");
    // with a blocker the block step is asked
    let mut st = table();
    let a = unit(&mut st, 0, "TC-R23");
    let b = unit(&mut st, 1, "TC-R02");
    attack_leader(&mut st, a, 1);
    assert!(options(&st).contains(&Opt::Redirect(b)));
}

// ---------------------------------------------------------------------------------------------
// Review fixes

#[test]
fn a_play_from_hand_trigger_limited_to_characters_never_plays_an_event_for_free() {
    // Review item 2: a "play a card of some type with cost 2 or less" trigger must say which kind it plays. Without a kind the
    // filter also matches an Event in the hand; with `"kind":"character"` it does not.
    let make = |id: &str, kind_part: &str| {
        format!(
            r#"{{"id":"{id}","name":"Sprig","kind":"event","stats":{{"cost":1}},"colors":["red"],"traits":["Crew"],
            "effects":[{{"trigger":"on-taken","actions":[{{"block":"play","filter":{{"side":"self","zone":"hand",{kind_part}"traits":{{"any":["Crew"]}},"stats":[{{"stat":"cost","op":"<=","value":2}}]}},"chooser":"self","pick":{{"min":0,"max":1}},"cost":{{"free":true}}}}]}}],"text":"test"}}"#
        )
    };
    let crew_event = r#"{"id":"TX-CREWEV","name":"Crew Event","kind":"event","stats":{"cost":1},"colors":["red"],"traits":["Crew"],"text":"nothing"}"#;
    let strict = make("TX-STRICT", r#""kind":"character","#);
    let loose = make("TX-LOOSE", "");
    let g = with_cards(&[crew_event, &strict, &loose]);
    for (card, event_offered) in [("TX-LOOSE", true), ("TX-STRICT", false)] {
        let mut st = table_in(&g);
        let body = hand(&mut st, 1, "TC-R01"); // a Crew character with cost 1
        let ev = hand(&mut st, 1, "TX-CREWEV");
        hit_leader_with_top_life(&mut st, 1, card);
        say(&mut st, true);
        assert_eq!(purpose(&st), Some(Purpose::Pick), "{card}");
        let offered = card_options(&st);
        assert!(offered.contains(&body), "{card}: the character can be played");
        assert_eq!(offered.contains(&ev), event_offered, "{card}: an event in the hand is {}offered", if event_offered { "" } else { "not " });
        if !event_offered {
            choose(&mut st, body);
            assert_eq!(where_is(&st, body), Some((1, CHAR)));
            assert_eq!(where_is(&st, ev), Some((1, HAND)), "the event stays in the hand");
        }
    }
}

// ---- the first-player procedure (5-2-1-4, 5-2-1-5, 5-2-1-6): a seeded flip picks who chooses, that seat answers

#[test]
fn a_seeded_flip_picks_the_seat_that_chooses_and_both_answers_work() {
    let g = op();
    let mut choosers = [0usize; 2];
    for seed in 0..40u64 {
        let st = State::new(g.clone(), seed, &DECKS).unwrap();
        assert_eq!(purpose(&st), Some(Purpose::FirstPlayer));
        let p = st.prompt.as_ref().unwrap();
        choosers[p.player] += 1;
        assert_eq!(p.options, vec![Opt::Seat(0), Opt::Seat(1)]);
        assert_eq!(st.decision_maker(), Some(p.player));
        // the same seed gives the same chooser
        assert_eq!(State::new(g.clone(), seed, &DECKS).unwrap().prompt.as_ref().unwrap().player, p.player);
    }
    assert!(choosers[0] > 5 && choosers[1] > 5, "the flip uses both seats: {choosers:?}");
    for seed in [3u64, 4, 5] {
        for goes_first in [true, false] {
            let mut st = State::new(g.clone(), seed, &DECKS).unwrap();
            let chooser = st.prompt.as_ref().unwrap().player;
            let seat = if goes_first { chooser } else { 1 - chooser };
            // the question is only the chooser's: the other seat has nothing to decide
            assert!(st.view(1 - chooser).legal_choices.is_empty());
            assert_eq!(st.view(chooser).legal_choices, vec![Choice::Seat { seat: 0 }, Choice::Seat { seat: 1 }]);
            assert!(st.apply(Choice::Answer { yes: true }).is_err(), "only a seat is a valid answer");
            st.apply(Choice::Seat { seat }).unwrap();
            assert_eq!(st.active, seat, "seed {seed} goes_first {goes_first}");
            // 5-2-1-6: the player going first is asked about the redraw first
            assert_eq!(purpose(&st), Some(Purpose::Mulligan));
            assert_eq!(st.prompt.as_ref().unwrap().player, seat);
            say(&mut st, false);
            assert_eq!(st.prompt.as_ref().unwrap().player, 1 - seat);
            say(&mut st, false);
            assert_eq!(st.first_seat, seat);
            assert_eq!(st.phase_name(), "main");
            assert_eq!(n(&st, seat, HAND), 5, "the first player does not draw on the first turn");
            assert_eq!(n(&st, seat, COST), 1);
        }
    }
}

#[test]
fn saving_and_replaying_in_the_middle_of_the_first_player_setup_gives_the_same_game() {
    let g = op();
    let mut st = State::new(g.clone(), 9, &DECKS).unwrap();
    let chooser = st.prompt.as_ref().unwrap().player;
    let mut check = |st: &State| {
        let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(loaded.state_hash(), st.state_hash());
        assert_eq!(loaded.legal_choices(), st.legal_choices());
        assert_eq!(loaded.observe(0), st.observe(0));
        assert_eq!(loaded.observe(1), st.observe(1));
        let rec = st.replay();
        let back: crate::Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        assert_eq!(back.run(g.clone()).unwrap().state_hash(), st.state_hash());
    };
    check(&st); // while the chooser is deciding
    st.apply(Choice::Seat { seat: 1 - chooser }).unwrap();
    check(&st); // while the first mulligan question is open
    say(&mut st, true);
    check(&st);
    // a loaded copy continues exactly like the original
    let mut loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap();
    say(&mut st, false);
    say(&mut loaded, false);
    assert_eq!(loaded.state_hash(), st.state_hash());
}

#[test]
fn the_first_player_question_shows_each_seat_only_what_it_may_see() {
    let g = op();
    for seed in 0..6u64 {
        let st = State::new(g.clone(), seed, &DECKS).unwrap();
        let chooser = st.prompt.as_ref().unwrap().player;
        for viewer in 0..2 {
            let obs = st.observe(viewer);
            let text = serde_json::to_string(&obs).unwrap();
            // the decks are shuffled but nothing is dealt: no deck card id appears in anybody's observation, only the leaders do
            assert!(!text.contains("TC-R") && !text.contains("TC-E") && !text.contains("TC-S"), "seed {seed}: a deck card id leaked to {viewer}");
            assert_eq!(obs.view.legal_choices.is_empty(), viewer != chooser);
            // the other seat's view of the question is the same public fact; sampling it reproduces the observation
            let s = obs.sample(g.clone(), seed + 100).unwrap_or_else(|e| panic!("seed {seed} viewer {viewer}: {e}"));
            assert_eq!(s.observe(viewer), obs);
            assert_eq!(s.prompt.as_ref().map(|p| p.player), Some(chooser));
        }
    }
}

#[test]
fn a_second_mulligan_attempt_is_rejected() {
    // 5-2-1-6: each player may redraw only once.
    let g = op();
    let mut st = State::new(g, 21, &DECKS).unwrap();
    let chooser = st.prompt.as_ref().unwrap().player;
    st.apply(Choice::Seat { seat: chooser }).unwrap();
    say(&mut st, true);
    // the next question belongs to the other player; the first player is not asked again, cannot redraw, and cannot act
    assert_eq!(st.prompt.as_ref().unwrap().player, 1 - chooser);
    assert!(!st.view(chooser).legal_choices.contains(&Choice::Answer { yes: true }));
    let hand_after_redraw: Vec<Handle> = st.players[chooser].zones[HAND].iter().map(|c| c.handle).collect();
    say(&mut st, true);
    assert_eq!(purpose(&st), None, "setup is over after the second player's answer: nobody is asked a third time");
    assert!(st.apply(Choice::Answer { yes: true }).is_err());
    assert_eq!(hand_after_redraw, st.players[chooser].zones[HAND].iter().map(|c| c.handle).collect::<Vec<_>>());
}

#[test]
fn the_don_deck_is_an_open_area_both_players_see_its_cards_and_sampling_still_works() {
    // 3-3-2: the resource deck is open. Both viewers see both DON decks (ten cards at the start, fewer after the DON phase).
    let g = op();
    let mut st = start(&g, 8);
    for viewer in 0..2 {
        let v = st.view(viewer);
        for seat in 0..2 {
            let z = &v.players[seat].zones[DON_DECK];
            let cards = z.cards.as_ref().unwrap_or_else(|| panic!("viewer {viewer} cannot see seat {seat}'s DON deck"));
            assert_eq!(cards.len(), n(&st, seat, DON_DECK));
            assert!(cards.iter().all(|c| c.id == "TC-DON"));
        }
        let obs = st.observe(viewer);
        assert_eq!(obs.sample(g.clone(), 5).unwrap().observe(viewer), obs);
    }
    // the secret areas stay secret
    assert!(st.view(1 - st.active).players[st.active].zones[DECK].cards.is_none());
    let other = 1 - st.active;
    pass_until_main_of(&mut st, other);
    assert_eq!(st.view(0).players[0].zones[DON_DECK].cards.as_ref().unwrap().len(), n(&st, 0, DON_DECK));
}

// ---- revealed cards turn hidden again after the effect (11-2-2), except in an open area (3-10-2-1)

/// A card whose effect moves one card out of `from_zone` into `to` (a card picked by chance) and then asks a question, so the
/// state can be looked at while the effect is still running.
fn mover(id: &str, from_zone: &str, to: &str) -> String {
    format!(
        r#"{{"id":"{id}","name":"Mover","kind":"character","stats":{{"cost":1,"power":1000}},"colors":["red"],
        "effects":[{{"trigger":"on-play","actions":[
          {{"block":"move","filter":{{"side":"self","zone":"{from_zone}"}},"to":"{to}","chooser":"random"}},
          {{"block":"bonus","stat":"power","amount":1000,"target":"chosen","filter":{{"side":"self","zones":["leader"]}},"chooser":"self","pick":{{"min":0,"max":1}}}}]}}],"text":"test"}}"#
    )
}

#[test]
fn a_card_moved_from_the_deck_to_the_hand_is_revealed_during_the_effect_and_hidden_after_it() {
    // 11-2-1, 11-2-2.
    let g = with_cards(&[&mover("TX-D2H", "deck", "hand")]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let m = hand(&mut st, 0, "TX-D2H");
    play(&mut st, m);
    let top = st.players[0].zones[HAND][0].handle; // the hand held only the mover, so this is the card that was moved
    assert_eq!(n(&st, 0, HAND), 1);
    assert_eq!(purpose(&st), Some(Purpose::Pick), "the effect is still running");
    assert_eq!(where_is(&st, top), Some((0, HAND)));
    assert!(inst(&st, top).face_up, "revealed by moving between two secret areas");
    assert_eq!(st.view(1).players[0].zones[HAND].face_up.len(), 1, "the opponent sees it now");
    say(&mut st, false);
    assert!(st.prompt.is_none());
    assert!(!inst(&st, top).face_up, "face down again once the effect has finished");
    assert!(st.view(1).players[0].zones[HAND].face_up.is_empty());
}

#[test]
fn a_card_moved_from_the_life_to_the_hand_is_revealed_during_the_effect_and_hidden_after_it() {
    let g = with_cards(&[&mover("TX-L2H", "life", "hand")]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let m = hand(&mut st, 0, "TX-L2H");
    play(&mut st, m);
    let top = st.players[0].zones[HAND][0].handle;
    assert_eq!(n(&st, 0, HAND), 1);
    assert!(inst(&st, top).face_up);
    assert_eq!(st.view(1).players[0].zones[HAND].face_up.len(), 1);
    say(&mut st, false);
    assert!(!inst(&st, top).face_up);
    assert_eq!(n(&st, 0, LIFE), 4);
}

#[test]
fn a_card_moved_from_the_hand_to_the_life_is_hidden_after_the_effect_unless_it_was_added_face_up() {
    // 3-10-2-1: only a card an effect adds to the life area face up counts as open there.
    let g = with_cards(&[&mover("TX-H2L", "hand", "life")]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let m = hand(&mut st, 0, "TX-H2L");
    let other = hand(&mut st, 0, "TC-R01");
    play(&mut st, m);
    assert_eq!(where_is(&st, other), Some((0, LIFE)));
    say(&mut st, false);
    assert!(!inst(&st, other).face_up, "added face down: it is a secret card in the life area");
    assert!(st.view(1).players[0].zones[LIFE].face_up.is_empty());
    // a face-up life card taken to the hand by an effect was in an open area: nothing is revealed, and the hand holds it face down
    let g = with_cards(&[&mover("TX-L2H2", "life", "hand")]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let m = hand(&mut st, 0, "TX-L2H2");
    st.players[0].zones[LIFE].iter_mut().for_each(|c| c.face_up = true);
    play(&mut st, m);
    let up = st.players[0].zones[HAND][0].handle;
    assert!(!inst(&st, up).face_up);
    say(&mut st, false);
    assert!(!inst(&st, up).face_up);
}

#[test]
fn revealing_a_card_of_the_hand_by_an_effect_ends_with_the_effect_but_face_up_life_stays() {
    let reveal = r#"{"id":"TX-SHOW","name":"Show","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],
        "effects":[{"trigger":"on-play","actions":[
          {"block":"reveal","filter":{"side":"self","zone":"hand"},"chooser":"self","pick":{"min":0,"max":1}},
          {"block":"bonus","stat":"power","amount":1000,"target":"chosen","filter":{"side":"self","zones":["leader"]},"chooser":"self","pick":{"min":0,"max":1}}]}],"text":"test"}"#;
    let g = with_cards(&[reveal]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let m = hand(&mut st, 0, "TX-SHOW");
    let shown = hand(&mut st, 0, "TC-R01");
    let up_life = st.players[0].zones[LIFE][1].handle;
    st.players[0].zones[LIFE][1].face_up = true;
    play(&mut st, m);
    choose(&mut st, shown);
    assert!(inst(&st, shown).face_up);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    say(&mut st, false);
    assert!(!inst(&st, shown).face_up, "the reveal ended with the effect");
    assert!(inst(&st, up_life).face_up, "face-up life is an open area");
}

// ---- end of battle after an early end (7-1-1-4, 7-1-5-2)

#[test]
fn the_end_of_battle_is_still_reached_when_a_card_left_play_during_the_attack_step() {
    // 7-1-1-4 sends an early-ended battle to 7-1-5, but neither unit battled the other (publisher's OP12 card Q&A).
    let drawing = |id: &str, name: &str, extra: &str, power: i64| {
        format!(
            r#"{{"id":"{id}","name":"{name}","kind":"character","stats":{{"cost":1,"power":{power}}},"colors":["red"],
            "effects":[{{"trigger":"on-battle-end","when":{{"side":"opponent","kind":"character"}},"actions":[{{"block":"draw","count":1}}]}}{extra}],"text":"test"}}"#
        )
    };
    let leaver = drawing("TX-VANISH", "Vanisher", r#",{"trigger":"on-attack","actions":[{"block":"remove","filter":{"side":"self","zone":"character","names":{"any":["Vanisher"]}},"chooser":"all"}]}"#, 9000);
    let sweeper = drawing("TX-SWEEP", "Sweeper", r#",{"trigger":"on-attack","actions":[{"block":"remove","filter":{"side":"opponent","zone":"character","names":{"any":["Watcher"]}},"chooser":"all"}]}"#, 9000);
    let watcher = drawing("TX-WATCH", "Watcher", "", 1000);
    let g = with_cards(&[&leaver, &sweeper, &watcher]);
    // The attacker leaves play in the attack step: the defender did not battle it.
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-VANISH");
    let w = unit(&mut st, 1, "TX-WATCH");
    st.players[1].zones[CHAR][0].rested = true;
    let (h0, h1) = (n(&st, 0, HAND), n(&st, 1, HAND));
    attack_unit(&mut st, a, w);
    assert!(st.prompt.is_none(), "no block or counter step");
    assert_eq!(where_is(&st, a), Some((0, TRASH)));
    assert_eq!(where_is(&st, w), Some((1, CHAR)));
    assert_eq!((n(&st, 0, HAND), n(&st, 1, HAND)), (h0, h1));
    // The attacked card leaves play: the attacker did not battle it either.
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-SWEEP");
    let w = unit(&mut st, 1, "TX-WATCH");
    st.players[1].zones[CHAR][0].rested = true;
    let (h0, h1) = (n(&st, 0, HAND), n(&st, 1, HAND));
    attack_unit(&mut st, a, w);
    assert!(st.prompt.is_none());
    assert_eq!(where_is(&st, w), Some((1, TRASH)));
    assert_eq!((n(&st, 0, HAND), n(&st, 1, HAND)), (h0, h1));
    // A leader is not a character: the effect's condition still decides (nothing is drawn after hitting a leader)
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-WATCH");
    let before = n(&st, 0, HAND);
    attack_leader(&mut st, a, 1);
    pass_all(&mut st);
    if purpose(&st) == Some(Purpose::Taken) {
        say(&mut st, false);
    }
    assert_eq!(n(&st, 0, HAND), before, "no end-of-battle effect after a fight with a leader");
}

// ---- more review tests: an attack effect that cannot be blocked, trigger plays on a full board, counters after a block

#[test]
fn an_attack_effect_with_a_don_condition_makes_the_attack_unblockable_and_only_with_the_don() {
    // 10-1-7 style: "when it attacks, the opponent cannot block this battle", needing two DON on the attacker.
    let sneaky = r#"{"id":"TX-SNEAK","name":"Sneak","kind":"character","stats":{"cost":1,"power":6000},"colors":["red"],
        "effects":[{"trigger":"on-attack","conditions":[{"cond":"attached","op":">=","value":2}],
          "actions":[{"block":"grant-flag","flag":"unblockable","target":"self","duration":"until-end-of-battle"}]}],"text":"test"}"#;
    let g = with_cards(&[sneaky]);
    // with two DON: no block step, only the counter step
    let mut st = table_in(&g);
    dons(&mut st, 0, 2);
    let a = unit(&mut st, 0, "TX-SNEAK");
    give(&mut st, 0, a, 2);
    let b = unit(&mut st, 1, "TC-R02");
    attack_leader(&mut st, a, 1);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(_))), "the blocker has no way to block");
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken), "the hit landed on the leader");
    assert!(!inst(&st, b).rested);
    // the [Trigger] question belongs to the damage step: the battle (and its grant) is not over yet (7-1-4, 7-1-5; wave 1 D)
    assert!(has_flag(&st, a, "unblockable"), "the battle lasts while the damage step's questions are open");
    say(&mut st, false);
    assert!(!has_flag(&st, a, "unblockable"), "the grant ended with the battle");
    // with one DON the condition fails: the blocker may block
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let a = unit(&mut st, 0, "TX-SNEAK");
    give(&mut st, 0, a, 1);
    let b = unit(&mut st, 1, "TC-R02");
    attack_leader(&mut st, a, 1);
    assert!(options(&st).contains(&Opt::Redirect(b)), "one DON is not enough");
}

#[test]
fn a_character_played_by_a_trigger_onto_a_full_board_makes_its_owner_choose_a_character_to_trash() {
    // 3-7-6-1 applies to any play, also one made by a trigger effect (10-1-5-1).
    let mut st = table();
    let units: Vec<Handle> = (0..5).map(|_| unit(&mut st, 1, "TC-R01")).collect();
    let snare = hit_leader_with_top_life(&mut st, 1, "TC-R08"); // [Trigger]: play this card
    say(&mut st, true);
    assert_eq!(purpose(&st), Some(Purpose::Replace), "the board is full: room must be made first");
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    assert_eq!(card_options(&st), units);
    choose(&mut st, units[3]);
    assert_eq!(where_is(&st, units[3]), Some((1, TRASH)));
    assert_eq!(where_is(&st, snare), Some((1, CHAR)));
    assert_eq!(n(&st, 1, CHAR), 5);
    assert_eq!(n(&st, 1, HAND), 0, "the card went to the board, not to the hand");
}

#[test]
fn a_counter_played_after_a_block_adds_its_value_to_the_blocker_that_is_now_under_attack() {
    // 7-1-2 then 7-1-3: after a block the blocker is the attacked card, so a counter raises the blocker's power.
    let play = |counter: bool| {
        let mut st = table();
        dons(&mut st, 1, 2);
        let a = unit(&mut st, 0, "TC-R23"); // 6000
        let blocker = unit(&mut st, 1, "TC-R02"); // 4000
        let ev = hand(&mut st, 1, "TC-E01"); // +3000 in the counter step for 1 DON
        attack_leader(&mut st, a, 1);
        st.apply(Choice::Redirect { card: blocker }).unwrap();
        assert_eq!(purpose(&st), Some(Purpose::Respond), "the counter step follows the block");
        if counter {
            st.apply(Choice::Select { card: ev }).unwrap();
            assert_eq!(power(&st, blocker), 7000, "the blocker got the bonus, not the leader");
            assert_eq!(power(&st, leader(&st, 1)), 5000);
        }
        pass_all(&mut st);
        (st, blocker)
    };
    let (st, blocker) = play(true);
    assert_eq!(where_is(&st, blocker), Some((1, CHAR)), "7000 beats the 6000 attacker's hit: the blocker survives");
    assert_eq!(n(&st, 1, LIFE), 5);
    let (st, blocker) = play(false);
    assert_eq!(where_is(&st, blocker), Some((1, TRASH)), "without the counter the 4000 blocker loses");
    assert_eq!(n(&st, 1, LIFE), 5, "the leader was never hit");
}

#[test]
fn the_opt_in_coverage_counts_triggered_activated_and_continuous_effects_and_is_off_by_default() {
    let mut st = table();
    dons(&mut st, 0, 3);
    crate::coverage::take();
    let q = hand(&mut st, 0, "TC-R09"); // on-play: give DON
    play(&mut st, q);
    choose(&mut st, q);
    assert!(crate::coverage::take().is_empty(), "nothing is counted while it is off");
    crate::coverage::set_enabled(true);
    let l = leader(&st, 0);
    st.players[0].zones[COST].iter_mut().for_each(|c| c.rested = true);
    st.apply(Choice::Activate { card: l, effect: 0 }).unwrap();
    choose(&mut st, l); // the leader gives the DON to itself
    dons(&mut st, 0, 2);
    let sb = unit(&mut st, 0, "TC-R16"); // continuous: needs a DON on it, its owner's turn, and to be tired
    give(&mut st, 0, sb, 1);
    st.players[0].zones[CHAR].iter_mut().find(|c| c.handle == sb).unwrap().rested = true;
    assert!(power(&st, sb) > 5000, "the continuous effect applies to the tired bearer itself");
    crate::coverage::set_enabled(false);
    let hits = crate::coverage::take();
    assert!(hits.keys().any(|k| k.starts_with("TC-L01 effect 0 activate")), "{hits:?}");
    assert!(hits.keys().any(|k| k.starts_with("TC-R16 continuous 0")), "{hits:?}");
}


#[test]
fn a_separate_format_can_cover_a_larger_catalog_without_ignoring_present_cards() {
    let files = |partial: bool, second: &str| {
        let mut files = op_files();
        let (_, body) = files.iter_mut().find(|(p, _)| p == "formats/cr-1.2.1.json").unwrap();
        let mut format: serde_json::Value = serde_json::from_str(body).unwrap();
        format["partial_catalog"] = partial.into();
        format["effective_on"] = "2030-11-27".into();
        format["banned"] = serde_json::json!(["missing"]);
        format["restricted"] = serde_json::json!([{"id": "missing", "max": 1}]);
        format["banned_pairs"] = serde_json::json!([{"cards": ["TC-L01", second], "from": "2030-11-27"}]);
        *body = format.to_string();
        files
    };
    assert_eq!(Game::load(&files(false, "missing")).unwrap_err().field, "banned[0]");
    Game::load(&files(true, "missing")).unwrap();
    assert!(Game::load(&files(true, "TC-DON")).unwrap_err().message.contains("same deck"));
}

#[test]
fn changing_the_selected_ban_list_changes_legality_both_ways() {
    let previous = "standard-2026-10-12";
    let current = "standard-2026-11-27";
    for (deck, legal, illegal) in [("test-red", previous, current), ("test-green", current, previous)] {
        for selected in [legal, illegal] {
            let mut files = op_files();
            files.retain(|(p, _)| !p.starts_with("decks/") || p == &format!("decks/{deck}.json"));
            for (path, text) in &mut files {
                if path.starts_with("decks/") {
                    *text = text.replace("cr-1.2.1", selected);
                } else if path.starts_with("formats/standard-") {
                    let mut f: serde_json::Value = serde_json::from_str(text).unwrap();
                    f["banned"] = if f["id"] == current {
                        serde_json::json!(["TC-L01"])
                    } else {
                        serde_json::json!(["TC-L02"])
                    };
                    *text = f.to_string();
                }
            }
            let result = Game::load(&files);
            if selected == legal {
                result.unwrap();
            } else {
                assert!(result.unwrap_err().message.contains("banned"));
            }
        }
    }
}

#[test]
fn saves_and_replays_reject_a_different_recorded_format() {
    let mut files = op_files();
    for (path, text) in &mut files {
        if path.starts_with("decks/") {
            *text = text.replace("cr-1.2.1", "standard-2026-10-12");
        }
    }
    let game = Arc::new(Game::load(&files).unwrap());
    let state = start(&game, 13);
    let mut save = state.save();
    let mut replay = state.replay();
    assert_eq!(replay.deck_formats, vec![Some("standard-2026-10-12".to_owned()); 2]);
    assert_eq!(save.deck_formats, replay.deck_formats);
    assert_eq!(replay.run(game.clone()).unwrap().state_hash(), state.state_hash());
    replay.deck_formats[0] = Some("standard-2026-11-27".to_owned());
    save.deck_formats.clone_from(&replay.deck_formats);
    assert!(replay.run(game.clone()).is_err());
    assert!(State::from_save(game, save).is_err());
}

/// Change only invented cards. The format files remain the publisher snapshots.
fn rotation_pack(format: &str, block: Option<&str>, banned: bool) -> Vec<(String, String)> {
    let mut files = op_files();
    for (path, text) in &mut files {
        if path.starts_with("decks/") {
            *text = text.replace("cr-1.2.1", format);
        } else if path.ends_with("/TC-R01.json") {
            let mut card: serde_json::Value = serde_json::from_str(text).unwrap();
            card["block"] = serde_json::json!(block);
            *text = card.to_string();
        } else if banned && path == &format!("formats/{format}.json") {
            let mut f: serde_json::Value = serde_json::from_str(text).unwrap();
            f["banned"].as_array_mut().unwrap().push("TC-R01".into());
            *text = f.to_string();
        }
    }
    files
}

#[test]
fn extra_accepts_older_blocks_but_shares_standard_bans() {
    let standard = "standard-2026-11-27";
    let extra = "extra-2026-11-27";
    let load = |id, block, banned| Game::load(&rotation_pack(id, block, banned));
    let error = load(standard, Some("1"), false).unwrap_err();
    assert!(error.message.contains("TC-R01 rotated out of Standard Regulation on 2026-04-01"), "{error}");
    load(extra, Some("1"), false).unwrap();
    load(standard, Some("X"), false).unwrap();
    assert!(load(standard, None, false).unwrap_err().message.contains("no block information"));
    for id in [standard, extra] {
        assert!(load(id, Some("4"), true).unwrap_err().message.contains("is banned"));
    }
    let game = Arc::new(load(extra, Some("1"), false).unwrap());
    let state = start(&game, 13);
    let record = state.replay();
    assert_eq!(record.deck_formats, vec![Some(extra.to_owned()); 2]);
    assert_eq!(record.run(game).unwrap().state_hash(), state.state_hash());
}

#[test]
fn rotation_dates_describe_the_block_not_the_ban_list_revision() {
    Game::load(&rotation_pack("standard-2026-11-27", Some("2"), false)).unwrap();
    for (block, day) in [("1", "2026-04-01"), ("2", "2027-04-01")] {
        let error = Game::load(&rotation_pack("standard-2027-04-01", Some(block), false)).unwrap_err();
        assert!(error.message.contains(day), "{error}");
    }
    let mut files = rotation_pack("standard-2027-04-01", Some("6"), false);
    Game::load(&files).unwrap();
    let (_, body) = files.iter_mut().find(|(p, _)| p == "formats/standard-2027-04-01.json").unwrap();
    *body = body.replace("\"2\": \"2027-04-01\"", "\"3\": \"2027-04-01\"");
    assert_eq!(Game::load(&files).unwrap_err().field, "rotated_on");
}

/// The beta rules add a Preview format: a copy of a dated Standard with previews allowed (made-up card TC-R01 stands in).
fn preview_pack(format: &str, status: Option<&str>) -> Vec<(String, String)> {
    let mut files = rotation_pack(format, Some("4"), false);
    let standard = files.iter().find(|(p, _)| p == "formats/standard-2026-11-27.json").unwrap().1.clone();
    let mut preview: serde_json::Value = serde_json::from_str(&standard).unwrap();
    preview["id"] = "preview-2026-11-27".into();
    preview["name"] = "Preview".into();
    preview["allow_preview"] = true.into();
    files.push(("formats/preview-2026-11-27.json".into(), preview.to_string()));
    for (path, text) in &mut files {
        if path.ends_with("/TC-R01.json") {
            let mut card: serde_json::Value = serde_json::from_str(text).unwrap();
            card["status"] = serde_json::json!(status);
            *text = card.to_string();
        }
    }
    files
}

#[test]
fn preview_cards_are_legal_only_in_the_preview_format() {
    for format in ["standard-2026-10-12", "standard-2026-11-27", "standard-2027-04-01", "extra-2026-11-27", "cr-1.2.1"] {
        let error = Game::load(&preview_pack(format, Some("preview"))).unwrap_err();
        assert!(error.message.contains("TC-R01 is a preview card") && error.message.contains("Use the Preview format"), "{format}: {error}");
        Game::load(&preview_pack(format, None)).unwrap();
    }
    let game = Arc::new(Game::load(&preview_pack("preview-2026-11-27", Some("preview"))).unwrap());
    let card = game.card("TC-R01").unwrap();
    assert!(card.preview);
    let preview = game.formats.iter().find(|f| f.id == "preview-2026-11-27").unwrap();
    let standard = game.formats.iter().find(|f| f.id == "standard-2026-11-27").unwrap();
    assert!(preview.block_error(card).is_none());
    assert!(standard.block_error(card).unwrap().contains("not legal in Standard Regulation"));
    // Same blocks, bans and pairs as the Standard it copies.
    assert_eq!((&preview.legal_blocks, &preview.banned, &preview.banned_pairs), (&standard.legal_blocks, &standard.banned, &standard.banned_pairs));
    let state = start(&game, 21);
    assert_eq!(state.replay().deck_formats, vec![Some("preview-2026-11-27".to_owned()); 2]);
    let error = Game::load(&preview_pack("preview-2026-11-27", Some("rumour"))).unwrap_err();
    assert_eq!(error.field, "status");
}
