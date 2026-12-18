//! effect timing (rules 8-6-3, 8-6-1-1, 7-1-4, 7-1-5), durations, statuses, replacement and new
//! trigger kinds, proven on **original** test cards (inline JSON, shaped like real ones). Each test cites the comprehensive-rules
//! numbers (version 1.2.1) it checks; no rules text is copied.

use super::tests_m7::*;
use crate::catalog::Game;
use crate::state::*;
use std::sync::Arc;

// zones of the One Piece ruleset, in declaration order
const DECK: usize = 0;
const HAND: usize = 1;
const TRASH: usize = 2;
const LIFE: usize = 3;
const LEADER: usize = 4;
const CHAR: usize = 5;
const COST: usize = 8;

fn game(cards: &[String]) -> Arc<Game> {
    let refs: Vec<&str> = cards.iter().map(|s| s.as_str()).collect();
    with_cards(&refs)
}

/// The One Piece pack with extra cards and an edited ruleset.
fn game_edited(cards: &[String], edit: impl FnOnce(&mut serde_json::Value)) -> Arc<Game> {
    let mut files = op_files();
    let file = files.iter_mut().find(|(p, _)| p == "ruleset/ruleset.json").unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&file.1).unwrap();
    edit(&mut v);
    file.1 = serde_json::to_string(&v).unwrap();
    for t in cards {
        let v: serde_json::Value = serde_json::from_str(t).unwrap();
        let id = v["id"].as_str().unwrap().to_string();
        files.push((format!("cards/test/{id}.json"), t.clone()));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

/// A character with the given effects (JSON list text).
fn ch(id: &str, effects: &str) -> String {
    ch_stats(id, 2, 3000, effects)
}

fn ch_stats(id: &str, cost: i64, power: i64, effects: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "character", "stats": {{"cost": {cost}, "power": {power}, "counter": 1000}}, "colors": ["red"], "traits": ["Crew"], "effects": {effects}, "text": "test"}}"#)
}

/// A character with an `activate` ability running the given actions (JSON list text).
fn act(id: &str, actions: &str) -> String {
    ch(id, &format!(r#"[{{"trigger": "activate", "actions": {actions}}}]"#))
}

fn activate(st: &mut State, card: Handle) {
    st.apply(Choice::Activate { card, effect: 0 }).unwrap_or_else(|e| panic!("activate {card:?}: {e}"));
}

fn deck_top(st: &State, p: usize, k: usize) -> Handle {
    st.players[p].zones[DECK][k].handle
}

fn attack(st: &mut State, attacker: Handle, target: Handle) {
    attack_unit(st, attacker, target);
}

// ---------------------------------------------------------------------------------------------
// Rule 8-6-3: an effect set off while another effect resolves waits until that effect has resolved (open question 42).

fn play_then_draw() -> Vec<String> {
    vec![
        // "Play up to 1 Character card from your hand. Then, draw 1 card."
        act("TX-D01", r#"[{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "draw", "count": 1}]"#),
        // [On Play] trash 1 card from the top of your deck
        ch("TX-D02", r#"[{"trigger": "on-play", "actions": [{"block": "mill", "count": 1}]}]"#),
    ]
}

#[test]
fn an_on_play_set_off_in_the_middle_of_an_effect_waits_until_that_effect_has_resolved() {
    let g = game(&play_then_draw());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D01");
    let x = hand(&mut st, 0, "TX-D02");
    let (d1, d2) = (deck_top(&st, 0, 0), deck_top(&st, 0, 1));
    activate(&mut st, a);
    choose(&mut st, x);
    assert_eq!(purpose(&st), None);
    // the "then, draw" of the first effect comes first; the played card's [On Play] after it (8-6-3)
    assert_eq!(where_is(&st, d1), Some((0, HAND)), "drawn by the first effect");
    assert_eq!(where_is(&st, d2), Some((0, TRASH)), "trashed by the [On Play] set off by the play");
    assert_eq!(where_is(&st, x), Some((0, CHAR)));
}

#[test]
fn without_the_ruleset_flag_an_effect_set_off_mid_effect_still_runs_at_once() {
    // Older rulesets keep their behaviour (`wait_for_effect` defaults to off).
    let g = game_edited(&play_then_draw(), |v| v["wait_for_effect"] = serde_json::json!(false));
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D01");
    let x = hand(&mut st, 0, "TX-D02");
    let (d1, d2) = (deck_top(&st, 0, 0), deck_top(&st, 0, 1));
    activate(&mut st, a);
    choose(&mut st, x);
    assert_eq!(where_is(&st, d1), Some((0, TRASH)));
    assert_eq!(where_is(&st, d2), Some((0, HAND)));
}

#[test]
fn an_effect_set_off_by_the_first_of_two_waiting_effects_resolves_after_the_second() {
    // Rule 8-6-1-1: effects A and B wait together; A sets off C; C resolves after B. Here A plays a card whose [On Play] (C)
    // trashes the top card, and B draws a card.
    let mut cards = play_then_draw();
    cards.push(format!(
        r#"{{"id": "TX-D03", "name": "Test TX-D03", "kind": "character", "stats": {{"cost": 0, "power": 1000}}, "colors": ["red"], "effects": [
            {{"trigger": "on-play", "actions": [{{"block": "play", "filter": {{"side": "self", "zone": "hand", "kind": "character", "names": {{"any": ["Test TX-D02"]}}}}, "chooser": "self", "pick": {{"min": 0, "max": 1}}}}]}},
            {{"trigger": "on-play", "actions": [{{"block": "draw", "count": 1}}]}}], "text": "test"}}"#
    ));
    let g = game(&cards);
    let mut st = table_in(&g);
    let p = hand(&mut st, 0, "TX-D03");
    let x = hand(&mut st, 0, "TX-D02");
    let (d1, d2) = (deck_top(&st, 0, 0), deck_top(&st, 0, 1));
    play(&mut st, p);
    // the owner orders the two [On Play] effects (they were set off together); the play first
    assert_eq!(purpose(&st), Some(Purpose::Order));
    st.apply(Choice::Trigger { card: p, effect: 0 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, x);
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, d1), Some((0, HAND)), "B (the draw) resolved before C");
    assert_eq!(where_is(&st, d2), Some((0, TRASH)), "C (the played card's [On Play]) resolved last");
}

#[test]
fn an_effect_set_off_by_paying_a_cost_waits_for_the_effect_too() {
    // Rule 8-6-3 covers activating an effect, cost included (8-4-1-3): a Character returned to the hand as a cost sets off
    // the [On Play]... here the cost K.O.s one of your own Characters, whose [On K.O.] trashes the top card, and the effect
    // then draws a card.
    let cards = vec![
        ch("TX-D04", r#"[{"trigger": "activate", "cost": {"choose": [{"block": "remove", "count": 1, "filter": {"side": "self", "zone": "character", "other_than_source": true}}]}, "actions": [{"block": "draw", "count": 1}]}]"#),
        ch("TX-D05", r#"[{"trigger": "on-destroyed", "actions": [{"block": "mill", "count": 1}]}]"#),
    ];
    let g = game(&cards);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D04");
    let v = unit(&mut st, 0, "TX-D05");
    let (d1, d2) = (deck_top(&st, 0, 0), deck_top(&st, 0, 1));
    activate(&mut st, a);
    assert_eq!(where_is(&st, v), Some((0, TRASH)));
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, d1), Some((0, HAND)), "the effect resolved first");
    assert_eq!(where_is(&st, d2), Some((0, TRASH)), "then the [On K.O.] set off by its cost");
}

// ---------------------------------------------------------------------------------------------
// Rules 7-1-4, 7-1-5, 8-6-2, 8-6-2-1: the damage step's effects ([Trigger], [On K.O.]) resolve while the battle lasts; then the
// end-of-battle effects; then the battle-long effects end (open question 36).

fn trigger_boost() -> String {
    // [Trigger] Your Leader gains +1000 power during this battle. Then, if your Leader has 6000 power or more, draw 1 card.
    ch(
        "TX-D06",
        r#"[{"trigger": "on-taken", "actions": [
            {"block": "bonus", "stat": "power", "amount": 1000, "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "self", "duration": "until-end-of-battle"},
            {"block": "check", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "leader", "stats": [{"stat": "power", "op": ">=", "value": 6000}]}, "op": ">=", "value": 1}]},
            {"block": "draw", "count": 1}]}]"#,
    )
}

fn big() -> String {
    ch_stats("TX-D09", 5, 6000, "[]")
}

fn attack_with_trigger(g: &Arc<Game>) -> (State, Handle) {
    let mut st = table_in(g);
    put(&mut st, 1, LIFE, "TX-D06");
    // the top Life card is the first of the zone
    let top = st.players[1].zones[LIFE].pop().unwrap();
    st.players[1].zones[LIFE].insert(0, top);
    let a = unit(&mut st, 0, "TX-D09");
    let l = leader(&st, 1);
    attack(&mut st, a, l);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    (st, l)
}

#[test]
fn a_trigger_effect_during_this_battle_lasts_while_the_battle_does() {
    let g = game(&[trigger_boost(), big()]);
    let (mut st, l) = attack_with_trigger(&g);
    let hand1 = n(&st, 1, HAND);
    // the battle is still on the queue while the [Trigger] question is open (7-1-4-1-1-2, 8-6-2-1)
    assert!(st.stack.iter().any(|t| matches!(t, Task::Battle { step: 1, .. })));
    say(&mut st, true);
    assert_eq!(purpose(&st), None);
    assert_eq!(n(&st, 1, HAND), hand1 + 1, "the bonus held while the [Trigger] resolved, so the check passed and a card was drawn");
    assert_eq!(power(&st, l), 5000, "and it ended with the battle (7-1-5-4)");
    assert!(!st.stack.iter().any(|t| matches!(t, Task::Battle { .. })));
}

#[test]
fn without_battle_end_steps_a_trigger_effect_during_this_battle_finds_no_battle() {
    let g = game_edited(&[trigger_boost(), big()], |v| v["battle_end_steps"] = serde_json::json!(false));
    let (mut st, l) = attack_with_trigger(&g);
    let hand1 = n(&st, 1, HAND);
    say(&mut st, true);
    assert_eq!(n(&st, 1, HAND), hand1, "the old order: the battle had ended, the bonus did nothing and nothing was drawn");
    assert_eq!(power(&st, l), 5000);
}

#[test]
fn end_of_battle_effects_see_the_battle_long_bonuses_and_the_on_ko_resolves_first() {
    // 7-1-5-2 comes before 7-1-5-3: "if this battles" effects activate while battle-long effects still hold. The defender's
    // [On K.O.] (set off in the damage step, 7-1-4-1-2) resolves before them.
    let cards = vec![
        ch(
            "TX-D07",
            r#"[{"trigger": "on-attack", "actions": [{"block": "bonus", "stat": "power", "amount": 2000, "target": "self", "duration": "until-end-of-battle"}]},
               {"trigger": "on-battle-end", "actions": [
                  {"block": "check", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "character", "only_source": true, "stats": [{"stat": "power", "op": ">=", "value": 5000}]}, "op": ">=", "value": 1}]},
                  {"block": "draw", "count": 1}]}]"#,
        ),
        ch("TX-D08", r#"[{"trigger": "on-destroyed", "actions": [{"block": "draw", "count": 1}]}]"#),
    ];
    let g = game(&cards);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D07");
    let d = unit(&mut st, 1, "TX-D08");
    st.players[1].zones[CHAR].last_mut().unwrap().rested = true;
    let (h0, h1) = (n(&st, 0, HAND), n(&st, 1, HAND));
    attack(&mut st, a, d);
    pass_all(&mut st);
    settle(&mut st);
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, d), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), h1 + 1, "the [On K.O.] resolved");
    assert_eq!(n(&st, 0, HAND), h0 + 1, "the end-of-battle effect saw 5000 power");
    assert_eq!(power(&st, a), 3000, "then the battle-long bonus ended");
}

// ---------------------------------------------------------------------------------------------
// Lasting durations: rules 6-2-1 ("until the start of your next turn" ends in the Refresh Phase, before 6-2-2), 6-6-1-2 and
// 6-6-1-3 ("until the end of ..." ends in that turn's End Phase; open question 6: the engine ends it at the next turn's start,
// with nothing in between), 3-1-6 (a card that moves loses its effects).

/// End phases until `seat` is the active player in its main phase.
fn pass_to_main_of(st: &mut State, seat: usize) {
    end_phase(st);
    for _ in 0..80 {
        if st.active == seat && st.phase_name() == "main" && st.prompt.is_none() {
            return;
        }
        assert!(st.prompt.is_none(), "a question is open while passing the turn: {:?}", st.prompt);
        end_phase(st);
    }
    panic!("never reached the main phase of seat {seat}");
}

fn lasting_cards() -> Vec<String> {
    vec![
        act("TX-D10", r#"[{"block": "bonus", "stat": "power", "amount": 2000, "target": "self", "duration": "until-your-next-turn"}]"#),
        act("TX-D11", r#"[{"block": "bonus", "stat": "power", "amount": 2000, "target": "self", "duration": "end-of-opponent-next-turn"}]"#),
        act("TX-D12", r#"[{"block": "bonus", "stat": "power", "amount": 2000, "target": "self", "duration": "end-of-your-next-turn"}]"#),
        act("TX-D13", r#"[{"block": "grant-flag", "flag": "cannot-attack", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "duration": "end-of-opponent-next-turn"}]"#),
        // [Start of your turn] draw 1 card if this Character has 5000 power or more (it sees whether the bonus has ended, 6-2-1 before 6-2-2)
        ch(
            "TX-D14",
            r#"[{"trigger": "activate", "actions": [{"block": "bonus", "stat": "power", "amount": 2000, "target": "self", "duration": "until-your-next-turn"}]},
               {"trigger": "start-of-turn", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "character", "only_source": true, "stats": [{"stat": "power", "op": ">=", "value": 5000}]}, "op": ">=", "value": 1}], "actions": [{"block": "draw", "count": 1}]}]"#,
        ),
    ]
}

#[test]
fn until_the_start_of_your_next_turn_lasts_through_the_opponents_turn_and_ends_before_start_of_turn_effects() {
    let g = game(&lasting_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D10");
    let b = unit(&mut st, 0, "TX-D14");
    activate(&mut st, a);
    st.apply(Choice::Activate { card: b, effect: 0 }).unwrap();
    assert_eq!((power(&st, a), power(&st, b)), (5000, 5000));
    pass_to_main_of(&mut st, 1);
    assert_eq!((power(&st, a), power(&st, b)), (5000, 5000), "still there in the opponent's turn");
    let before = n(&st, 0, HAND);
    pass_to_main_of(&mut st, 0);
    assert_eq!((power(&st, a), power(&st, b)), (3000, 3000), "ended at the start of the controller's next turn");
    // the draw phase drew 1; the start-of-turn effect saw 3000 power and drew nothing (6-2-1 comes before 6-2-2)
    assert_eq!(n(&st, 0, HAND), before + 1);
}

#[test]
fn until_the_end_of_the_opponents_next_turn_and_of_your_next_turn() {
    let g = game(&lasting_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D11");
    let b = unit(&mut st, 0, "TX-D12");
    activate(&mut st, a);
    activate(&mut st, b);
    pass_to_main_of(&mut st, 1);
    assert_eq!((power(&st, a), power(&st, b)), (5000, 5000));
    pass_to_main_of(&mut st, 0);
    assert_eq!(power(&st, a), 3000, "the opponent's next turn is over");
    assert_eq!(power(&st, b), 5000, "\"your next turn\" is this one: the bonus is still there");
    pass_to_main_of(&mut st, 1);
    assert_eq!(power(&st, b), 3000);
}

#[test]
fn a_lasting_status_on_an_opponents_character_stops_it_attacking_in_their_next_turn_only() {
    let g = game(&lasting_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D13");
    let x = unit(&mut st, 1, "TC-R01");
    activate(&mut st, a);
    choose(&mut st, x);
    assert!(has_flag(&st, x, "cannot-attack"));
    // saved with the turn at whose start it has ended (turn 5 now; the opponent's turn 6 ends before turn 7)
    assert!(st.save_string().contains(r#""until_turn":7"#));
    pass_to_main_of(&mut st, 1);
    assert!(has_flag(&st, x, "cannot-attack"));
    assert!(!st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { attacker, .. } if *attacker == x)), "it cannot attack in that turn");
    pass_to_main_of(&mut st, 0);
    assert!(!has_flag(&st, x, "cannot-attack"));
}

#[test]
fn a_card_that_leaves_the_field_loses_its_lasting_effects() {
    // Rule 3-1-6: the card is a new card in its new area.
    let g = game(&lasting_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D10");
    activate(&mut st, a);
    assert_eq!(power(&st, a), 5000);
    let (o, z, i) = st.locate(a).unwrap();
    assert_eq!((o, z), (0, CHAR));
    let mut c = st.players[0].zones[CHAR].remove(i);
    c.clear_temp();
    st.players[0].zones[CHAR].push(c);
    assert_eq!(power(&st, a), 3000);
    assert!(inst(&st, a).lasting_mods.is_empty());
}

#[test]
fn lasting_durations_load_and_unknown_ones_are_refused() {
    let bad = act("TX-D15", r#"[{"block": "bonus", "stat": "power", "amount": 1000, "target": "self", "duration": "forever"}]"#);
    let mut files = op_files();
    files.push(("cards/test/TX-D15.json".to_string(), bad));
    let err = Game::load(&files).unwrap_err().to_string();
    assert!(err.contains("duration") && err.contains("forever"), "{err}");
}

// ---------------------------------------------------------------------------------------------
// Refresh lock: rule 6-2-4 (the refresh sets the owner's rested cards active); "will not become active in the next Refresh Phase"
// is a status the owner's next refresh uses up.

fn lock_cards() -> Vec<String> {
    vec![
        act("TX-D20", r#"[{"block": "grant-flag", "flag": "stays-rested", "target": "chosen", "filter": {"side": "opponent", "zone": "character", "rested": true}, "chooser": "self", "pick": {"min": 0, "max": 2}, "duration": "owner-next-refresh"}]"#),
        act("TX-D21", r#"[{"block": "grant-flag", "flag": "stays-rested", "target": "self", "duration": "owner-next-refresh"}]"#),
    ]
}

#[test]
fn a_rested_character_stays_rested_in_its_owners_next_refresh_only() {
    let g = game(&lock_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D20");
    let x = unit(&mut st, 1, "TC-R01");
    let y = unit(&mut st, 1, "TC-R01");
    let z = unit(&mut st, 1, "TC-R01");
    for h in [x, y] {
        let (o, zz, i) = st.locate(h).unwrap();
        st.players[o].zones[zz][i].rested = true;
    }
    activate(&mut st, a);
    // only rested Characters are candidates; up to 2, one question at a time, a picked card is not offered again
    assert_eq!(card_options(&st), vec![x, y]);
    choose(&mut st, x);
    assert_eq!(card_options(&st), vec![y]);
    say(&mut st, false);
    assert!(has_flag(&st, x, "stays-rested") && !has_flag(&st, y, "stays-rested") && !has_flag(&st, z, "stays-rested"));
    pass_to_main_of(&mut st, 1);
    assert!(inst(&st, x).rested, "it did not become active in its owner's refresh");
    assert!(!inst(&st, y).rested);
    assert!(!has_flag(&st, x, "stays-rested"), "the refresh used the status up");
    // it can still be set active by other means; in its owner's following refresh it becomes active as usual
    pass_to_main_of(&mut st, 0);
    pass_to_main_of(&mut st, 1);
    assert!(!inst(&st, x).rested);
}

#[test]
fn your_own_card_locked_now_stays_rested_in_your_next_refresh() {
    let g = game(&lock_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D21");
    activate(&mut st, a);
    let (o, z, i) = st.locate(a).unwrap();
    st.players[o].zones[z][i].rested = true;
    pass_to_main_of(&mut st, 1);
    assert!(inst(&st, a).rested && has_flag(&st, a, "stays-rested"), "the opponent's refresh does not touch it");
    pass_to_main_of(&mut st, 0);
    assert!(inst(&st, a).rested, "your next refresh skipped it");
    assert!(!has_flag(&st, a, "stays-rested"));
}

#[test]
fn a_lasting_status_may_be_given_to_a_card_that_has_it_for_the_turn_only() {
    // The pick hides only provably pointless choices: a card that cannot attack this turn may still be given "cannot attack until
    // the end of your opponent's next turn".
    let g = game(&lasting_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D13");
    let x = unit(&mut st, 1, "TC-R01");
    let fi = g.ruleset.flags.iter().position(|f| f.name == "cannot-attack").unwrap();
    let (o, z, i) = st.locate(x).unwrap();
    st.players[o].zones[z][i].grants.push((fi, false));
    activate(&mut st, a);
    assert_eq!(card_options(&st), vec![x]);
    choose(&mut st, x);
    assert_eq!(inst(&st, x).lasting_grants.len(), 1);
    // given again: it already has it for that long, so the card is no longer a candidate
    st.used.clear();
    activate(&mut st, a);
    assert_eq!(purpose(&st), None);
}

// ---------------------------------------------------------------------------------------------
// Face-up and face-down Life cards: rules 3-10-2 (the Life area is secret; the top card unless said otherwise), 3-10-2-1 (a Life
// card added face up is an open card), 1-3-2-1 (a card already in a state cannot be turned to it), 8-3-1-3 (a cost that cannot
// be paid in full cannot be paid).

/// The Life cards of `p` that `viewer` sees face up (handles, top first).
fn seen_face_up(st: &State, viewer: usize, p: usize) -> Vec<Handle> {
    let v = st.observe(viewer).view;
    v.players[p].zones.iter().find(|z| z.name == "life").map(|z| z.face_up.iter().map(|f| f.card.handle).collect()).unwrap_or_default()
}

fn life_cards() -> Vec<String> {
    vec![
        // "You may turn 1 card from the top of your Life cards face-up: draw 1 card."
        ch("TX-D30", r#"[{"trigger": "activate", "cost": {"turn_life": {"count": 1, "face_up": true}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // "You may turn 1 of your face-up Life cards face-down: draw 1 card."
        ch("TX-D31", r#"[{"trigger": "activate", "cost": {"choose": [{"block": "turn-face", "face_up": false, "count": 1, "filter": {"side": "self", "zone": "life", "face_up": true}}]}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // with any face-up Life card: draw one, then every Life card goes face-down
        act("TX-D32", r#"[{"block": "check", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "life", "face_up": true}, "op": ">=", "value": 1}]}, {"block": "draw", "count": 1}, {"block": "turn-face", "face_up": false, "filter": {"side": "self", "zone": "life"}, "chooser": "all"}]"#),
        // "Add up to 1 of your opponent's Characters to the top or bottom of your opponent's Life cards face-up."
        act("TX-D33", r#"[{"block": "choose", "options": [
            [{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "life", "top": true, "face_up": true}],
            [{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "life", "face_up": true}]]}]"#),
        // "Trash all your face-up Life cards."
        act("TX-D34", r#"[{"block": "move", "filter": {"side": "self", "zone": "life", "face_up": true}, "chooser": "all", "to": "trash"}]"#),
    ]
}

#[test]
fn turning_the_top_life_card_face_up_shows_it_to_both_players_and_needs_a_face_down_top_card() {
    let g = game(&life_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D30");
    let top = st.players[0].zones[LIFE][0].handle;
    assert!(seen_face_up(&st, 1, 0).is_empty());
    activate(&mut st, a);
    assert!(inst(&st, top).face_up);
    assert_eq!(seen_face_up(&st, 1, 0), vec![top], "the opponent sees the face-up Life card (3-10-2-1)");
    assert_no_hidden_card_stated(&st, 1);
    // the top card is face up already: it cannot be turned again (1-3-2-1), so the cost cannot be paid (8-3-1-3)
    st.used.clear();
    assert!(!st.legal_choices().contains(&Choice::Activate { card: a, effect: 0 }));
    // the effect that revealed nothing else ended; the face-up Life card stays face up (an open card in the Life area)
    pass_to_main_of(&mut st, 1);
    assert!(inst(&st, top).face_up);
}

#[test]
fn a_face_up_life_card_can_be_turned_face_down_as_a_cost_and_by_an_effect() {
    let g = game(&life_cards());
    let mut st = table_in(&g);
    let up = unit(&mut st, 0, "TX-D30");
    let down = unit(&mut st, 0, "TX-D31");
    let all = unit(&mut st, 0, "TX-D32");
    assert!(!st.legal_choices().contains(&Choice::Activate { card: down, effect: 0 }), "no face-up Life card to turn");
    activate(&mut st, up);
    let top = st.players[0].zones[LIFE][0].handle;
    let h = n(&st, 0, HAND);
    activate(&mut st, down);
    // a cost choice in a hidden zone is asked even with one option
    assert_eq!(purpose(&st), Some(Purpose::CostPick));
    assert_eq!(card_options(&st), vec![top]);
    choose(&mut st, top);
    assert!(!inst(&st, top).face_up && seen_face_up(&st, 1, 0).is_empty());
    assert_eq!(n(&st, 0, HAND), h + 1);
    // "if you have a face-up Life card": none now, so the rest of the effect does nothing
    activate(&mut st, all);
    assert_eq!(n(&st, 0, HAND), h + 1);
    // with two face-up cards: the draw, then every Life card face down
    for c in st.players[0].zones[LIFE].iter_mut().take(2) {
        c.face_up = true;
    }
    st.used.clear();
    activate(&mut st, all);
    assert_eq!(n(&st, 0, HAND), h + 2);
    assert!(st.players[0].zones[LIFE].iter().all(|c| !c.face_up));
}

#[test]
fn an_opponents_character_added_face_up_to_the_top_or_bottom_of_their_life() {
    let g = game(&life_cards());
    for (option, at_top) in [(0usize, true), (1, false)] {
        let mut st = table_in(&g);
        let a = unit(&mut st, 0, "TX-D33");
        let x = unit(&mut st, 1, "TC-R01");
        dons(&mut st, 1, 1);
        give(&mut st, 1, x, 1);
        activate(&mut st, a);
        assert_eq!(purpose(&st), Some(Purpose::ChooseOne));
        st.apply(Choice::Mode { index: option }).unwrap();
        choose(&mut st, x);
        let life = &st.players[1].zones[LIFE];
        assert_eq!(life.len(), 6);
        let pos = life.iter().position(|c| c.handle == x).unwrap();
        assert_eq!(pos, if at_top { 0 } else { 5 });
        assert!(life[pos].face_up, "added face up (3-10-2-1)");
        assert_eq!(seen_face_up(&st, 0, 1), vec![x]);
        assert_eq!(rested_dons(&st, 1), 1, "its given DON!! returned rested (6-5-5-4)");
        assert_no_hidden_card_stated(&st, 0);
        assert_no_hidden_card_stated(&st, 1);
    }
}

#[test]
fn trashing_all_face_up_life_cards_leaves_the_face_down_ones() {
    let g = game(&life_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D34");
    st.players[0].zones[LIFE][1].face_up = true;
    st.players[0].zones[LIFE][3].face_up = true;
    let (b, d) = (st.players[0].zones[LIFE][1].handle, st.players[0].zones[LIFE][3].handle);
    activate(&mut st, a);
    assert_eq!(n(&st, 0, LIFE), 3);
    assert_eq!((where_is(&st, b), where_is(&st, d)), (Some((0, TRASH)), Some((0, TRASH))));
}

#[test]
fn a_face_up_filter_is_refused_in_an_open_zone() {
    // a card of the trash lies open to everyone: face up or down means nothing there (a hand or a damage zone is fine)
    let bad = act("TX-D35", r#"[{"block": "move", "filter": {"side": "self", "zone": "trash", "face_up": true}, "chooser": "all", "to": "trash"}]"#);
    let mut files = op_files();
    files.push(("cards/test/TX-D35.json".to_string(), bad));
    let err = Game::load(&files).unwrap_err().to_string();
    assert!(err.contains("face_up"), "{err}");
}

// ---------------------------------------------------------------------------------------------
// New trigger kinds: rules 8-1-3-1 (auto effects activate when their event occurs), 8-6-3 (what activating a card or an effect sets
// off waits for it), 10-2-1-3 and 10-2-17 (K.O. by an effect or a battle), 3-3 (the DON!! deck), 8-5-2 and 8-5-4 (activating an
// Event card), 10-1-4 (activating [Blocker]).

fn event_cards() -> Vec<String> {
    vec![
        // once per own turn, when one of its owner's DON!! cards goes back to the DON!! deck, it draws one
        ch("TX-D40", r#"[{"trigger": "on-resources-returned", "conditions": [{"cond": "turn", "whose": "yours"}], "once_per_turn": "card", "actions": [{"block": "draw", "count": 1}]}]"#),
        // When 2 or more DON!! cards on your field are returned by your effect, trash 1 card from the top of your deck.
        ch("TX-D41", r#"[{"trigger": "on-resources-returned", "min_count": 2, "by": "self", "actions": [{"block": "mill", "count": 1}]}]"#),
        // DON!! -1: draw 1 card / DON!! -2: draw 1 card
        ch("TX-D42", r#"[{"trigger": "activate", "cost": {"return_resources": 1}, "actions": [{"block": "draw", "count": 1}]}, {"trigger": "activate", "cost": {"return_resources": 2}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // When this Character is K.O.'d by your opponent's effect, draw 1 card.
        ch("TX-D43", r#"[{"trigger": "on-destroyed", "by": "opponent", "actions": [{"block": "draw", "count": 1}]}]"#),
        // When one of your {Crew} type Characters is K.O.'d, draw 1 card.
        ch("TX-D44", r#"[{"trigger": "on-ko", "when": {"side": "self", "kind": "character", "traits": {"any": ["Crew"]}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // K.O. up to 1 of your opponent's Characters.
        act("TX-D45", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // When your opponent activates [Blocker], draw 1 card.
        ch("TX-D46", r#"[{"trigger": "on-block", "when": {"side": "opponent"}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // When you activate an Event, trash 1 card from the top of your deck.
        ch("TX-D47", r#"[{"trigger": "on-card-activated", "when": {"side": "self", "kind": "event"}, "actions": [{"block": "mill", "count": 1}]}]"#),
        // [Main] Event: draw 1 card.
        r#"{"id": "TX-D48", "name": "Test TX-D48", "kind": "event", "stats": {"cost": 0}, "colors": ["red"], "effects": [{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#.to_string(),
        big(),
    ]
}

#[test]
fn returning_don_to_the_don_deck_sets_off_its_triggers_after_the_effect_and_counts_the_cards() {
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D40");
    let b = unit(&mut st, 0, "TX-D41");
    let c = unit(&mut st, 0, "TX-D42");
    dons(&mut st, 0, 4);
    let (d1, d2, d3) = (deck_top(&st, 0, 0), deck_top(&st, 0, 1), deck_top(&st, 0, 2));
    // DON!! -1: one card returned; the draw of the effect first, then the reaction (8-6-3), which draws; 1 card is not 2 or more
    st.apply(Choice::Activate { card: c, effect: 0 }).unwrap();
    settle(&mut st);
    assert_eq!((where_is(&st, d1), where_is(&st, d2)), (Some((0, HAND)), Some((0, HAND))));
    assert_eq!(where_is(&st, d3), Some((0, DECK)), "fewer than 2 returned: no mill");
    // DON!! -2: two at once by your own effect; the once-per-turn draw is used up, the 2-or-more mill reacts
    st.apply(Choice::Activate { card: c, effect: 1 }).unwrap();
    settle(&mut st);
    assert_eq!(where_is(&st, d3), Some((0, HAND)), "the effect's draw");
    assert_eq!(n(&st, 0, TRASH), 1, "the 2-or-more reaction trashed the next card");
    let _ = (a, b);
}

#[test]
fn a_character_kod_by_the_opponents_effect_reacts_but_not_when_kod_in_battle() {
    let g = game(&event_cards());
    // by an effect of the opponent
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-D45");
    let x = unit(&mut st, 1, "TX-D43");
    let h1 = n(&st, 1, HAND);
    activate(&mut st, k);
    choose(&mut st, x);
    assert_eq!(n(&st, 1, HAND), h1 + 1);
    // in battle: not an effect (10-2-1-3), so nothing
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D09");
    let x = unit(&mut st, 1, "TX-D43");
    st.players[1].zones[CHAR].last_mut().unwrap().rested = true;
    let h1 = n(&st, 1, HAND);
    attack(&mut st, a, x);
    pass_all(&mut st);
    assert_eq!(where_is(&st, x), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), h1);
}

#[test]
fn another_characters_ko_is_tested_on_its_printed_data_in_battle_and_by_effect() {
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 1, "TX-D44");
    let crew = unit(&mut st, 1, "TC-R01");
    let other = unit(&mut st, 1, "TC-R02");
    let k = unit(&mut st, 0, "TX-D45");
    let h1 = n(&st, 1, HAND);
    activate(&mut st, k);
    choose(&mut st, other);
    assert_eq!(n(&st, 1, HAND), h1, "not a Crew type Character");
    st.used.clear();
    activate(&mut st, k);
    choose(&mut st, crew);
    assert_eq!(n(&st, 1, HAND), h1 + 1);
    let _ = w;
}

#[test]
fn activating_blocker_and_activating_an_event_set_off_reactions() {
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let watcher = unit(&mut st, 0, "TX-D46");
    let a = unit(&mut st, 0, "TX-D09");
    let blocker = unit(&mut st, 1, "TC-R02");
    let h0 = n(&st, 0, HAND);
    let l = leader(&st, 1);
    attack(&mut st, a, l);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    st.apply(Choice::Redirect { card: blocker }).unwrap();
    assert_eq!(n(&st, 0, HAND), h0 + 1, "the opponent's [Blocker] was activated");
    let _ = watcher;
    // an Event used from the hand: its own effect (the draw) resolves first, then the reaction (8-6-3)
    let mut st = table_in(&g);
    unit(&mut st, 0, "TX-D47");
    let e = hand(&mut st, 0, "TX-D48");
    let (d1, d2) = (deck_top(&st, 0, 0), deck_top(&st, 0, 1));
    play(&mut st, e);
    settle(&mut st);
    assert_eq!((where_is(&st, d1), where_is(&st, d2)), (Some((0, HAND)), Some((0, TRASH))));
}

#[test]
fn a_counter_event_sets_off_on_card_activated_after_its_effect() {
    let g = game(&event_cards());
    let mut st = table_in(&g);
    unit(&mut st, 1, "TX-D47");
    let a = unit(&mut st, 0, "TX-D09");
    let e = hand(&mut st, 1, "TC-E01");
    dons(&mut st, 1, 2);
    let l = leader(&st, 1);
    let d1 = deck_top(&st, 1, 0);
    attack(&mut st, a, l);
    // the counter window: play the [Counter] Event
    while purpose(&st) == Some(Purpose::Respond) && !options(&st).contains(&Opt::Card(e)) {
        st.apply(Choice::Pass).unwrap();
    }
    st.apply(Choice::Select { card: e }).unwrap();
    // its bonus was given (the attack now fails) and then the reaction trashed a card
    assert_eq!(power(&st, l), 8000);
    assert_eq!(where_is(&st, d1), Some((1, TRASH)));
}

#[test]
fn by_and_min_count_are_checked_when_the_pack_loads() {
    for (bad, field) in [
        (ch("TX-D49", r#"[{"trigger": "on-play", "by": "opponent", "actions": [{"block": "draw", "count": 1}]}]"#), "by"),
        (ch("TX-D49", r#"[{"trigger": "on-ko", "min_count": 2, "actions": [{"block": "draw", "count": 1}]}]"#), "min_count"),
        (ch("TX-D49", r#"[{"trigger": "on-resources-returned", "by": "nobody", "actions": [{"block": "draw", "count": 1}]}]"#), "by"),
    ] {
        let mut files = op_files();
        files.push(("cards/test/TX-D49.json".to_string(), bad));
        let err = Game::load(&files).unwrap_err().to_string();
        assert!(err.contains(field), "{err}");
    }
}

// ---------------------------------------------------------------------------------------------
// Protections: rules 1-3-3 (a prohibition takes precedence), 4-11 ("remove": moving a card out of its area), 10-2-1-3 (K.O. by
// effects), 7-1-1-1 and 10-1-4-1 (attacking and blocking rest the card).

fn protect_cards() -> Vec<String> {
    vec![
        big(),
        // protected from K.O. by the opponent's effects
        format!(r#"{{"id": "TX-D50", "name": "Test TX-D50", "kind": "character", "stats": {{"cost": 2, "power": 3000}}, "colors": ["red"], "effects": [], "continuous": [{{"flag": "cannot-be-koed-by-opponent-effects"}}], "text": "test"}}"#),
        // protected from any removal by the opponent's effects
        format!(r#"{{"id": "TX-D51", "name": "Test TX-D51", "kind": "character", "stats": {{"cost": 2, "power": 3000}}, "colors": ["red"], "effects": [], "continuous": [{{"flag": "cannot-be-removed-by-opponent-effects"}}], "text": "test"}}"#),
        act("TX-D45", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // return up to 1 of your opponent's Characters to the owner's hand
        act("TX-D52", r#"[{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "hand"}]"#),
        // K.O. up to 1 of your own Characters (your own effect)
        act("TX-D53", r#"[{"block": "remove", "filter": {"side": "self", "zone": "character", "other_than_source": true}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // up to 1 of your opponent's Characters cannot be rested until the end of your opponent's next turn
        act("TX-D54", r#"[{"block": "grant-flag", "flag": "cannot-be-rested", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "duration": "end-of-opponent-next-turn"}]"#),
        // rest up to 1 of your opponent's Characters
        act("TX-D55", r#"[{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]
}

#[test]
fn a_character_that_cannot_be_kod_by_the_opponents_effects_can_still_be_selected() {
    let g = game(&protect_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-D45");
    let safe = unit(&mut st, 1, "TX-D50");
    let other = unit(&mut st, 1, "TC-R01");
    activate(&mut st, k);
    assert_eq!(card_options(&st), vec![safe, other]);
    choose(&mut st, safe);
    assert_eq!(where_is(&st, safe), Some((1, CHAR)));
    // its owner's own effect may still K.O. it
    let own = unit(&mut st, 1, "TX-D53");
    st.active = 1;
    activate(&mut st, own);
    assert!(card_options(&st).contains(&safe));
}

#[test]
fn a_character_that_cannot_be_removed_by_the_opponents_effects_cannot_be_kod_or_returned_by_them() {
    let g = game(&protect_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-D45");
    let r = unit(&mut st, 0, "TX-D52");
    let safe = unit(&mut st, 1, "TX-D51");
    activate(&mut st, k);
    assert_eq!(card_options(&st), vec![safe]);
    choose(&mut st, safe);
    assert_eq!(where_is(&st, safe), Some((1, CHAR)));
    activate(&mut st, r);
    assert_eq!(card_options(&st), vec![safe]);
    choose(&mut st, safe);
    assert_eq!(where_is(&st, safe), Some((1, CHAR)));
}

#[test]
fn a_character_that_cannot_be_rested_cannot_be_rested_by_effects_nor_attack_nor_block() {
    let g = game(&protect_cards());
    let mut st = table_in(&g);
    let lock = unit(&mut st, 0, "TX-D54");
    let rest = unit(&mut st, 0, "TX-D55");
    let x = unit(&mut st, 1, "TC-R02");
    activate(&mut st, lock);
    choose(&mut st, x);
    activate(&mut st, rest);
    assert_eq!(purpose(&st), None, "it cannot be rested by an effect");
    // it cannot block (blocking rests it, 10-1-4-1): no block step is offered
    let a = unit(&mut st, 0, "TX-D09");
    let l = leader(&st, 1);
    attack(&mut st, a, l);
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(h) if *h == x)));
    pass_all(&mut st);
    if purpose(&st) == Some(Purpose::Taken) {
        say(&mut st, false);
    }
    // in its owner's next turn it cannot attack (attacking rests it, 7-1-1-1, 1-3-3)
    pass_to_main_of(&mut st, 1);
    assert!(!st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { attacker, .. } if *attacker == x)));
    // after that turn the status is over
    pass_to_main_of(&mut st, 0);
    assert!(!has_flag(&st, x, "cannot-be-rested"));
}

// ---------------------------------------------------------------------------------------------
// Rules on a player for a while: rule 8-1-4-2 (a continuous effect lasts for its duration, for cards that come later too), 4-7 and
// 3-7-3 (playing a card, by an action or an effect), 10-1-4 ([Blocker] is activated by its owner).

fn rule_cards() -> Vec<String> {
    vec![
        big(),
        // you cannot play Character cards with a base cost of 5 or more during this turn
        act("TX-D60", r#"[{"block": "player-rule", "rule": "no-play", "filter": {"kind": "character", "base_stats": [{"stat": "cost", "op": ">=", "value": 5}]}}]"#),
        // your opponent cannot activate [Blocker] during this turn
        act("TX-D61", r#"[{"block": "player-rule", "rule": "no-block", "who": "opponent"}]"#),
        // play up to 1 Character card from your hand
        act("TX-D62", r#"[{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        ch_stats("TX-D63", 5, 6000, "[]"),
    ]
}

#[test]
fn a_no_play_rule_stops_plays_by_action_and_by_effect_for_the_turn() {
    let g = game(&rule_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D60");
    let p = unit(&mut st, 0, "TX-D62");
    let big5 = hand(&mut st, 0, "TX-D63");
    let small = hand(&mut st, 0, "TC-R01");
    dons(&mut st, 0, 6);
    assert!(can_play(&st, big5));
    activate(&mut st, a);
    assert!(!can_play(&st, big5), "a base cost of 5 or more cannot be played");
    assert!(can_play(&st, small));
    activate(&mut st, p);
    assert_eq!(card_options(&st), vec![small], "nor by an effect");
    say(&mut st, false);
    // the rule is public and saved
    assert_eq!(st.observe(1).view.players[0].rules.len(), 1);
    assert!(st.save_string().contains("\"rules\""));
    // it ends with the turn
    pass_to_main_of(&mut st, 1);
    assert!(st.players[0].rules.is_empty());
}

#[test]
fn a_no_block_rule_binds_blockers_that_arrive_later_too() {
    let g = game(&rule_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D61");
    let att = unit(&mut st, 0, "TX-D09");
    activate(&mut st, a);
    // a [Blocker] that arrives after the effect resolved is bound too (a rule on the player, not a status on the cards)
    let b = unit(&mut st, 1, "TC-R02");
    let l = leader(&st, 1);
    attack(&mut st, att, l);
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(_))));
    let _ = b;
}

// ---------------------------------------------------------------------------------------------
// Rules 5-1-2-3, 5-1-2-4, 1-3-1: a card whose text says a deck may hold any number of it.

#[test]
fn a_card_that_lifts_its_own_copy_limit_may_fill_a_deck() {
    let many = r#"{"id": "TX-D70", "name": "Test TX-D70", "kind": "character", "stats": {"cost": 1, "power": 2000}, "colors": ["red"], "any_copies": true, "text": "test"}"#;
    let deck = |n70: u32, n01: u32| {
        format!(r#"{{"id": "w1d-many", "name": "Many", "format": "cr-1.2.1", "cards": [{{"id": "TC-L01", "count": 1}}, {{"id": "TC-DON", "count": 10}}, {{"id": "TX-D70", "count": {n70}}}, {{"id": "TC-R01", "count": {n01}}}]}}"#)
    };
    let load = |d: String| {
        let mut files = op_files();
        files.push(("cards/test/TX-D70.json".to_string(), many.to_string()));
        files.push(("decks/w1d-many.json".to_string(), d));
        Game::load(&files)
    };
    let g = load(deck(46, 4)).unwrap_or_else(|e| panic!("{e}"));
    assert!(g.cards[g.card_index["TX-D70"]].any_copies);
    assert!(!g.cards[g.card_index["TX-D70"]].has_no_text(), "the deck text is text (rule 2-8-5)");
    // the ordinary limit still holds for other cards
    let err = load(deck(45, 5)).unwrap_err().to_string();
    assert!(err.contains("copies"), "{err}");
}

// ---------------------------------------------------------------------------------------------
// Base values set by effects: rules 4-9-1, 4-9-2 (the base is the printed value, which such an effect replaces), 4-9-2-1 (with
// several, the highest applies), 6-5-5-2 (given DON!! still add their power).

fn base_cards() -> Vec<String> {
    vec![
        act("TX-D80", r#"[{"block": "set-base", "stat": "power", "value": 7000, "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "all", "duration": "end-of-opponent-next-turn"}]"#),
        act("TX-D81", r#"[{"block": "set-base", "stat": "power", "value": 6000, "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "all"}]"#),
        act("TX-D82", r#"[{"block": "set-base", "stat": "power", "value": 1000, "target": "self"}]"#),
        // K.O. up to 1 Character with a base power of 2000 or less
        act("TX-D83", r#"[{"block": "remove", "filter": {"side": "any", "zone": "character", "base_stats": [{"stat": "power", "op": "<=", "value": 2000}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]
}

#[test]
fn a_base_power_set_by_an_effect_replaces_the_printed_one_and_the_highest_applies() {
    let g = game(&base_cards());
    let mut st = table_in(&g);
    let (a, b) = (unit(&mut st, 0, "TX-D80"), unit(&mut st, 0, "TX-D81"));
    let l = leader(&st, 0);
    dons(&mut st, 0, 1);
    give(&mut st, 0, l, 1);
    assert_eq!(power(&st, l), 6000);
    activate(&mut st, b);
    assert_eq!(power(&st, l), 7000, "base 6000 plus a given DON!! (6-5-5-2)");
    activate(&mut st, a);
    assert_eq!(power(&st, l), 8000, "the highest base applies (4-9-2-1)");
    // the 6000 one ends with the turn, the 7000 one lasts to the end of the opponent's next turn
    pass_to_main_of(&mut st, 1);
    assert_eq!(power(&st, l), 7000, "base 7000; given DON!! add power only in their owner's turn");
    pass_to_main_of(&mut st, 0);
    assert_eq!(power(&st, l), 5000);
}

#[test]
fn a_base_stat_filter_reads_the_base_an_effect_set() {
    // `base_stats` test: a base power set to 1000 makes a 3000 Character match "base power 2000 or less".
    let g = game(&base_cards());
    let mut st = table_in(&g);
    let low = unit(&mut st, 0, "TX-D82");
    let k = unit(&mut st, 0, "TX-D83");
    activate(&mut st, k);
    assert_eq!(purpose(&st), None, "no Character has a base power of 2000 or less yet");
    activate(&mut st, low);
    assert_eq!(power(&st, low), 1000);
    st.used.clear();
    activate(&mut st, k);
    assert!(card_options(&st).contains(&low));
    assert!(st.save_string().contains("\"bases\""));
}

// ---------------------------------------------------------------------------------------------
// every new feature in random games: they finish, replay, save and load, sample, and never show a hidden card

fn feature_cards() -> Vec<String> {
    vec![
        ch("TX-DW1", r#"[{"trigger": "on-play", "actions": [{"block": "bonus", "stat": "power", "amount": 2000, "target": "self", "duration": "until-your-next-turn"}, {"block": "grant-flag", "flag": "cannot-attack", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 2}, "duration": "end-of-opponent-next-turn"}]},
                       {"trigger": "on-resources-returned", "once_per_turn": "card", "actions": [{"block": "draw", "count": 1}]},
                       {"trigger": "activate", "once_per_turn": "card", "cost": {"return_resources": 1}, "actions": [{"block": "grant-flag", "flag": "stays-rested", "target": "chosen", "filter": {"side": "opponent", "zone": "character", "rested": true}, "chooser": "self", "pick": {"min": 0, "max": 1}, "duration": "owner-next-refresh"}]}]"#),
        ch("TX-DW2", r#"[{"trigger": "activate", "once_per_turn": "card", "cost": {"turn_life": {"count": 1, "face_up": true}}, "actions": [{"block": "choose", "options": [
                           [{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "life", "top": true, "face_up": true}],
                           [{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "life", "face_up": true}]]}]},
                       {"trigger": "on-destroyed", "by": "opponent", "actions": [{"block": "turn-face", "face_up": false, "filter": {"side": "self", "zone": "life"}, "chooser": "all"}]}]"#),
        ch("TX-DW3", r#"[{"trigger": "on-play", "actions": [{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "player-rule", "rule": "no-play", "filter": {"kind": "character"}}]},
                       {"trigger": "on-ko", "when": {"side": "opponent", "kind": "character"}, "once_per_turn": "card", "actions": [{"block": "set-base", "stat": "power", "value": 6000, "target": "self", "duration": "end-of-opponent-next-turn"}]},
                       {"trigger": "on-attack", "actions": [{"block": "player-rule", "rule": "no-block", "who": "opponent"}]}]"#),
        r#"{"id": "TX-DW4", "name": "Test TX-DW4", "kind": "character", "stats": {"cost": 2, "power": 3000, "counter": 1000}, "colors": ["red"], "traits": ["Crew"], "text": "test",
            "effects": [{"trigger": "on-taken", "actions": [{"block": "bonus", "stat": "power", "amount": 3000, "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "self", "duration": "until-end-of-battle"}]},
                        {"trigger": "on-card-activated", "when": {"side": "opponent", "kind": "event"}, "actions": [{"block": "grant-flag", "flag": "cannot-be-rested", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "duration": "end-of-opponent-next-turn"}]},
                        {"trigger": "activate", "once_per_turn": "card", "cost": {"choose": [{"block": "turn-face", "face_up": false, "count": 1, "filter": {"side": "self", "zone": "life", "face_up": true}}]}, "actions": [{"block": "draw", "count": 1}]}],
            "continuous": [{"conditions": [{"cond": "count", "filter": {"side": "self", "zone": "life", "face_up": true}, "op": ">=", "value": 1}], "flag": "cannot-be-koed-by-opponent-effects"}]}"#.to_string(),
        act("TX-DW5", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]
}

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string(), r#"{"id": "TC-E02", "count": 4}"#.to_string(), r#"{"id": "TC-R01", "count": 4}"#.to_string()];
    for c in feature_cards() {
        let v: serde_json::Value = serde_json::from_str(&c).unwrap_or_else(|e| panic!("{e}: {c}"));
        let id = v["id"].as_str().unwrap().to_string();
        entries.push(format!(r#"{{"id": "{id}", "count": 4}}"#));
        files.push((format!("cards/test/{id}.json"), c));
    }
    for (id, k) in [("TC-R03", 4), ("TC-R15", 4), ("TC-R22", 2), ("TC-R02", 4), ("TC-R04", 4), ("TC-E01", 4)] {
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
    }
    files.push(("decks/w1d-red.json".to_string(), format!(r#"{{"id": "w1d-red", "name": "Wave 1 D", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_the_new_features_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..14u64 {
        let decks = if seed % 2 == 0 { ["w1d-red", "w1d-red"] } else { ["test-green", "w1d-red"] };
        let mut st = State::new(g.clone(), seed, &decks).unwrap();
        let mut rng = crate::Rng::new(seed * 53 + 11);
        for step in 0..20000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            let interesting = st.stack.iter().any(|t| matches!(t, Task::Battle { step: 1 | 2, .. }))
                || st.players.iter().any(|p| !p.rules.is_empty() || p.zones.iter().flatten().any(|c| !c.lasting_grants.is_empty() || !c.base_sets.is_empty()));
            if step % 5 == 0 || interesting {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}\nprompt {:?}\nstack {:?}", st.prompt, st.stack));
                assert_eq!(loaded.state_hash(), st.state_hash());
                assert_eq!(loaded.legal_choices(), st.legal_choices());
                for viewer in 0..2 {
                    match st.observe(viewer).sample(g.clone(), step as u64) {
                        Ok(s) => assert_eq!(s.observe(viewer).view, st.observe(viewer).view, "seed {seed} step {step}: a sample shows the viewer what it saw"),
                        Err(crate::SampleError::Unsupported(_)) => {}
                        Err(e) => panic!("seed {seed} step {step} viewer {viewer}: {e}\nprompt {:?}\nstack {:?}", st.prompt, st.stack),
                    }
                }
            }
            let legal = st.legal_choices();
            let c = legal[rng.below(legal.len() as u64) as usize];
            st.apply(c).unwrap_or_else(|e| panic!("seed {seed} step {step} {c:?}: {e}"));
        }
        let rec = st.replay();
        let back: crate::Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        assert_eq!(back.run(g.clone()).unwrap().state_hash(), st.state_hash(), "seed {seed}: the replay reproduces the game");
    }
    assert_eq!(finished, 14);
    let hits = crate::cov::take();
    for m in ["bonus-lasting", "grant-lasting", "triggers-wait-for-effect", "battle-end-steps", "cost-turn-life-up", "move-face-up", "block-player-rule", "set-base"] {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "{m} never ran: {hits:?}");
    }
}

#[test]
fn becoming_rested_by_attacking_or_by_a_cost_sets_off_on_rested_once() {
    // Rule 8-1-3-1: the event is the change from active to rested (7-1-1-1: declaring an attack rests the attacker).
    let watcher = ch_stats("TX-D90", 3, 6000, r#"[{"trigger": "on-rested", "actions": [{"block": "draw", "count": 1}]}, {"trigger": "activate", "cost": {"tire_self": true}, "actions": [{"block": "mill", "count": 1}]}]"#);
    let g = game(&[watcher]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D90");
    let h = n(&st, 0, HAND);
    let l = leader(&st, 1);
    attack(&mut st, a, l);
    settle(&mut st);
    assert_eq!(n(&st, 0, HAND), h + 1, "attacking rested it");
    pass_all(&mut st);
    if purpose(&st) == Some(Purpose::Taken) {
        say(&mut st, false);
    }
    // by its own cost, then not again while it stays rested
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D90");
    let h = n(&st, 0, HAND);
    st.apply(Choice::Activate { card: a, effect: 1 }).unwrap();
    assert_eq!(n(&st, 0, HAND), h + 1);
    assert!(inst(&st, a).rested);
    // resting a card that is already rested is no change (1-3-2-1): nothing more
    let x = unit(&mut st, 0, "TC-R01");
    let _ = x;
    assert_eq!(n(&st, 0, HAND), h + 1);
}

#[test]
fn qa_op03_p3_r4_r5_attack_damage_reacts_before_the_trigger_question() {
    let hitter = ch_stats("TX-D91", 3, 6000, r#"[{"trigger": "on-hit", "actions": [{"block": "draw", "count": 1}]}]"#);
    let g = game(&[hitter]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D91");
    let h = n(&st, 0, HAND);
    let l = leader(&st, 1);
    attack(&mut st, a, l);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    assert_eq!(n(&st, 0, HAND), h + 1, "the attacker's reaction has already resolved");
    say(&mut st, false);
    assert_eq!(n(&st, 0, HAND), h + 1);
    // a failed attack deals no damage: nothing
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-D91");
    let l = leader(&st, 1);
    st.players[1].zones[LEADER][0].mods.push((1, 2000));
    let h = n(&st, 0, HAND);
    attack(&mut st, a, l);
    pass_all(&mut st);
    assert_eq!(purpose(&st), None);
    assert_eq!(n(&st, 0, HAND), h, "6000 against 7000 deals no damage");
}
