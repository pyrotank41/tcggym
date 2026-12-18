//! the engine pieces for the provisional readings of open questions 51, 54, 66, 67, 70, 72, 98 and 99, proven on
//! **original** test cards (inline JSON, shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it
//! checks; no rules text is copied.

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
const ATTACK: usize = 2;

fn game(cards: &[String]) -> Arc<Game> {
    let refs: Vec<&str> = cards.iter().map(|s| s.as_str()).collect();
    with_cards(&refs)
}

fn card(id: &str, cost: i64, power: i64, effects: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "character", "stats": {{"cost": {cost}, "power": {power}, "counter": 1000}}, "colors": ["red"], "traits": ["Crew"], "effects": {effects}, "text": "test"}}"#)
}

fn ch(id: &str, effects: &str) -> String {
    card(id, 3, 3000, effects)
}

fn act(id: &str, actions: &str) -> String {
    ch(id, &format!(r#"[{{"trigger": "activate", "actions": {actions}}}]"#))
}

fn check(st: &State) {
    for viewer in 0..2 {
        assert_no_hidden_card_stated(st, viewer);
    }
}

/// The hand-built tables here do not hold the cards of a deck list, so they cannot be saved and loaded: only the hidden-card check runs on
/// them (saves, samples and replays are checked in the random games at the end).
fn round_trip(_g: &Arc<Game>, st: &State) {
    check(st);
}

/// Pass the rest of the turn until `seat` is the active player in its main phase.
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

/// Decline every [Trigger] question of the cards taken from a damage zone.
fn decline_triggers(st: &mut State) {
    for _ in 0..6 {
        if purpose(st) == Some(Purpose::Taken) {
            say(st, false);
        }
    }
}

fn activate(st: &mut State, card: Handle, effect: usize) {
    st.apply(Choice::Activate { card, effect }).unwrap_or_else(|e| panic!("activate: {e}"));
}

// ---------------------------------------------------------------------------------------------
// Open question 51 (provisional): a bonus or a keyword with no named duration lasts while the card stays on the field (rule 8-1-4-2).

fn while_cards() -> Vec<String> {
    vec![
        // [On Play] This Character gains +2000 power and [Rush]. (no duration named)
        ch(
            "TX-M01",
            r#"[{"trigger": "on-play", "actions": [{"block": "bonus", "stat": "power", "amount": 2000, "target": "self", "duration": "while-on-field"}, {"block": "grant-flag", "flag": "rush", "target": "self", "duration": "while-on-field"}]}]"#,
        ),
        act("TX-M0B", r#"[{"block": "move", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "hand"}]"#),
    ]
}

#[test]
fn a_bonus_and_a_keyword_without_a_duration_last_while_the_card_stays_on_the_field() {
    let g = game(&while_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 5);
    let h = hand(&mut st, 0, "TX-M01");
    play(&mut st, h);
    settle(&mut st);
    assert_eq!(power(&st, h), 5000);
    assert!(has_flag(&st, h, "rush"));
    round_trip(&g, &st);
    // a whole round later it still has both (nothing expires them)
    pass_until_main_of(&mut st, 1);
    pass_until_main_of(&mut st, 0);
    assert_eq!(power(&st, h), 5000, "the bonus did not end with the turn");
    assert!(has_flag(&st, h, "rush"));
    round_trip(&g, &st);
    // it leaves the field (rule 3-1-6: a new card when it comes back): the bonus and the keyword are gone
    let u = unit(&mut st, 0, "TX-M0B");
    activate(&mut st, u, 0);
    choose(&mut st, h);
    assert_eq!(where_is(&st, h), Some((0, HAND)));
    dons(&mut st, 0, 5);
    play(&mut st, h);
    settle(&mut st);
    // the on-play effect gave it again: exactly one bonus, not two
    assert_eq!(power(&st, h), 5000);
}

// ---------------------------------------------------------------------------------------------
// Open question 67 (provisional): "K.O. ... with a total cost of N or less" (no "up to"): the player may not stop while a card still fits
// (rule 8-4-4-1: choose as many as possible).

#[test]
fn qa_op17_p10_r2_a_pick_within_a_total_allows_empty_and_partial_subsets() {
    let g = game(&[act("TX-M02", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 60, "total": {"stat": "cost", "max": 4}}}]"#), card("TX-M0C", 3, 3000, "[]"), card("TX-M0D", 1, 1000, "[]"), card("TX-M0E", 1, 1000, "[]"), card("TX-M0F", 2, 1000, "[]")]);
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M02");
    let three = unit(&mut st, 1, "TX-M0C");
    let one_a = unit(&mut st, 1, "TX-M0D");
    let one_b = unit(&mut st, 1, "TX-M0E");
    let two = unit(&mut st, 1, "TX-M0F");
    activate(&mut st, k, 0);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let mut empty = st.clone();
    empty.apply(Choice::Answer { yes: false }).unwrap();
    assert_eq!(where_is(&empty, three), Some((1, CHAR)));
    choose(&mut st, three);
    // 3 of 4 used: only the cost-1 cards fit now
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let mut offered = card_options(&st);
    offered.sort_by_key(|h| h.0);
    assert_eq!(offered, vec![one_a, one_b]);
    let mut partial = st.clone();
    partial.apply(Choice::Answer { yes: false }).unwrap();
    assert_eq!(where_is(&partial, three), Some((1, TRASH)));
    assert_eq!(where_is(&partial, one_a), Some((1, CHAR)));
    round_trip(&g, &st);
    choose(&mut st, one_a);
    // the total is full: the selection ends by itself
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, three), Some((1, TRASH)));
    assert_eq!(where_is(&st, one_a), Some((1, TRASH)));
    assert_eq!(where_is(&st, one_b), Some((1, CHAR)));
    assert_eq!(where_is(&st, two), Some((1, CHAR)));
}

// ---------------------------------------------------------------------------------------------
// Rule 8-1-3-4: replacing damage and being rested; open question 66: no "you may"; two events in one replacement; open question 70.

fn replacement_cards() -> Vec<String> {
    vec![
        // trashing this card may replace damage to its owner
        ch("TX-M03", r#"[{"trigger": "instead-of-damage", "cost": {"move_self": {"to": "trash"}}, "actions": []}]"#),
        // the first K.O. by an opposing effect each turn is prevented, without asking
        ch("TX-M04", r#"[{"trigger": "instead-of-ko", "by": "opponent", "once_per_turn": "card", "required": true, "actions": []}]"#),
        // a removal by an opposing effect or any K.O. becomes: trash this card and draw one
        ch("TX-M05", r#"[{"trigger": "instead-of-ko", "or": {"trigger": "instead-of-leave", "by": "opponent"}, "required": true, "cost": {"move_self": {"to": "trash"}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Once Per Turn] If this Character would be K.O.'d or would be removed from the field by your opponent's effect, you may trash 1 card from your hand instead.
        ch("TX-M06", r#"[{"trigger": "instead-of-ko", "or": {"trigger": "instead-of-leave", "by": "opponent"}, "once_per_turn": "card", "cost": {"discard": {"count": 1}}, "actions": []}]"#),
        // If this Character would be rested by your opponent's Character's effect, you may rest 1 of your other Characters instead.
        ch(
            "TX-M07",
            r#"[{"trigger": "instead-of-rest", "by": "opponent", "by_card": {"side": "opponent", "kind": "character"}, "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "self", "zone": "character", "other_than_source": true}}]}, "actions": []}]"#,
        ),
        // [Activate: Main] K.O. up to 1 of your opponent's Characters; [Activate: Main] rest up to 1 of your opponent's Characters; [Activate: Main] return one
        ch(
            "TX-M08",
            r#"[{"trigger": "activate", "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]},
                {"trigger": "activate", "actions": [{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]},
                {"trigger": "activate", "actions": [{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "hand"}]},
                {"trigger": "activate", "actions": [{"block": "damage", "amount": 1, "who": "opponent"}]}]"#,
        ),
        // On hit: draw 1.
        card("TX-M09", 3, 6000, r#"[{"trigger": "on-hit", "actions": [{"block": "draw", "count": 1}]}]"#),
        // When you deal damage to your opponent's Life: draw 1.
        ch("TX-M0A", r#"[{"trigger": "on-damage-dealt", "actions": [{"block": "draw", "count": 1}]}]"#),
    ]
}

fn attack_the_leader(st: &mut State, attacker: Handle) {
    attack_leader(st, attacker, 1);
    pass_all(st);
}

#[test]
fn damage_may_be_replaced_as_a_whole_by_a_card_of_the_damaged_player() {
    // 8-1-3-4, 8-1-3-4-1 (may decline), 8-1-3-4-4 (the whole damage), 7-1-4-1-1 (damage to a Leader), 7-1-4-1-1-3 (Double Attack: damage of 2)
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let guard = unit(&mut st, 1, "TX-M03");
    let hitter = unit(&mut st, 0, "TX-M09");
    let life = n(&st, 1, LIFE);
    let hand0 = n(&st, 0, HAND);
    attack_the_leader(&mut st, hitter);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1, "the damaged player decides");
    round_trip(&g, &st);
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(purpose(&st), None);
    assert_eq!(n(&st, 1, LIFE), life, "no damage was taken");
    assert_eq!(where_is(&st, guard), Some((1, TRASH)), "the replacing action trashed the Character");
    assert_eq!(n(&st, 0, HAND), hand0, "no damage was dealt, so the attacker's on-hit effect did not activate");
    // declined: the damage is taken as usual, and the hit is a hit
    let guard2 = unit(&mut st, 1, "TX-M03");
    st.players[0].zones[CHAR].iter_mut().for_each(|c| c.rested = false);
    st.actions_this_turn = 0;
    attack_the_leader(&mut st, hitter);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, false);
    settle(&mut st);
    decline_triggers(&mut st);
    assert_eq!(n(&st, 1, LIFE), life - 1, "declined: the damage is taken");
    assert_eq!(where_is(&st, guard2), Some((1, CHAR)));
    assert_eq!(n(&st, 0, HAND), hand0 + 1, "the attack dealt damage: on-hit drew a card");
    // Double Attack makes one damage of 2 points: one question, and a yes replaces both
    let guard3 = unit(&mut st, 1, "TX-M03");
    let twin = unit(&mut st, 0, "TC-R04");
    attack_the_leader(&mut st, twin);
    assert_eq!(purpose(&st), Some(Purpose::ReplacementOrder));
    st.apply(Choice::Mode { index: 1 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(purpose(&st), None, "one question for the whole damage");
    assert_eq!(n(&st, 1, LIFE), life - 1, "both points were replaced");
    assert_eq!(where_is(&st, guard2), Some((1, CHAR)));
    assert_eq!(where_is(&st, guard3), Some((1, TRASH)));
}

#[test]
fn damage_dealt_by_an_effect_is_replaced_too_and_a_replacement_needs_its_cost_to_be_payable() {
    // 8-1-3-4, 8-1-3-4-5 (no replacement when it cannot be carried out), 4-6-2
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M08");
    // nothing to trash: no question, the damage is taken
    let life = n(&st, 1, LIFE);
    activate(&mut st, k, 3);
    assert_ne!(purpose(&st), Some(Purpose::ReplaceMay));
    decline_triggers(&mut st);
    assert_eq!(n(&st, 1, LIFE), life - 1);
    // with the card: asked
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M08");
    let guard = unit(&mut st, 1, "TX-M03");
    let life = n(&st, 1, LIFE);
    activate(&mut st, k, 3);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(n(&st, 1, LIFE), life);
    assert_eq!(where_is(&st, guard), Some((1, TRASH)));
}

#[test]
fn a_protection_that_is_used_up_once_per_turn_stops_the_first_ko_by_an_effect_without_a_question() {
    // 1-3-3 (a prohibition), 10-2-1-3 (a K.O. in battle is not by an effect), 10-2-13 (once per turn); open questions 66 and 70
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M08");
    let shield = unit(&mut st, 1, "TX-M04");
    activate(&mut st, k, 0);
    choose(&mut st, shield);
    assert_eq!(purpose(&st), None, "applied without asking");
    assert_eq!(where_is(&st, shield), Some((1, CHAR)), "not K.O.'d the first time");
    // used up for this turn
    st.players[0].zones[CHAR][0].rested = false;
    st.used.retain(|u| !matches!(u, Used::Card(h, _) if *h == k));
    activate(&mut st, k, 0);
    choose(&mut st, shield);
    assert_eq!(where_is(&st, shield), Some((1, TRASH)), "the second K.O. of the turn works");
    // a K.O. in battle was never prevented
    let shield2 = unit(&mut st, 1, "TX-M04");
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    let a = unit(&mut st, 0, "TC-R23");
    attack_unit(&mut st, a, shield2);
    pass_all(&mut st);
    assert_eq!(where_is(&st, shield2), Some((1, TRASH)));
}

#[test]
fn one_replacement_for_two_events_applies_without_a_question_when_it_says_no_may() {
    // 8-1-3-4 (two events), open question 66: "... instead" with no "you may" applies; 10-2-1-3 (the owner's own effect is not "your opponent's")
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M08");
    let v = unit(&mut st, 1, "TX-M05");
    let cards = n(&st, 1, HAND);
    // K.O. by the opponent's effect: replaced
    activate(&mut st, k, 0);
    choose(&mut st, v);
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), cards + 1, "the replacing action drew a card");
    // removed by the opponent's effect (not a K.O.): the second event
    let v2 = unit(&mut st, 1, "TX-M05");
    st.used.clear();
    st.players[0].zones[CHAR][0].rested = false;
    activate(&mut st, k, 2);
    choose(&mut st, v2);
    assert_eq!(where_is(&st, v2), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), cards + 2);
    // K.O.'d in battle: the first event
    let v3 = unit(&mut st, 1, "TX-M05");
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    let a = unit(&mut st, 0, "TC-R23");
    attack_unit(&mut st, a, v3);
    pass_all(&mut st);
    assert_eq!(where_is(&st, v3), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), cards + 3);
}

#[test]
fn a_two_event_replacement_with_may_is_asked_once_and_shares_one_limit() {
    // 8-1-3-4-1, 8-1-3-4-3 (not applied twice to one event), 10-2-13 (once per turn)
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M08");
    let v = unit(&mut st, 1, "TX-M06");
    hand(&mut st, 1, "TC-R01");
    hand(&mut st, 1, "TC-R01");
    // K.O. by the opponent's effect matches both events: one question
    activate(&mut st, k, 0);
    choose(&mut st, v);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, false);
    assert_eq!(purpose(&st), None, "declined once: not asked again for the other event");
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    // yes: a card of the hand is trashed instead, and the limit is used
    let v2 = unit(&mut st, 1, "TX-M06");
    st.players[0].zones[CHAR][0].rested = false;
    st.used.clear();
    let hand1 = n(&st, 1, HAND);
    activate(&mut st, k, 0);
    choose(&mut st, v2);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    // the cost: which hand card
    assert_eq!(purpose(&st), Some(Purpose::CostDiscard));
    let c = card_options(&st)[0];
    choose(&mut st, c);
    settle(&mut st);
    assert_eq!(where_is(&st, v2), Some((1, CHAR)), "it stays");
    assert_eq!(n(&st, 1, HAND), hand1 - 1);
    st.players[0].zones[CHAR][0].rested = false;
    activate(&mut st, k, 2);
    choose(&mut st, v2);
    assert_eq!(purpose(&st), None, "used up for this turn: the second event shares the limit");
    assert_eq!(where_is(&st, v2), Some((1, HAND)));
}

#[test]
fn being_rested_by_an_opponents_character_effect_may_be_replaced() {
    // 8-1-3-4, 8-1-3-4-5 (the cost must be payable), 8-1-3-4-7 (the replacing action is the owner's effect)
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M08");
    let guard = unit(&mut st, 1, "TX-M07");
    // no other Character to rest: not replaced, the Character is rested
    activate(&mut st, k, 1);
    choose(&mut st, guard);
    assert_eq!(purpose(&st), None);
    assert!(inst(&st, guard).rested);
    st.players[1].zones[CHAR][0].rested = false;
    st.players[0].zones[CHAR][0].rested = false;
    st.used.clear();
    let other = unit(&mut st, 1, "TC-R01");
    activate(&mut st, k, 1);
    choose(&mut st, guard);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    round_trip(&g, &st);
    say(&mut st, true);
    // pay: rest one other Character (the only one, so nobody is asked)
    settle(&mut st);
    assert_eq!(purpose(&st), None);
    assert!(!inst(&st, guard).rested, "it stays active");
    assert!(inst(&st, other).rested, "the other Character was rested instead");
    // declined: it is rested
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = false);
    st.players[0].zones[CHAR][0].rested = false;
    st.used.clear();
    activate(&mut st, k, 1);
    choose(&mut st, guard);
    say(&mut st, false);
    assert!(inst(&st, guard).rested);
}

// ---------------------------------------------------------------------------------------------
// Open question 72 (provisional): "when you deal damage to your opponent's Life": by an attack or an effect.

#[test]
fn dealing_damage_to_the_opponent_activates_a_watcher_once_for_an_attack_and_for_an_effect() {
    // 4-6-2 (one event per damage), 7-1-4-1-1, 8-1-3-1; not when the damage is replaced
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TX-M0A");
    let a = unit(&mut st, 0, "TC-R04");
    let hand0 = n(&st, 0, HAND);
    attack_the_leader(&mut st, a);
    decline_triggers(&mut st);
    settle(&mut st);
    assert_eq!(n(&st, 0, HAND), hand0 + 1, "a Double Attack is one damage of two points: one event");
    let _ = w;
    // by an effect
    let k = unit(&mut st, 0, "TX-M08");
    activate(&mut st, k, 3);
    decline_triggers(&mut st);
    settle(&mut st);
    assert_eq!(n(&st, 0, HAND), hand0 + 2);
    // replaced damage is not dealt
    let guard = unit(&mut st, 1, "TX-M03");
    st.players[0].zones[CHAR].iter_mut().for_each(|c| c.rested = false);
    st.used.clear();
    activate(&mut st, k, 3);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, guard), Some((1, TRASH)));
    assert_eq!(n(&st, 0, HAND), hand0 + 2, "nothing was dealt");
}

// ---------------------------------------------------------------------------------------------
// Open question 98 (provisional): a Leader whose face-up Life cards go to the bottom of the deck instead of the hand.

fn life_leader() -> Vec<String> {
    vec![
        r#"{"id": "TX-M0L", "name": "Test TX-M0L", "kind": "leader", "stats": {"power": 5000, "life": 5}, "colors": ["red"], "traits": ["Crew"], "rules": {"face_up_life": "deck-bottom-on-hand-move"}, "text": "test"}"#.to_string(),
        r#"{"id": "TX-M0T", "name": "Test TX-M0T", "kind": "character", "stats": {"cost": 2, "power": 1000, "counter": 1000}, "colors": ["red"], "traits": ["Crew"], "effects": [{"trigger": "on-taken", "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#.to_string(),
    ]
}

fn life_table(g: &Arc<Game>) -> (State, Handle) {
    let mut st = table_in(g);
    st.players[1].zones[LEADER].clear();
    let l = put(&mut st, 1, LEADER, "TX-M0L");
    let _ = l;
    let hitter = unit(&mut st, 0, "TC-R23");
    (st, hitter)
}

#[test]
fn a_face_up_life_card_goes_to_the_bottom_of_the_deck_when_the_leader_says_so() {
    // 7-1-4-1-1-2, 4-6-2, 3-10-2-1 (face-up Life cards), 3-1-4 (the deck is a secret area)
    let g = game(&life_leader());
    let (mut st, hitter) = life_table(&g);
    st.players[1].zones[LIFE][0].face_up = true;
    let top = st.players[1].zones[LIFE][0].handle;
    let hand1 = n(&st, 1, HAND);
    let deck1 = n(&st, 1, DECK);
    attack_the_leader(&mut st, hitter);
    decline_triggers(&mut st);
    settle(&mut st);
    assert_eq!(n(&st, 1, HAND), hand1, "not added to the hand");
    assert_eq!(n(&st, 1, DECK), deck1 + 1);
    assert_eq!(st.players[1].zones[DECK].last().unwrap().handle, top, "at the bottom");
    assert!(!st.players[1].zones[DECK].last().unwrap().face_up);
    assert_eq!(st.players[1].known_bottom.last().copied(), Some(top), "its owner knows it");
    round_trip(&g, &st);
    // a face-down Life card still goes to the hand
    let hitter2 = unit(&mut st, 0, "TC-R23");
    attack_the_leader(&mut st, hitter2);
    decline_triggers(&mut st);
    assert_eq!(n(&st, 1, HAND), hand1 + 1);
}

#[test]
fn qa_st13_p1_r5_only_a_face_down_card_may_use_its_damage_trigger() {
    let g = game(&life_leader());
    let (mut st, hitter) = life_table(&g);
    st.players[1].zones[LIFE].clear();
    let t = put(&mut st, 1, LIFE, "TX-M0T");
    st.players[1].zones[LIFE][0].face_up = true;
    let hand1 = n(&st, 1, HAND);
    attack_the_leader(&mut st, hitter);
    assert_ne!(purpose(&st), Some(Purpose::Taken));
    round_trip(&g, &st);
    settle(&mut st);
    assert_eq!(where_is(&st, t), Some((1, DECK)));
    assert_eq!(n(&st, 1, HAND), hand1);
    st.players[1].zones[LIFE].clear();
    let t2 = put(&mut st, 1, LIFE, "TX-M0T");
    let hitter2 = unit(&mut st, 0, "TC-R23");
    attack_the_leader(&mut st, hitter2);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    say(&mut st, true);
    assert_eq!(where_is(&st, t2), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), hand1 + 1);
}

#[test]
fn qa_st13_p1_r6_r7_a_face_up_hand_move_is_replaced_but_cannot_pay_a_hand_cost() {
    let mut cards = life_leader();
    cards.push(act("TX-M0A", r#"[{"block":"take-life","count":1,"who":"opponent","to":"hand"}]"#));
    cards.push(r#"{"id":"TX-M0B","name":"Test TX-M0B","kind":"character","stats":{"cost":1,"power":1000},"colors":["red"],"effects":[{"trigger":"activate","cost":{"life":{"count":1,"to":"hand"}},"actions":[{"block":"draw","count":1}]}],"text":"test"}"#.to_string());
    let g = game(&cards);
    let (mut st, _) = life_table(&g);
    let mover = unit(&mut st, 0, "TX-M0A");
    let payer = unit(&mut st, 1, "TX-M0B");
    let cost = g.cards[g.card_index["TX-M0B"]].effects[0].cost.as_ref().unwrap();
    let top = st.players[1].zones[LIFE][0].handle;
    st.players[1].zones[LIFE][0].face_up = true;
    let hand_before = n(&st, 1, HAND);
    assert!(!st.can_pay_cost(1, cost, Some(payer)));
    activate(&mut st, mover, 0);
    assert_ne!(purpose(&st), Some(Purpose::Taken));
    assert_eq!(st.players[1].zones[DECK].last().unwrap().handle, top);
    assert_eq!(n(&st, 1, HAND), hand_before);
    assert!(st.can_pay_cost(1, cost, Some(payer)));
}

// ---------------------------------------------------------------------------------------------
// Open question 99: an attack that costs hand cards.

fn attack_cost_cards() -> Vec<String> {
    vec![
        // [On Play] Select all of your opponent's Characters. Until the end of your opponent's next turn, none of the selected Characters can attack unless your
        // opponent trashes 2 cards from their hand whenever they attack.
        act(
            "TX-M10",
            r#"[{"block": "grant-flag", "flag": "attack-trash-2", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "all", "duration": "end-of-opponent-next-turn"}]"#,
        ),
    ]
}

#[test]
fn an_attack_that_costs_hand_cards_is_offered_only_with_enough_cards_and_asks_which_to_trash() {
    // 8-3-1 (an activation cost), 1-3-3 (a prohibition), 7-1-1 (the attack), 3-1-4 (the hand is a secret area)
    let g = game(&attack_cost_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M10");
    let victim = unit(&mut st, 1, "TC-R23");
    activate(&mut st, k, 0);
    assert_eq!(purpose(&st), None);
    // the bound Character is not bound for the turn of the player who bound it
    pass_until_main_of(&mut st, 1);
    st.players[1].zones[HAND].clear();
    let h1 = hand(&mut st, 1, "TC-R01");
    let attacker_can = |st: &State| st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { attacker: a, .. } if *a == victim));
    assert!(!attacker_can(&st), "one card in hand: it cannot attack");
    let h2 = hand(&mut st, 1, "TC-R01");
    assert!(attacker_can(&st), "two cards: the cost of 2 can be paid, so it can attack");
    let _ = (h1, h2);
}

#[test]
fn paying_an_attack_cost_trashes_the_chosen_cards_then_the_attack_is_declared() {
    let g = game(&attack_cost_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M10");
    let victim = unit(&mut st, 1, "TC-R23");
    activate(&mut st, k, 0);
    pass_until_main_of(&mut st, 1);
    st.players[1].zones[HAND].clear();
    let hs: Vec<Handle> = (0..3).map(|_| hand(&mut st, 1, "TC-R01")).collect();
    let attack = Choice::Attack { action: ATTACK, attacker: victim, target: AttackTarget::Unit { card: leader(&st, 0) } };
    assert!(st.legal_choices().contains(&attack), "three cards in hand: it may attack");
    st.apply(attack).unwrap();
    // nothing has happened yet: the attacker is not rested, the question is about the hand
    assert!(!inst(&st, victim).rested);
    assert_eq!(purpose(&st), Some(Purpose::CostDiscard));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    assert_eq!(card_options(&st).len(), 3);
    round_trip(&g, &st);
    // the other player is shown no hand card of the paying player
    check(&st);
    choose(&mut st, hs[0]);
    assert_eq!(purpose(&st), Some(Purpose::CostDiscard), "a second card is asked for");
    assert!(inst_zone_is(&st, hs[0], TRASH));
    round_trip(&g, &st);
    choose(&mut st, hs[2]);
    assert_eq!(n(&st, 1, HAND), 1);
    assert_eq!(n(&st, 1, TRASH), 2);
    assert!(inst(&st, victim).rested, "the attack was declared");
    pass_all(&mut st);
}

fn inst_zone_is(st: &State, h: Handle, zone: usize) -> bool {
    where_is(st, h).is_some_and(|(_, z)| z == zone)
}

#[test]
fn an_attack_cost_binds_only_the_characters_selected_and_ends_with_the_next_turn_of_the_opponent() {
    // 8-1-4-2 (the duration), 8-1-3-2: the status is on the Characters chosen when the effect resolved
    let g = game(&attack_cost_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-M10");
    let bound = unit(&mut st, 1, "TC-R23");
    activate(&mut st, k, 0);
    let later = unit(&mut st, 1, "TC-R23");
    pass_until_main_of(&mut st, 1);
    st.players[1].zones[HAND].clear();
    let _h = hand(&mut st, 1, "TC-R01");
    let can = |st: &State, a: Handle| st.legal_choices().iter().any(|c| matches!(c, Choice::Attack { attacker, .. } if *attacker == a));
    assert!(!can(&st, bound), "the selected Character cannot pay");
    assert!(can(&st, later), "a Character that came later is not bound");
    // through the opponent's turn and the next round the status is gone
    pass_until_main_of(&mut st, 0);
    pass_until_main_of(&mut st, 1);
    st.players[1].zones[HAND].clear();
    let _h = hand(&mut st, 1, "TC-R01");
    assert!(can(&st, bound), "the status ended with the end of the opponent's next turn");
}

// ---------------------------------------------------------------------------------------------
// Random games over decks of the new cards: every game finishes, replays, saves and loads, samples, and shows no hidden card.

fn feature_cards() -> Vec<String> {
    let mut v = Vec::new();
    v.extend(while_cards());
    v.extend(replacement_cards());
    v.extend(attack_cost_cards());
    v.push(ch("TX-M20", r#"[{"trigger": "on-play", "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 60, "max": 60, "total": {"stat": "cost", "max": 4}}}]}]"#));
    v
}

fn feature_marks() -> Vec<&'static str> {
    vec!["replacement-effect-applied", "replacement-required", "bonus-lasting", "attack-cost-asked", "attack-cost-discard", "on-damage-dealt", "pick-total-excluded"]
}

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let feats = feature_cards();
    let half = feats.len().div_ceil(2);
    for (k, part) in feats.chunks(half).enumerate() {
        let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string()];
        let per = (46 / part.len().max(1) as u32).clamp(1, 4);
        assert!(part.len() <= 46, "too many feature cards for one deck");
        for c in part {
            let v: serde_json::Value = serde_json::from_str(c).unwrap_or_else(|e| panic!("{e}: {c}"));
            let id = v["id"].as_str().unwrap().to_string();
            entries.push(format!(r#"{{"id": "{id}", "count": {per}}}"#));
            files.push((format!("cards/test/{id}.json"), c.clone()));
        }
        let mut total: u32 = per * part.len() as u32;
        for id in ["TC-R04", "TC-R01", "TC-R03", "TC-R02", "TC-R05", "TC-E01", "TC-E03", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11", "TC-R12", "TC-S01"] {
            if total >= 50 {
                break;
            }
            let k = (50 - total).min(4);
            entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
            total += k;
        }
        assert_eq!(total, 50, "the feature deck needs 50 cards");
        files.push((format!("decks/w3m-{k}.json"), format!(r#"{{"id": "w3m-{k}", "name": "Wave 3 M {k}", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

fn interesting(st: &State) -> bool {
    st.prompt.as_ref().is_some_and(|p| matches!(p.purpose, Purpose::ReplaceMay | Purpose::CostPick | Purpose::CostDiscard | Purpose::Pick)) || st.stack.iter().any(|t| matches!(t, Task::Replace { .. } | Task::AttackCost { .. }))
}

#[test]
fn random_games_with_the_new_features_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..40u64 {
        let decks = match seed % 3 {
            0 => ["w3m-0", "w3m-1"],
            1 => ["w3m-1", "w3m-0"],
            _ => ["w3m-0", "w3m-0"],
        };
        let mut st = State::new(g.clone(), seed, &decks).unwrap_or_else(|e| panic!("{e}"));
        let mut rng = crate::Rng::new(seed * 71 + 5);
        for step in 0..20000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            if step % 5 == 0 || interesting(&st) {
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
    assert_eq!(finished, 40);
    let hits = crate::cov::take();
    for m in feature_marks() {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "{m} never ran: {hits:?}");
    }
}
