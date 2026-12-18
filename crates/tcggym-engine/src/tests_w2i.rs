//! the engine pieces built last, proven on **original** test cards (inline
//! JSON, shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules text is copied.

use super::tests_m7::*;

use crate::catalog::Game;
use crate::state::*;
use std::sync::Arc;

// zones of the One Piece ruleset, in declaration order
#[allow(dead_code)]
const DECK: usize = 0;
const HAND: usize = 1;
#[allow(dead_code)]
const TRASH: usize = 2;
#[allow(dead_code)]
const LIFE: usize = 3;
#[allow(dead_code)]
const LEADER: usize = 4;
const CHAR: usize = 5;
#[allow(dead_code)]
const STAGE: usize = 6;
#[allow(dead_code)]
const COST: usize = 8;

fn game(cards: &[String]) -> Arc<Game> {
    let refs: Vec<&str> = cards.iter().map(|s| s.as_str()).collect();
    with_cards(&refs)
}

/// A character of the given type with the given effects (JSON list text).
fn ch_t(id: &str, trait_: &str, power: i64, effects: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "character", "stats": {{"cost": 3, "power": {power}, "counter": 1000}}, "colors": ["red"], "traits": ["{trait_}"], "effects": {effects}, "text": "test"}}"#)
}

fn ch(id: &str, effects: &str) -> String {
    ch_t(id, "Crew", 3000, effects)
}

fn act(id: &str, actions: &str) -> String {
    ch(id, &format!(r#"[{{"trigger": "activate", "actions": {actions}}}]"#))
}

fn activate(st: &mut State, card: Handle, effect: usize) {
    st.apply(Choice::Activate { card, effect }).unwrap_or_else(|e| panic!("activate: {e}"));
}

fn check(st: &State) {
    for viewer in 0..2 {
        assert_no_hidden_card_stated(st, viewer);
    }
}

/// Answer every open question with "yes" (or its first option) until none is left.
fn yes_all(st: &mut State) {
    for _ in 0..40 {
        match purpose(st) {
            None => return,
            Some(Purpose::Respond) => pass_all(st),
            Some(_) if options(st).contains(&Opt::Yes) => say(st, true),
            Some(_) => {
                let c = options(st)[0].choice();
                st.apply(c).unwrap();
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Rules 10-2-13 ([Once Per Turn]), 4-6-2 (taking damage), 7-1-1 (an attack declared), 8-1-3-1 (auto effects and their cause):
// one effect with two events and one limit, new events and a test on the card whose effect caused the event.

fn event_cards() -> Vec<String> {
    vec![
        // [Once Per Turn] When your {Crew} type Character attacks or when you take damage, draw 1 card (one limit for both events)
        ch("TI-G01", r#"[{"trigger": "on-own-attack", "when": {"side": "self", "kind": "character", "traits": {"any": ["Crew"]}}, "once_per_turn": "card", "once_group": "g", "actions": [{"block": "draw", "count": 1}]},
                        {"trigger": "on-damaged", "once_per_turn": "card", "once_group": "g", "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] Deal 2 damage to yourself (to test the damage event)
        act("TI-G02", r#"[{"block": "damage", "amount": 2, "who": "self"}]"#),
        // When you take damage, draw 1 card (no limit)
        ch("TI-G03", r#"[{"trigger": "on-damaged", "actions": [{"block": "draw", "count": 1}]}]"#),
        // When you play a Character using a Character's effect, draw 1 card
        ch("TI-G04", r#"[{"trigger": "on-card-played", "when": {"side": "self", "kind": "character"}, "by_card": {"side": "any", "kind": "character"}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] Play up to 1 Character card from your hand
        act("TI-G05", r#"[{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "cost": {"free": true}}]"#),
        // [When Attacking] If this Character attacks your opponent's Leader, draw 1 card
        ch("TI-G06", r#"[{"trigger": "on-attack", "conditions": [{"cond": "attack-target", "filter": {"side": "opponent", "zone": "leader"}}], "actions": [{"block": "draw", "count": 1}]}]"#),
        // an Event: [Main] Play up to 1 Character card from your hand
        r#"{"id": "TI-G07", "name": "Test TI-G07", "kind": "event", "stats": {"cost": 0}, "colors": ["red"], "traits": [], "effects": [{"trigger": "on-play", "actions": [{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "cost": {"free": true}}]}], "text": "test"}"#.to_string(),
    ]
}

#[test]
fn two_events_of_one_effect_share_its_once_per_turn_limit() {
    // 10-2-13: the effect is used once per turn whichever of its events starts it; another copy has its own limit
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TI-G01");
    let a = unit(&mut st, 0, "TC-R01");
    let hurt = unit(&mut st, 0, "TI-G02");
    let h0 = n(&st, 0, HAND);
    attack_leader(&mut st, a, 1);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0 + 1, "the attack used the effect");
    activate(&mut st, hurt, 0);
    yes_all(&mut st);
    // two Life cards went to the hand by damage; the damage event found the limit used
    assert_eq!(n(&st, 0, HAND), h0 + 3);
    // a fresh copy of the card has its own limit
    let _w2 = unit(&mut st, 0, "TI-G01");
    let hurt2 = unit(&mut st, 0, "TI-G02");
    activate(&mut st, hurt2, 0);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0 + 3 + 2 + 1);
    let _ = w;
    check(&st);
}

#[test]
fn taking_two_damage_is_one_damage_event() {
    // 4-6-2: one event per damage dealt, however many cards it takes
    let g = game(&event_cards());
    let mut st = table_in(&g);
    unit(&mut st, 0, "TI-G03");
    let hurt = unit(&mut st, 0, "TI-G02");
    let h0 = n(&st, 0, HAND);
    activate(&mut st, hurt, 0);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, LIFE), 3);
    assert_eq!(n(&st, 0, HAND), h0 + 2 + 1);
}

#[test]
fn a_play_reacts_only_when_a_characters_effect_made_it() {
    // 8-1-3-1: the event's cause is the card whose effect played the Character (a Character, not an Event or the play action)
    let g = game(&event_cards());
    let mut st = table_in(&g);
    unit(&mut st, 0, "TI-G04");
    let player = unit(&mut st, 0, "TI-G05");
    dons(&mut st, 0, 5);
    let c1 = hand(&mut st, 0, "TC-R01");
    let h0 = n(&st, 0, HAND);
    play(&mut st, c1);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0 - 1, "played by the play action: no reaction");
    let c2 = hand(&mut st, 0, "TC-R01");
    activate(&mut st, player, 0);
    choose(&mut st, c2);
    yes_all(&mut st);
    assert_eq!(where_is(&st, c2), Some((0, CHAR)));
    assert_eq!(n(&st, 0, HAND), h0 - 1 + 1, "played by a Character's effect: one card drawn");
    let ev = hand(&mut st, 0, "TI-G07");
    let c3 = hand(&mut st, 0, "TC-R01");
    let h1 = n(&st, 0, HAND);
    play(&mut st, ev);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, c3);
    yes_all(&mut st);
    assert_eq!(where_is(&st, c3), Some((0, CHAR)));
    assert_eq!(n(&st, 0, HAND), h1 - 2, "played by an Event's effect: no reaction");
}

#[test]
fn an_attack_effect_can_test_the_declared_target() {
    // 7-1-1: the target is the one declared; "when this Character attacks your opponent's Leader"
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-G06");
    let b = unit(&mut st, 0, "TI-G06");
    let foe = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR][0].rested = true;
    let h0 = n(&st, 0, HAND);
    attack_unit(&mut st, a, foe);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0, "a Character was attacked");
    attack_leader(&mut st, b, 1);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0 + 1);
}

// ---------------------------------------------------------------------------------------------
// Rules 4-11 (removed from the field), 8-1-3-1 (auto effects and their cause): where the card went, and whose card caused it.

fn cause_cards() -> Vec<String> {
    vec![
        // When your opponent's Character is returned to the owner's hand by your effect, draw 1 card
        ch("TI-C01", r#"[{"trigger": "on-leave", "when": {"side": "opponent", "kind": "character"}, "by": "self", "to": "hand", "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] Return up to 1 of your opponent's Characters to the owner's hand
        act("TI-C02", r#"[{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "hand"}]"#),
        // [Activate: Main] Place up to 1 of your opponent's Characters at the bottom of the owner's deck
        act("TI-C03", r#"[{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "deck"}]"#),
        // When this Character becomes rested by your opponent's Character's effect, draw 1 card
        ch("TI-C04", r#"[{"trigger": "on-rested", "by": "opponent", "by_card": {"side": "opponent", "kind": "character"}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] Rest up to 1 of your opponent's Characters
        act("TI-C05", r#"[{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // a Leader: [Activate: Main] Rest up to 1 of your opponent's Characters; trash 1 card from your hand
        r#"{"id": "TI-C06", "name": "Test TI-C06", "kind": "leader", "stats": {"power": 5000, "life": 5}, "colors": ["red"], "traits": ["Navy"], "effects": [{"trigger": "activate", "actions": [{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "discard", "count": 1}]}], "text": "test"}"#.to_string(),
        // When a card is trashed from your hand by your [Test TI-C06] Leader's effect, draw 1 card
        ch("TI-C07", r#"[{"trigger": "on-discarded", "by": "self", "by_card": {"side": "self", "kind": "leader", "names": {"any": ["Test TI-C06"]}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] Trash 1 card from your hand
        act("TI-C08", r#"[{"block": "discard", "count": 1}]"#),
    ]
}

#[test]
fn the_moving_unit_cannot_react_in_a_hidden_destination_but_an_observer_can() {
    let mut cards = cause_cards();
    cards.push(ch("TI-C09", r#"[{"trigger": "on-leave", "actions": [{"block": "draw", "count": 1}]}]"#));
    let g = game(&cards);
    let mut st = table_in(&g);
    unit(&mut st, 0, "TI-C01");
    let source = unit(&mut st, 0, "TI-C02");
    let target = unit(&mut st, 1, "TI-C09");
    let library = n(&st, 1, DECK);
    let hand = n(&st, 0, HAND);
    activate(&mut st, source, 0);
    choose(&mut st, target);
    yes_all(&mut st);
    assert_eq!(where_is(&st, target), Some((1, HAND)));
    assert_eq!(n(&st, 1, DECK), library, "CR 8-4-5: the mover does not draw");
    assert_eq!(n(&st, 0, HAND), hand + 1, "the observer still draws");
}

#[test]
fn a_leave_event_can_name_where_the_card_went() {
    // 4-11: returned to the hand is one way of leaving the field; the deck is another
    let g = game(&cause_cards());
    let mut st = table_in(&g);
    unit(&mut st, 0, "TI-C01");
    let to_hand = unit(&mut st, 0, "TI-C02");
    let to_deck = unit(&mut st, 0, "TI-C03");
    let a = unit(&mut st, 1, "TC-R01");
    let b = unit(&mut st, 1, "TC-R01");
    let h0 = n(&st, 0, HAND);
    activate(&mut st, to_deck, 0);
    choose(&mut st, a);
    yes_all(&mut st);
    assert_eq!(where_is(&st, a), Some((1, DECK)));
    assert_eq!(n(&st, 0, HAND), h0, "to the deck: no reaction");
    activate(&mut st, to_hand, 0);
    choose(&mut st, b);
    yes_all(&mut st);
    assert_eq!(where_is(&st, b), Some((1, HAND)));
    assert_eq!(n(&st, 0, HAND), h0 + 1);
    check(&st);
}

#[test]
fn a_rest_or_a_trash_reacts_to_the_kind_and_name_of_the_card_that_caused_it() {
    // 8-1-3-1: the cause is the card whose effect rests the Character or trashes the hand card
    let g = game(&cause_cards());
    let mut st = table_in(&g);
    // seat 1 rests seat 0's watcher with a Character's effect: seat 0 draws
    let w = unit(&mut st, 0, "TI-C04");
    let rester = unit(&mut st, 1, "TI-C05");
    st.active = 1;
    let h0 = n(&st, 0, HAND);
    activate(&mut st, rester, 0);
    choose(&mut st, w);
    yes_all(&mut st);
    assert!(inst(&st, w).rested);
    assert_eq!(n(&st, 0, HAND), h0 + 1);
    // with a Leader's effect: no draw
    st.players[0].zones[CHAR].iter_mut().for_each(|c| c.rested = false);
    st.players[1].zones[LEADER].clear();
    put(&mut st, 1, LEADER, "TI-C06");
    let l1 = leader(&st, 1);
    activate(&mut st, l1, 0);
    choose(&mut st, w);
    yes_all(&mut st);
    assert!(inst(&st, w).rested);
    assert_eq!(n(&st, 0, HAND), h0 + 1);
    // seat 0: a hand card trashed by the named Leader's effect draws, by a Character's effect does not
    st.active = 0;
    st.players[0].zones[LEADER].clear();
    put(&mut st, 0, LEADER, "TI-C06");
    unit(&mut st, 0, "TI-C07");
    let trasher = unit(&mut st, 0, "TI-C08");
    let x = hand(&mut st, 0, "TC-R01");
    let h1 = n(&st, 0, HAND);
    activate(&mut st, trasher, 0);
    choose(&mut st, x);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h1 - 1);
    let y = hand(&mut st, 0, "TC-R01");
    let l0 = leader(&st, 0);
    activate(&mut st, l0, 0);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    say(&mut st, false);
    choose(&mut st, y);
    yes_all(&mut st);
    assert_eq!(where_is(&st, y), Some((0, TRASH)));
    assert_eq!(n(&st, 0, HAND), h1 - 1 + 1 - 1 + 1, "trashed by the Leader's effect: one card drawn");
}

// ---------------------------------------------------------------------------------------------
// Rules 8-3-1, 8-3-1-3 (a cost is paid in full; a player cannot choose to pay what they cannot pay): "trash X or Y" as a cost.

fn alt_cards() -> Vec<String> {
    vec![
        // [Activate: Main] You may trash 1 {Fish} type card from your hand or rest 1 of your DON!! cards: draw 1 card
        ch("TI-A01", r#"[{"trigger": "activate", "cost": {"either": [{"discard": {"count": 1, "filter": {"traits": {"any": ["Fish"]}}}}, {"rest": "cost-area", "amount": 1}]}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] You may trash 1 card from your hand or 1 [Test TI-A03] from your hand or field: draw 1 card
        ch("TI-A02", r#"[{"trigger": "activate", "cost": {"either": [{"discard": {"count": 1}}, {"choose": [{"block": "move", "count": 1, "to": "trash", "filter": {"side": "self", "zones": ["hand", "character", "stage"], "names": {"any": ["Test TI-A03"]}}}]}]}, "actions": [{"block": "draw", "count": 1}]}]"#),
        ch("TI-A03", "[]"),
        ch_t("TI-A04", "Fish", 1000, "[]"),
    ]
}

fn can_activate(st: &State, card: Handle) -> bool {
    st.legal_choices().iter().any(|c| matches!(c, Choice::Activate { card: k, .. } if *k == card))
}

/// Saves are checked in the random games at the end (a hand-built table holds no deck list); here the position is only copied.
fn reload(_g: &Arc<Game>, st: &State) -> State {
    st.clone()
}

#[test]
fn a_cost_of_alternatives_offers_only_those_that_can_be_paid() {
    // 8-3-1-3: neither can be paid: no activation; one can: only it is offered (still asked)
    let g = game(&alt_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-A01");
    hand(&mut st, 0, "TC-R01");
    assert!(!can_activate(&st, a), "no {{Fish}} card and no DON!!");
    dons(&mut st, 0, 1);
    assert!(can_activate(&st, a));
    let h0 = n(&st, 0, HAND);
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::CostAlternative));
    assert_eq!(options(&st), vec![Opt::Mode(1)]);
    let mut st = reload(&g, &st);
    st.apply(Choice::Mode { index: 1 }).unwrap();
    yes_all(&mut st);
    assert_eq!((rested_dons(&st, 0), n(&st, 0, HAND)), (1, h0 + 1));
    // the {Fish} card in hand and no active DON!!: the discard alternative, then which card
    let b = unit(&mut st, 0, "TI-A01");
    let fish = hand(&mut st, 0, "TI-A04");
    activate(&mut st, b, 0);
    assert_eq!(options(&st), vec![Opt::Mode(0)]);
    st.apply(Choice::Mode { index: 0 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::CostDiscard));
    assert_eq!(card_options(&st), vec![fish], "only the {{Fish}} card pays it");
    let mut st = reload(&g, &st);
    choose(&mut st, fish);
    yes_all(&mut st);
    assert_eq!(where_is(&st, fish), Some((0, TRASH)));
    check(&st);
}

#[test]
fn an_alternative_may_take_a_named_card_from_the_hand_or_the_field() {
    // 8-3-1: "1 [X] from your hand or field": either place
    let g = game(&alt_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-A02");
    let on_field = unit(&mut st, 0, "TI-A03");
    let in_hand = hand(&mut st, 0, "TI-A03");
    activate(&mut st, a, 0);
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1)]);
    st.apply(Choice::Mode { index: 1 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::CostPick));
    let mut o = card_options(&st);
    o.sort();
    let mut want = vec![on_field, in_hand];
    want.sort();
    assert_eq!(o, want);
    let st2 = reload(&g, &st);
    let mut st = st2;
    choose(&mut st, on_field);
    yes_all(&mut st);
    assert_eq!(where_is(&st, on_field), Some((0, TRASH)));
    assert_eq!(where_is(&st, in_hand), Some((0, HAND)));
    check(&st);
}

/// Pass phases until `seat` is in its main phase (answering nothing; the tests below set up no question on the way).
fn to_main_of(st: &mut State, seat: usize) {
    end_phase(st);
    for _ in 0..60 {
        if st.active == seat && st.phase_name() == "main" && st.prompt.is_none() {
            return;
        }
        assert!(st.prompt.is_none(), "a question is open while passing: {:?}", st.prompt);
        end_phase(st);
    }
    panic!("never reached the main phase of seat {seat}");
}

// ---------------------------------------------------------------------------------------------
// Rule 6-2-4 (the Refresh Phase sets the cost area's DON!! cards, the Leader, Characters and the Stage active): a status that keeps a
// rested DON!! card of the cost area or a rested Stage rested in its owner's next Refresh Phase.

fn lock_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Up to 1 of your opponent's rested Character or DON!! cards will not become active in your opponent's next
        // Refresh Phase
        act("TI-R01", r#"[{"block": "grant-flag", "flag": "stays-rested", "duration": "owner-next-refresh", "target": "chosen", "filter": {"side": "opponent", "zones": ["character", "cost-area"], "rested": true}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // the same for Characters or Stages
        act("TI-R02", r#"[{"block": "grant-flag", "flag": "stays-rested", "duration": "owner-next-refresh", "target": "chosen", "filter": {"side": "opponent", "zones": ["character", "stage"], "rested": true}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // [Activate: Main] Give up to 1 rested DON!! card to 1 of your Characters
        act("TI-R03", r#"[{"block": "give-resource", "count": 1, "rested_only": true, "filter": {"side": "self", "zone": "character", "other_than_source": true}, "chooser": "self"}]"#),
    ]
}

#[test]
fn a_rested_don_or_stage_can_be_kept_rested_through_its_owners_next_refresh() {
    // 6-2-4: the status is used up by that Refresh Phase; the card is active after the one after it
    let g = game(&lock_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-R01");
    let b = unit(&mut st, 0, "TI-R02");
    dons(&mut st, 1, 3);
    st.players[1].zones[COST][0].rested = true;
    st.players[1].zones[COST][1].rested = true;
    let locked = st.players[1].zones[COST][0].handle;
    let other = st.players[1].zones[COST][1].handle;
    let stage = put(&mut st, 1, STAGE, "TC-S01");
    st.players[1].zones[STAGE][0].rested = true;
    let ready = st.players[1].zones[COST][2].handle;
    activate(&mut st, a, 0);
    let o = card_options(&st);
    assert!(o.contains(&locked) && o.contains(&other) && !o.contains(&ready), "rested DON!! cards only: {o:?}");
    choose(&mut st, locked);
    activate(&mut st, b, 0);
    assert_eq!(card_options(&st), vec![stage]);
    choose(&mut st, stage);
    check(&st);
    to_main_of(&mut st, 1);
    assert!(inst(&st, locked).rested, "kept rested by its owner's refresh");
    assert!(!inst(&st, other).rested);
    assert!(inst(&st, stage).rested);
    to_main_of(&mut st, 0);
    to_main_of(&mut st, 1);
    assert!(!inst(&st, locked).rested && !inst(&st, stage).rested, "the status was used up");
}

#[test]
fn a_kept_rested_don_given_to_a_card_loses_the_status() {
    // 6-5-5: a given DON!! card is in another place; what was on it ends, and it comes back rested and is set active as usual
    let g = game(&lock_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-R01");
    dons(&mut st, 1, 1);
    st.players[1].zones[COST][0].rested = true;
    let d = st.players[1].zones[COST][0].handle;
    activate(&mut st, a, 0);
    choose(&mut st, d);
    assert!(!inst(&st, d).lasting_grants.is_empty());
    // its owner gives it to their Character by an effect: it loses the status
    let host = unit(&mut st, 1, "TC-R01");
    let giver = unit(&mut st, 1, "TI-R03");
    st.active = 1;
    activate(&mut st, giver, 0);
    yes_all(&mut st);
    assert!(st.players[1].zones[CHAR].iter().any(|c| c.handle == host && c.attached.iter().any(|x| x.handle == d && x.lasting_grants.is_empty())));
    st.active = 0;
    to_main_of(&mut st, 1);
    assert!(!inst(&st, d).rested, "returned rested by the refresh and then set active");
}

// ---------------------------------------------------------------------------------------------
// Rules 4-4-2, 6-5-5 (given DON!! cards), 1-3-1 (the card's text): moving cards already given to another of your cards, and returning
// given cards to the cost area as a cost.

fn given_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Give up to 2 total of your currently given DON!! cards to 1 of your Characters
        act("TI-D01", r#"[{"block": "move-given", "count": 2, "filter": {"side": "self", "zone": "character"}}]"#),
        // [Activate: Main] You may return 2 total of your currently given DON!! cards to your cost area rested: this Character gains +1000 power
        ch("TI-D02", r#"[{"trigger": "activate", "cost": {"detach_chosen": 2}, "actions": [{"block": "bonus", "stat": "power", "amount": 1000, "target": "self"}]}]"#),
    ]
}

#[test]
fn given_don_cards_move_from_other_cards_to_the_chosen_one() {
    // 6-5-5-2: the moved cards count for the card they are given to now (+1000 each on your turn)
    let g = game(&given_cards());
    let mut st = table_in(&g);
    let mover = unit(&mut st, 0, "TI-D01");
    let to = unit(&mut st, 0, "TC-R01");
    let from = unit(&mut st, 0, "TC-R01");
    dons(&mut st, 0, 3);
    let l = leader(&st, 0);
    give(&mut st, 0, l, 1);
    give(&mut st, 0, from, 2);
    let base = power(&st, to);
    activate(&mut st, mover, 0);
    assert_eq!(purpose(&st), Some(Purpose::MoveGiven));
    let t = card_options(&st);
    assert!(t.contains(&to) && t.contains(&from) && t.contains(&mover) && !t.contains(&l), "your Characters that could be given a card: {t:?}");
    choose(&mut st, to);
    // one card of each other unit is offered (they are alike), and "no more"
    assert_eq!(card_options(&st).len(), 2);
    assert!(options(&st).contains(&Opt::No));
    let first = card_options(&st)[1];
    choose(&mut st, first);
    let second = card_options(&st)[0];
    choose(&mut st, second);
    assert_eq!(purpose(&st), None, "two moved: done");
    assert_eq!(inst(&st, to).attached.len(), 2);
    assert_eq!(inst(&st, from).attached.len() + inst(&st, l).attached.len(), 1);
    assert_eq!(power(&st, to), base + 2000);
    check(&st);
}

#[test]
fn given_don_cards_returned_as_a_cost_go_to_the_cost_area_rested() {
    // 8-3-1: the cost can be paid only with 2 given cards; 4-4-2: they are rested in the cost area
    let g = game(&given_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-D02");
    let b = unit(&mut st, 0, "TC-R01");
    dons(&mut st, 0, 2);
    give(&mut st, 0, b, 1);
    assert!(!can_activate(&st, a), "one given card only");
    give(&mut st, 0, a, 1);
    assert!(can_activate(&st, a));
    let base = power(&st, a);
    activate(&mut st, a, 0);
    while purpose(&st) == Some(Purpose::MoveGiven) {
        let h = card_options(&st)[0];
        choose(&mut st, h);
    }
    yes_all(&mut st);
    assert_eq!((rested_dons(&st, 0), inst(&st, a).attached.len(), inst(&st, b).attached.len()), (2, 0, 0));
    assert_eq!(power(&st, a), base - 1000 + 1000, "the given card's +1000 is gone, the effect's +1000 is there");
}

// ---------------------------------------------------------------------------------------------
// Rules 1-2-5 (an effect makes a player win), 8-3-1 (a cost that can be paid), 1-3-1 (the card's text), 4-12 (set to 0).

fn small_cards() -> Vec<String> {
    vec![
        // When your opponent activates [Blocker], if either you or your opponent has 0 Life cards, you win the game
        ch("TI-S01", r#"[{"trigger": "on-block", "when": {"side": "opponent"}, "conditions": [{"cond": "any", "of": [[{"cond": "zone-count", "zone": "life", "op": "==", "value": 0, "who": "self"}], [{"cond": "zone-count", "zone": "life", "op": "==", "value": 0, "who": "opponent"}]]}], "actions": [{"block": "win"}]}]"#),
        // a Blocker
        format!(r#"{{"id": "TI-S02", "name": "Test TI-S02", "kind": "character", "stats": {{"cost": 1, "power": 1000}}, "colors": ["red"], "traits": [], "flags": ["blocker"], "text": "test"}}"#),
        // [Activate: Main] You may trash this Character with a cost of 5 or more: draw 1 card
        ch("TI-S03", r#"[{"trigger": "activate", "cost": {"move_self": {"to": "trash", "test": {"stats": [{"stat": "cost", "op": ">=", "value": 5}]}}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] Your Characters gain +2 cost (to test the cost above)
        act("TI-S04", r#"[{"block": "bonus", "stat": "cost", "amount": 2, "target": "chosen", "filter": {"side": "self", "zone": "character"}, "chooser": "all"}]"#),
        // This card in your hand cannot be played by effects
        format!(r#"{{"id": "TI-S05", "name": "Test TI-S05", "kind": "character", "stats": {{"cost": 1, "power": 1000}}, "colors": ["red"], "traits": [], "flags": ["cannot-be-played-by-effects"], "text": "test"}}"#),
        // [Activate: Main] Play up to 1 Character card from your hand
        act("TI-S06", r#"[{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "cost": {"free": true}}]"#),
        // [Activate: Main] Set the cost of up to 1 of your opponent's Characters to 0 during this turn
        act("TI-S07", r#"[{"block": "bonus", "stat": "cost", "amount": 0, "to_zero": true, "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]
}

fn cost_of(st: &State, h: Handle) -> i64 {
    let (o, z, i) = st.locate(h).unwrap();
    st.ctx().stat(o, z, &st.players[o].zones[z][i], 0)
}

#[test]
fn an_effect_can_make_its_controller_win() {
    // 1-2-5: the player wins while the effect is processed
    let g = game(&small_cards());
    let mut st = table_in(&g);
    unit(&mut st, 0, "TI-S01");
    let a = unit(&mut st, 0, "TC-R01");
    unit(&mut st, 1, "TI-S02");
    // with Life on both sides the condition fails
    attack_leader(&mut st, a, 1);
    while let Some(p) = purpose(&st) {
        if p == Purpose::Respond && options(&st).iter().any(|o| matches!(o, Opt::Redirect(_))) {
            let r = options(&st).into_iter().find(|o| matches!(o, Opt::Redirect(_))).unwrap();
            st.apply(r.choice()).unwrap();
        } else {
            yes_all(&mut st);
        }
    }
    assert!(!st.is_over());
    st.players[0].zones[LIFE].clear();
    // the first blocker lost its battle; another one blocks now
    unit(&mut st, 1, "TI-S02");
    let b = unit(&mut st, 0, "TC-R01");
    attack_leader(&mut st, b, 1);
    for _ in 0..20 {
        if st.is_over() {
            break;
        }
        match options(&st).into_iter().find(|o| matches!(o, Opt::Redirect(_))) {
            Some(r) => st.apply(r.choice()).unwrap(),
            None => yes_all(&mut st),
        }
    }
    let r = st.result().expect("the game is over");
    assert_eq!((r.winner, r.reason.clone()), (Some(0), EndReason::Effect));
}

#[test]
fn a_cost_can_test_the_card_that_pays_it_and_a_card_can_refuse_plays_by_effects() {
    // 8-3-1: "trash this Character with a cost of 5 or more" can be paid only while its cost is 5 or more (its value now)
    let g = game(&small_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-S03");
    let up = unit(&mut st, 0, "TI-S04");
    assert_eq!(cost_of(&st, a), 3);
    assert!(!can_activate(&st, a));
    activate(&mut st, up, 0);
    yes_all(&mut st);
    assert_eq!(cost_of(&st, a), 5);
    assert!(can_activate(&st, a));
    // 1-3-1: a card that cannot be played by effects is not offered to a play effect, and is still played from the hand normally
    let p = unit(&mut st, 0, "TI-S06");
    let no = hand(&mut st, 0, "TI-S05");
    let yes = hand(&mut st, 0, "TC-R01");
    activate(&mut st, p, 0);
    assert_eq!(card_options(&st), vec![yes]);
    say(&mut st, false);
    dons(&mut st, 0, 1);
    assert!(can_play(&st, no));
    // 4-12 (read for a cost): minus its cost when the effect resolves
    let s = unit(&mut st, 0, "TI-S07");
    let foe = unit(&mut st, 1, "TC-R23");
    activate(&mut st, s, 0);
    choose(&mut st, foe);
    assert_eq!(cost_of(&st, foe), 0);
}

// ---------------------------------------------------------------------------------------------
// Rules 1-3-1 (the card's text over the rules), 7-1-1 (declaring an attack): continuous limits on what may be attacked.

fn attack_cards() -> Vec<String> {
    vec![
        // [Opponent's Turn] If this Character is rested, your opponent cannot attack any card other than the Character [Test TI-K01]
        ch("TI-K01", "[]").replace(r#""effects": []"#, r#""effects": [], "continuous": [{"conditions": [{"cond": "turn", "whose": "theirs"}, {"cond": "rested"}], "filter": {"side": "opponent", "zones": ["character", "leader"]}, "attack_only": {"side": "self", "zone": "character", "names": {"any": ["Test TI-K01"]}}}]"#),
        // This Character cannot attack a Leader on the turn in which it is played; it has [Rush]
        format!(r#"{{"id": "TI-K02", "name": "Test TI-K02", "kind": "character", "stats": {{"cost": 1, "power": 3000}}, "colors": ["red"], "traits": [], "flags": ["rush"], "continuous": [{{"conditions": [{{"cond": "played-this-turn"}}], "attack_not": {{"side": "opponent", "zone": "leader"}}}}], "text": "test"}}"#),
    ]
}

fn attack_targets(st: &State, attacker: Handle) -> Vec<Handle> {
    st.legal_choices().iter().filter_map(|c| match c {
        Choice::Attack { attacker: a, target: AttackTarget::Unit { card }, .. } if *a == attacker => Some(*card),
        _ => None,
    }).collect()
}

#[test]
fn a_rested_card_can_be_the_only_card_the_opponent_may_attack() {
    // 1-3-1: while the condition holds the opponent's units may attack only that Character; otherwise as usual (7-1-1)
    let g = game(&attack_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 1, "TI-K01");
    let other = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    let a = unit(&mut st, 0, "TC-R23");
    assert_eq!(attack_targets(&st, a), vec![k]);
    // active again: the condition fails, every usual target is back
    st.players[1].zones[CHAR][0].rested = false;
    let t = attack_targets(&st, a);
    assert!(t.contains(&leader(&st, 1)) && t.contains(&other) && !t.contains(&k));
}

#[test]
fn a_card_played_this_turn_may_be_barred_from_attacking_a_leader() {
    // 10-1-1 ([Rush]) and 1-3-1: it may attack a rested Character but not the Leader on the turn it was played
    let g = game(&attack_cards());
    let mut st = table_in(&g);
    let foe = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR][0].rested = true;
    dons(&mut st, 0, 1);
    let r = hand(&mut st, 0, "TI-K02");
    play(&mut st, r);
    yes_all(&mut st);
    assert_eq!(attack_targets(&st, r), vec![foe]);
    // a turn later (not played this turn) it may attack the Leader
    st.players[0].zones[CHAR].iter_mut().for_each(|c| c.entered = 1);
    assert!(attack_targets(&st, r).contains(&leader(&st, 1)));
}

// ---------------------------------------------------------------------------------------------
// Rules 5-1-2 (deck construction), 1-2-1-1-2 (no cards in the deck loses), 1-3-1 (the card's text over the rules): a leader's own
// rules of the game.

fn leader_with(id: &str, rules: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "leader", "stats": {{"power": 5000, "life": 5}}, "colors": ["red"], "traits": ["Crew"], "rules": {rules}, "text": "test"}}"#)
}

/// The pack with extra cards and one deck (leader, DON!! cards, then the given entries).
fn load_with_deck(cards: &[String], leader: &str, dons: u32, entries: &[(&str, u32)]) -> Result<Arc<Game>, crate::PackError> {
    let mut files = op_files();
    for c in cards {
        let v: serde_json::Value = serde_json::from_str(c).unwrap();
        files.push((format!("cards/test/{}.json", v["id"].as_str().unwrap()), c.clone()));
    }
    let mut list = vec![format!(r#"{{"id": "{leader}", "count": 1}}"#), format!(r#"{{"id": "TC-DON", "count": {dons}}}"#)];
    list.extend(entries.iter().map(|(id, n)| format!(r#"{{"id": "{id}", "count": {n}}}"#)));
    files.push(("decks/w2i.json".to_string(), format!(r#"{{"id": "w2i", "name": "W2I", "format": "cr-1.2.1", "cards": [{}]}}"#, list.join(", "))));
    Game::load(&files).map(Arc::new)
}

/// Fifty cards with costs below 5, not all of them {Crew} type.
const FIFTY: [(&str, u32); 13] = [("TC-R01", 4), ("TC-R02", 4), ("TC-R03", 4), ("TC-R04", 4), ("TC-R05", 4), ("TC-R06", 4), ("TC-R07", 4), ("TC-R08", 4), ("TC-R09", 4), ("TC-R10", 4), ("TC-R12", 4), ("TC-E01", 4), ("TC-E03", 2)];

#[test]
fn a_leaders_rules_limit_the_cards_of_its_deck_and_the_don_deck_size() {
    // 5-1-2 and 1-3-1: no card with a cost of 5 or more; only {Crew} type cards; a DON!! deck of 6
    let plain = load_with_deck(&[leader_with("TI-L00", "{}")], "TI-L00", 10, &FIFTY);
    assert!(plain.is_ok(), "{:?}", plain.err());
    let costly = [leader_with("TI-L01", r#"{"deck_not": [{"stats": [{"stat": "cost", "op": ">=", "value": 5}]}]}"#), ch("TI-X05", "[]").replace(r#""cost": 3"#, r#""cost": 5"#)];
    let mut fifty = FIFTY.to_vec();
    fifty[12] = ("TC-E03", 1);
    fifty.push(("TI-X05", 1));
    let e = load_with_deck(&costly, "TI-L01", 10, &fifty).err().expect("a card with cost 5 is refused");
    assert!(e.to_string().contains("TI-X05"), "{e}");
    assert!(load_with_deck(&costly, "TI-L01", 10, &FIFTY).is_ok());
    let only = [leader_with("TI-L02", r#"{"deck_only": {"traits": {"any": ["Crew"]}}}"#)];
    let e = load_with_deck(&only, "TI-L02", 10, &FIFTY).err().expect("a card without the type is refused");
    assert!(e.to_string().contains("may not be in a deck"), "{e}");
    let six = [leader_with("TI-L03", r#"{"kind_counts": {"don": 6}}"#)];
    assert!(load_with_deck(&six, "TI-L03", 10, &FIFTY).is_err(), "10 DON!! cards with a leader that wants 6");
    let r = load_with_deck(&six, "TI-L03", 6, &FIFTY);
    assert!(r.is_ok(), "{:?}", r.err());
}

fn deck_out_cards() -> Vec<String> {
    vec![
        leader_with("TI-L04", r#"{"deck_out": "win"}"#),
        leader_with("TI-L05", r#"{"deck_out": "end-of-turn"}"#),
        // [Activate: Main] Trash 2 cards from the top of your deck
        act("TI-M01", r#"[{"block": "mill", "count": 2}]"#),
        // [Activate: Main] If it is your second turn or later, draw 1 card
        ch("TI-M02", r#"[{"trigger": "activate", "conditions": [{"cond": "own-turn-number", "op": ">=", "value": 2}], "actions": [{"block": "draw", "count": 1}]}]"#),
    ]
}

#[test]
fn a_leader_may_win_instead_of_losing_when_its_deck_runs_out() {
    // 1-2-1-1-2 replaced by the leader's text (1-3-1): the game ends at once with that player's win
    let g = game(&deck_out_cards());
    let mut st = table_in(&g);
    st.players[0].zones[LEADER].clear();
    put(&mut st, 0, LEADER, "TI-L04");
    st.players[0].zones[DECK].truncate(2);
    let m = unit(&mut st, 0, "TI-M01");
    activate(&mut st, m, 0);
    yes_all(&mut st);
    let r = st.result().expect("over");
    assert_eq!((r.winner, r.reason.clone()), (Some(0), EndReason::DeckOut));
}

#[test]
fn qa_op09_and_op10_negated_primary_unit_does_not_change_deck_out() {
    let mut cards = deck_out_cards();
    cards.push(act("TI-M03", r#"[{"block": "grant-flag", "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "all", "flag": "effects-negated"}]"#));
    let game = game(&cards);
    for primary in ["TI-L04", "TI-L05"] {
        let mut state = table_in(&game);
        state.players[0].zones[LEADER].clear();
        put(&mut state, 0, LEADER, primary);
        state.players[0].zones[DECK].truncate(2);
        let negate = unit(&mut state, 0, "TI-M03");
        let mill = unit(&mut state, 0, "TI-M01");
        activate(&mut state, negate, 0);
        activate(&mut state, mill, 0);
        let result = state.result().expect("normal deck-out rule applies");
        assert_eq!((result.winner, result.reason.clone()), (Some(1), EndReason::DeckOut));
    }
}

#[test]
fn a_leader_may_put_off_the_deck_out_loss_to_the_end_of_the_turn() {
    // the player does not lose while the turn goes on (drawing from the empty deck is no loss either), and loses at its end
    let g = game(&deck_out_cards());
    let mut st = table_in(&g);
    st.players[0].zones[LEADER].clear();
    put(&mut st, 0, LEADER, "TI-L05");
    st.players[0].zones[DECK].truncate(2);
    let m = unit(&mut st, 0, "TI-M01");
    activate(&mut st, m, 0);
    yes_all(&mut st);
    assert!(!st.is_over() && st.players[0].deck_out_pending);
    let d = unit(&mut st, 0, "TI-M02");
    activate(&mut st, d, 0);
    yes_all(&mut st);
    assert!(!st.is_over(), "drawing from the empty deck does not lose");
    for _ in 0..10 {
        if st.is_over() {
            break;
        }
        end_phase(&mut st);
        yes_all(&mut st);
    }
    let r = st.result().expect("lost at the end of the turn");
    assert_eq!((r.winner, r.reason.clone(), st.turn), (Some(1), EndReason::DeckOut, 5));
}

#[test]
fn a_condition_on_the_players_own_turn_number() {
    // 6-1: "your second turn or later" counts the controller's own turns
    let g = game(&deck_out_cards());
    let mut st = table_in(&g);
    let d = unit(&mut st, 0, "TI-M02");
    st.turns_taken = vec![1, 1];
    assert!(!can_activate(&st, d));
    st.turns_taken = vec![2, 1];
    assert!(can_activate(&st, d));
}

// ---------------------------------------------------------------------------------------------
// Rules 4-7 (play), 3-10-2-1 (a face-up Life card is open), 8-4-4 (choose one), 1-3-2 (an impossible action is not done): a selected
// card of the hand or the trash is played or added to the top of the Life cards face up.

fn select_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Select up to 1 {Crew} type card from your trash and play it or add it to the top of your Life cards face-up
        act("TI-P01", r#"[{"block": "select", "filter": {"side": "self", "zone": "trash", "traits": {"any": ["Crew"]}}, "chooser": "self", "pick": {"min": 0, "max": 1}},
                          {"block": "choose", "options": [[{"block": "play", "source": "that-card"}], [{"block": "move", "target": "that-card", "from": "trash", "to": "life", "top": true, "face_up": true}]]}]"#),
    ]
}

#[test]
fn a_selected_card_is_played_or_added_to_the_life_cards_face_up() {
    let g = game(&select_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-P01");
    let c = put(&mut st, 0, TRASH, "TC-R01");
    let e = put(&mut st, 0, TRASH, "TC-E03");
    activate(&mut st, a, 0);
    choose(&mut st, c);
    assert_eq!(purpose(&st), Some(Purpose::ChooseOne));
    st.apply(Choice::Mode { index: 0 }).unwrap();
    yes_all(&mut st);
    assert_eq!(where_is(&st, c), Some((0, CHAR)), "played");
    // an Event can be selected; added to Life face up it lies on top, open to both players
    let life = n(&st, 0, LIFE);
    st.used.clear();
    activate(&mut st, a, 0);
    choose(&mut st, e);
    st.apply(Choice::Mode { index: 1 }).unwrap();
    yes_all(&mut st);
    assert_eq!((n(&st, 0, LIFE), st.players[0].zones[LIFE][0].handle, st.players[0].zones[LIFE][0].face_up), (life + 1, e, true));
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Rules 3-1-7, 3-1-8 (cards placed at the bottom of a deck together: the owner chooses their order), 8-4-4-1: two picks with their
// own tests, placed together.

fn two_pick_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Place up to 1 of your opponent's Characters with a cost of 2 or less and up to 1 Character with a cost of 1
        // or less at the bottom of the owner's deck in any order
        act("TI-B01", r#"[{"block": "move", "to": "deck", "order": true, "chooser": "self", "pick": {"min": 0, "max": 1},
                          "filter": {"side": "opponent", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 2}]},
                          "also": {"filter": {"side": "any", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 1}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}}]"#),
    ]
}

#[test]
fn two_picks_go_to_the_bottom_of_their_owners_decks_and_each_owner_orders_theirs() {
    let g = game(&two_pick_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-B01");
    let foe2 = unit(&mut st, 1, "TC-R02"); // cost 2
    let foe1 = unit(&mut st, 1, "TC-R01"); // cost 1
    let mine1 = unit(&mut st, 0, "TC-R01");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let first = card_options(&st);
    assert!(first.contains(&foe2) && first.contains(&foe1) && !first.contains(&mine1), "the first pick: the opponent's cost 2 or less");
    choose(&mut st, foe2);
    // the second pick: any Character with a cost of 1 or less
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let second = card_options(&st);
    assert!(second.contains(&foe1) && second.contains(&mine1) && !second.contains(&foe2));
    choose(&mut st, foe1);
    // two cards of the opponent's deck: the opponent orders them (one question, the last goes by itself)
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    choose(&mut st, foe1);
    yes_all(&mut st);
    let deck = &st.players[1].zones[DECK];
    assert_eq!((deck[deck.len() - 2].handle, deck[deck.len() - 1].handle), (foe1, foe2), "the card chosen goes to the bottom first, the last one below it");
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Rules 6-5-3 (playing a card pays its cost), 1-3-1: "the next time you play ... from your hand during this turn, the cost will be
// reduced by N" (one play uses it up).

fn next_play_cards() -> Vec<String> {
    vec![
        // [Activate: Main] The next time you play a {Crew} type Character card with a cost of 2 or more from your hand during this
        // turn, the cost will be reduced by 2
        act("TI-N01", r#"[{"block": "player-rule", "rule": "next-play-cost", "amount": 2, "filter": {"side": "self", "zone": "hand", "kind": "character", "traits": {"any": ["Crew"]}, "stats": [{"stat": "cost", "op": ">=", "value": 2}]}}]"#),
    ]
}

#[test]
fn the_next_matching_play_from_the_hand_costs_less_once() {
    let g = game(&next_play_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-N01");
    dons(&mut st, 0, 3);
    let big = hand(&mut st, 0, "TC-R06"); // {Crew}, cost 3
    let small = hand(&mut st, 0, "TC-R02"); // not {Crew}, cost 2
    let big2 = hand(&mut st, 0, "TC-R06");
    activate(&mut st, a, 0);
    yes_all(&mut st);
    // a card that does not match pays in full and leaves the rule
    play(&mut st, small);
    yes_all(&mut st);
    assert_eq!(ready_dons(&st, 0), 1);
    // the matching card costs 1 now: one DON!! is enough
    assert!(can_play(&st, big));
    play(&mut st, big);
    yes_all(&mut st);
    assert_eq!(ready_dons(&st, 0), 0);
    // used up: the second copy costs 3 again
    st.players[0].zones[COST].iter_mut().for_each(|c| c.rested = false);
    assert!(!st.players[0].rules.iter().any(|_| true));
    assert!(can_play(&st, big2));
    play(&mut st, big2);
    yes_all(&mut st);
    assert_eq!(ready_dons(&st, 0), 0);
}

#[test]
fn qa_op02_p4_r3_and_qa_op12_p8_r2_free_play_keeps_discount() {
    let mut cards = next_play_cards();
    cards.extend(event_cards());
    let game = game(&cards);
    let mut state = table_in(&game);
    let discount = unit(&mut state, 0, "TI-N01");
    let free_play = unit(&mut state, 0, "TI-G05");
    dons(&mut state, 0, 1);
    let free = hand(&mut state, 0, "TC-R06");
    let paid = hand(&mut state, 0, "TC-R06");
    activate(&mut state, discount, 0);
    activate(&mut state, free_play, 0);
    choose(&mut state, free);
    yes_all(&mut state);
    assert_eq!(where_is(&state, free), Some((0, CHAR)));
    assert_eq!(ready_dons(&state, 0), 1);
    play(&mut state, paid);
    assert_eq!(ready_dons(&state, 0), 0);
    assert!(state.players[0].rules.is_empty());
}

#[test]
fn qa_st_01_04_p7_r1_and_qa_op10_p6_r3_allow_noop_orientation_targets() {
    let game = game(&[
        act("TI-N02", r#"[{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 2}}]"#),
        act("TI-N03", r#"[{"block": "ready", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]);
    let mut state = table_in(&game);
    let rest = unit(&mut state, 0, "TI-N02");
    let ready = unit(&mut state, 0, "TI-N03");
    let already_rested = unit(&mut state, 1, "TC-R01");
    let other = unit(&mut state, 1, "TC-R01");
    state.players[1].zones[CHAR][0].rested = true;
    activate(&mut state, rest, 0);
    assert!(card_options(&state).contains(&already_rested));
    choose(&mut state, already_rested);
    assert_eq!(card_options(&state), vec![other]);
    choose(&mut state, other);
    assert!(state.players[1].zones[CHAR].iter().all(|card| card.rested));
    activate(&mut state, ready, 0);
    assert!(card_options(&state).contains(&ready));
    choose(&mut state, ready);
    assert!(!state.players[0].zones[CHAR][1].rested);
}

// ---------------------------------------------------------------------------------------------
// Rules 4-10 (a test of the card an effect acted on), 3-1 (the trash is open): "Trash 1 card from the top of your deck. If the trashed
// card has a cost of 4 or more, ..."

#[test]
fn the_card_trashed_from_the_deck_is_remembered_and_tested() {
    let cards = vec![act("TI-T01", r#"[{"block": "mill", "count": 1, "remember": true}, {"block": "if", "conditions": [{"cond": "that-card", "filter": {"stats": [{"stat": "cost", "op": ">=", "value": 4}]}}], "actions": [{"block": "draw", "count": 1}]}]"#)];
    let g = game(&cards);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TI-T01");
    let b = unit(&mut st, 0, "TI-T01");
    // the top card costs 1: nothing drawn
    let h0 = n(&st, 0, HAND);
    activate(&mut st, a, 0);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0);
    // a cost 4 card on top: drawn
    let big = put(&mut st, 0, DECK, "TC-R04");
    let c = st.players[0].zones[DECK].pop().unwrap();
    st.players[0].zones[DECK].insert(0, c);
    activate(&mut st, b, 0);
    yes_all(&mut st);
    assert_eq!((where_is(&st, big), n(&st, 0, HAND)), (Some((0, TRASH)), h0 + 1));
}

// ---------------------------------------------------------------------------------------------
// Random games over the feature cards: every game finishes, replays, saves and loads, samples, and hides what it must.

fn feature_cards() -> Vec<String> {
    let mut v = Vec::new();
    v.extend(event_cards());
    v.extend(cause_cards().into_iter().filter(|c| !c.contains(r#""kind": "leader""#)));
    v.extend(alt_cards());
    v.extend(lock_cards());
    v.extend(given_cards());
    v.extend(small_cards());
    v.extend(attack_cards());
    v.extend(select_cards());
    v.extend(two_pick_cards());
    v.extend(next_play_cards());
    v.push(act("TI-T01", r#"[{"block": "mill", "count": 1, "remember": true}, {"block": "if", "conditions": [{"cond": "that-card", "filter": {"stats": [{"stat": "cost", "op": ">=", "value": 4}]}}], "actions": [{"block": "draw", "count": 1}]}]"#));
    v
}

/// Coverage marks every feature must hit in the random games.
fn feature_marks() -> Vec<&'static str> {
    vec![
        "once-group", "on-damaged", "by-card", "cond-attack-target", "cost-alternative-asked", "cost-alternative", "grant-skip-refresh-resource", "move-given-target", "move-given-card",
        "cost-detach-chosen", "no-play-by-effect", "attack-limit", "move-that-card-from-zone", "move-second-pick", "next-play-cost-used", "mill-remember",
    ]
}

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let feats = feature_cards();
    files.push(("cards/test/TI-L05.json".to_string(), leader_with("TI-L05", r#"{"deck_out": "end-of-turn"}"#)));
    let half = feats.len().div_ceil(2);
    for (k, part) in feats.chunks(half).enumerate() {
        let leader = if k == 0 { "TC-L01" } else { "TI-L05" };
        let mut entries = vec![format!(r#"{{"id": "{leader}", "count": 1}}"#), r#"{"id": "TC-DON", "count": 10}"#.to_string()];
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
            let n = (50 - total).min(4);
            entries.push(format!(r#"{{"id": "{id}", "count": {n}}}"#));
            total += n;
        }
        assert_eq!(total, 50, "the feature deck needs 50 cards");
        files.push((format!("decks/w2i-{k}.json"), format!(r#"{{"id": "w2i-{k}", "name": "Wave 2 I {k}", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

/// A position worth a save and a sample at every step.
fn interesting(st: &State) -> bool {
    st.prompt.as_ref().is_some_and(|p| matches!(p.purpose, Purpose::Pick | Purpose::CostAlternative | Purpose::MoveGiven | Purpose::BottomOrder | Purpose::ChooseOne | Purpose::CostPick))
}

#[test]
fn random_games_with_the_new_features_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..40u64 {
        let decks = match seed % 3 {
            0 => ["w2i-0", "w2i-1"],
            1 => ["w2i-1", "w2i-0"],
            _ => ["w2i-1", "w2i-1"],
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
    let missing: Vec<&str> = feature_marks().into_iter().filter(|m| hits.get(m).copied().unwrap_or(0) == 0).collect();
    assert!(missing.is_empty(), "never ran: {missing:?}\n{hits:?}");
}
