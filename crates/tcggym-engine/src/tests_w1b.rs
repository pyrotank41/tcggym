//! costs, choices and running other effects, proven on **original** test cards (inline JSON,
//! shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules text is copied.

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
const STAGE: usize = 6;
const DON_DECK: usize = 7;
const COST: usize = 8;

fn game(cards: &[String]) -> Arc<Game> {
    let refs: Vec<&str> = cards.iter().map(|s| s.as_str()).collect();
    with_cards(&refs)
}

/// A character with the given effects (JSON list text).
fn ch(id: &str, effects: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "character", "stats": {{"cost": 2, "power": 3000, "counter": 1000}}, "colors": ["red"], "traits": ["Crew"], "effects": {effects}, "text": "test"}}"#)
}

/// A zero-cost event with the given effects.
fn ev(id: &str, effects: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "event", "stats": {{"cost": 0}}, "colors": ["red"], "traits": ["Crew"], "effects": {effects}, "text": "test"}}"#)
}

fn activate(st: &mut State, card: Handle) {
    st.apply(Choice::Activate { card, effect: 0 }).unwrap_or_else(|e| panic!("activate {card:?}: {e}"));
}

fn can_activate(st: &State, card: Handle) -> bool {
    st.legal_choices().contains(&Choice::Activate { card, effect: 0 })
}

fn pick_mode(st: &mut State, index: usize) {
    st.apply(Choice::Mode { index }).unwrap_or_else(|e| panic!("mode {index}: {e}"));
}

// ---------------------------------------------------------------------------------------------
// cost-trash-self, cost-place-self-to-deck, cost-return-card (this card) — rules 8-3-1, 8-3-1-3, 3-1-6, 10-2-1-3

#[test]
fn trashing_this_character_as_a_cost_moves_it_without_a_ko_and_the_effect_still_resolves() {
    // "[Activate: Main] You may trash this Character: draw 1 card." Rule 10-2-1-3: trashed by a cost is not K.O.'d, so its
    // [On K.O.] does not activate; leaving the field still counts (3-1-6). The effect after the colon resolves (8-3-1).
    let c = ch(
        "TX-B01",
        r#"[{"trigger": "activate", "cost": {"move_self": {"to": "trash"}}, "actions": [{"block": "draw", "count": 1}]},
            {"trigger": "on-destroyed", "actions": [{"block": "draw", "count": 3}]},
            {"trigger": "on-leave", "actions": [{"block": "draw", "count": 1}]}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    let u = unit(&mut st, 0, "TX-B01");
    assert!(can_activate(&st, u));
    let before = n(&st, 0, HAND);
    activate(&mut st, u);
    settle(&mut st);
    assert_eq!(where_is(&st, u), Some((0, TRASH)));
    assert_eq!(n(&st, 0, HAND), before + 2, "the activated draw and the leave draw, never the K.O. draw");
    assert!(!can_activate(&st, u), "a card in the trash has no activate ability to start");
}

#[test]
fn a_cost_that_moves_this_card_cannot_be_paid_by_a_leader_and_places_on_the_bottom_or_returns_to_hand() {
    // Rule 3-6-3: the Leader never leaves its area, so "trash this" cannot be paid by it (8-3-1-3: then the effect cannot
    // be activated). "Place this Character at the bottom of the owner's deck" and "return this Character to the owner's hand".
    let to_deck = ch("TX-B02", r#"[{"trigger": "activate", "cost": {"move_self": {"to": "deck"}}, "actions": [{"block": "draw", "count": 1}]}]"#);
    let to_hand = ch("TX-B03", r#"[{"trigger": "activate", "cost": {"move_self": {"to": "hand"}}, "actions": [{"block": "draw", "count": 1}]}]"#);
    let lead = r#"{"id": "TX-B04", "name": "Test leader", "kind": "leader", "stats": {"power": 5000, "life": 5}, "colors": ["red"], "traits": [],
        "effects": [{"trigger": "activate", "cost": {"move_self": {"to": "trash"}}, "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#;
    let g = game(&[to_deck, to_hand, lead.to_string()]);
    let mut st = table_in(&g);
    st.players[0].zones[LEADER].clear();
    let l = put(&mut st, 0, LEADER, "TX-B04");
    assert!(!can_activate(&st, l), "a leader cannot pay a cost that moves it");
    let a = unit(&mut st, 0, "TX-B02");
    activate(&mut st, a);
    assert_eq!(st.players[0].zones[DECK].last().map(|c| c.handle), Some(a), "at the bottom of the deck (the draw took the top)");
    let b = unit(&mut st, 0, "TX-B03");
    activate(&mut st, b);
    assert_eq!(where_is(&st, b), Some((0, HAND)));
}

#[test]
fn a_once_per_turn_ability_whose_cost_trashes_the_card_may_be_used_again_by_the_same_card_played_back() {
    // Rule 10-2-13-4: a card that moves and comes back is a new card; 10-2-13-5: an ability counts as used once its cost is
    // being paid. The use is noted before the cost moves the card, so the card that comes back is not blocked.
    let c = ch("TX-B05", r#"[{"trigger": "activate", "once_per_turn": "card", "cost": {"move_self": {"to": "hand"}}, "actions": [{"block": "draw", "count": 1}]}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 4);
    let u = unit(&mut st, 0, "TX-B05");
    activate(&mut st, u);
    assert_eq!(where_is(&st, u), Some((0, HAND)));
    play(&mut st, u);
    settle(&mut st);
    assert_eq!(where_is(&st, u), Some((0, CHAR)));
    assert!(can_activate(&st, u), "the card played back is a new card with an unused ability");
}

// ---------------------------------------------------------------------------------------------
// cost-rest-other-card, cost-return-card, cost-ko-own-character, cost-trash-own-card-variant, cost-give-power
// (rules 8-3-1, 8-3-1-1, 8-3-1-3, 8-3-1-3-1, 1-3-3, 10-2-1-3, 3-1-2)

#[test]
fn resting_one_of_your_cards_as_a_cost_may_rest_don_or_a_character_and_needs_an_active_one() {
    // "You may rest 1 of your cards": rule 3-1-2, the field holds the Leader, Character, Stage and cost areas (DON!! count).
    let c = ch(
        "TX-B10",
        r#"[{"trigger": "activate", "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "self", "zones": ["character", "leader", "stage", "cost-area"], "other_than_source": true}}]},
             "actions": [{"block": "draw", "count": 1}]}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    let u = unit(&mut st, 0, "TX-B10");
    st.players[0].zones[LEADER][0].rested = true;
    assert!(!can_activate(&st, u), "nothing active to rest but the card itself");
    dons(&mut st, 0, 1);
    let d = st.players[0].zones[COST][0].handle;
    assert!(can_activate(&st, u));
    activate(&mut st, u);
    // one card in a public area to choose: nothing hidden, answered by itself
    assert!(inst(&st, d).rested, "the DON!! was rested to pay");
    assert!(!inst(&st, u).rested);
    // two candidates: a question
    st.players[0].zones[COST][0].rested = false;
    let other = unit(&mut st, 0, "TC-R01");
    let mut st2 = st.clone();
    activate(&mut st2, u);
    assert_eq!(purpose(&st2), Some(Purpose::CostPick));
    assert_eq!(card_options(&st2), vec![other, d], "your active cards other than this one (the leader is rested)");
    choose(&mut st2, other);
    assert!(inst(&st2, other).rested);
    assert_eq!(purpose(&st2), None, "paid; the draw resolved");
}

#[test]
fn a_cost_that_becomes_impossible_while_it_is_paid_is_paid_as_far_as_possible_and_the_effect_does_not_resolve() {
    // Rule 8-3-1-3-1. "Rest this Character and 1 of your Characters" written without "other than this card": the check sees
    // the card itself as a candidate, but resting it first (the part that asks nothing) leaves no active Character.
    let c = ch(
        "TX-B11",
        r#"[{"trigger": "activate", "cost": {"tire_self": true, "choose": [{"block": "rest", "count": 1, "filter": {"side": "self", "zone": "character"}}]},
             "actions": [{"block": "draw", "count": 1}]}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    let u = unit(&mut st, 0, "TX-B11");
    assert!(can_activate(&st, u));
    let before = n(&st, 0, HAND);
    activate(&mut st, u);
    assert!(inst(&st, u).rested, "the part that could be paid was paid");
    assert_eq!(n(&st, 0, HAND), before, "the effect after the colon did not resolve");
    assert!(st.stack.is_empty());
}

#[test]
fn returning_a_character_to_hand_and_ko_ing_your_own_character_as_costs() {
    // "Return 1 of your Characters to the owner's hand" and "K.O. 1 of your {Crew} type Characters". A K.O. by a cost is a
    // K.O. by an effect (8-1-1: the cost is part of the effect; 10-2-1-3): [On K.O.] activates, and a Character that cannot be
    // K.O.'d by effects cannot be chosen (1-3-3: the prohibition wins).
    let ret = ch("TX-B12", r#"[{"trigger": "activate", "cost": {"choose": [{"block": "move", "to": "hand", "count": 1, "filter": {"side": "self", "zone": "character", "other_than_source": true}}]}, "actions": [{"block": "draw", "count": 1}]}]"#);
    let ko = ch("TX-B13", r#"[{"trigger": "activate", "cost": {"choose": [{"block": "remove", "count": 1, "filter": {"side": "self", "zone": "character", "traits": {"any": ["Crew"]}, "other_than_source": true}}]}, "actions": [{"block": "draw", "count": 1}]}]"#);
    let victim = ch("TX-B14", r#"[{"trigger": "on-destroyed", "actions": [{"block": "draw", "count": 2}]}]"#);
    let g = game(&[ret, ko, victim]);
    let mut st = table_in(&g);
    let r = unit(&mut st, 0, "TX-B12");
    let v = unit(&mut st, 0, "TX-B14");
    activate(&mut st, r);
    assert_eq!(where_is(&st, v), Some((0, HAND)), "the only other Character was returned (one candidate, public: no question)");
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-B13");
    let v = unit(&mut st, 0, "TX-B14");
    let before = n(&st, 0, HAND);
    activate(&mut st, k);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((0, TRASH)));
    assert_eq!(n(&st, 0, HAND), before + 3, "the effect's draw and the [On K.O.] draw of 2");
    // protected: not a candidate, so the cost cannot be paid
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-B13");
    let v = unit(&mut st, 0, "TX-B14");
    let (o, z, i) = st.locate(v).unwrap();
    let fi = g.ruleset.flags.iter().position(|f| f.name == "cannot-be-koed-by-effects").unwrap();
    st.players[o].zones[z][i].grants.push((fi, false));
    assert!(!can_activate(&st, k));
}

#[test]
fn giving_your_active_leader_minus_power_as_a_cost_needs_the_leader_to_be_active() {
    // "You may give your 1 active Leader -5000 power during this turn: draw 1 card."
    let c = ch(
        "TX-B15",
        r#"[{"trigger": "on-play", "cost": {"choose": [{"block": "bonus", "stat": "power", "amount": -5000, "count": 1, "filter": {"side": "self", "zone": "leader", "rested": false}}]}, "actions": [{"block": "draw", "count": 1}]}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 2);
    let h = hand(&mut st, 0, "TX-B15");
    play(&mut st, h);
    assert_eq!(purpose(&st), Some(Purpose::PayCost), "a triggered effect's cost is asked (8-3-1-4)");
    say(&mut st, true);
    let l = leader(&st, 0);
    assert_eq!(power(&st, l), 0, "5000 - 5000");
    // a rested leader cannot pay: yes does nothing
    let mut st = table_in(&g);
    dons(&mut st, 0, 2);
    st.players[0].zones[LEADER][0].rested = true;
    let h = hand(&mut st, 0, "TX-B15");
    let before = n(&st, 0, HAND);
    play(&mut st, h);
    say(&mut st, true);
    assert_eq!(n(&st, 0, HAND), before - 1, "nothing drawn");
}

// ---------------------------------------------------------------------------------------------
// cost-place-from-trash-to-deck, cost-place-other (rules 3-1-7, 3-1-8, 3-2-2, 8-3-1-1)

#[test]
fn placing_cards_from_the_trash_at_the_bottom_in_any_order_asks_the_owner_for_the_order_which_the_opponent_cannot_see() {
    // "You may place 3 cards from your trash at the bottom of your deck in any order": the owner chooses which cards, then
    // their order (3-1-7); the other player cannot confirm the order (3-1-8).
    let c = ch(
        "TX-B20",
        r#"[{"trigger": "activate", "cost": {"choose": [{"block": "move", "to": "deck", "count": 3, "order": true, "filter": {"side": "self", "zone": "trash"}}]}, "actions": [{"block": "draw", "count": 1}]}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    let u = unit(&mut st, 0, "TX-B20");
    let t: Vec<Handle> = (0..2).map(|_| put(&mut st, 0, TRASH, "TC-R01")).collect();
    assert!(!can_activate(&st, u), "two cards cannot pay for three");
    let t3 = put(&mut st, 0, TRASH, "TC-E02");
    let t4 = put(&mut st, 0, TRASH, "TC-R04");
    activate(&mut st, u);
    assert_eq!(purpose(&st), Some(Purpose::CostPick));
    choose(&mut st, t4);
    choose(&mut st, t[0]);
    choose(&mut st, t3);
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder), "the order is asked");
    // the other player sees the three cards leave the trash and the deck grow, nothing about the order
    assert_no_hidden_card_stated(&st, 1);
    let mut opts = card_options(&st);
    opts.sort();
    let mut want = vec![t4, t[0], t3];
    want.sort();
    assert_eq!(opts, want);
    choose(&mut st, t3);
    choose(&mut st, t4);
    // the last card needs no question; the draw resolves
    assert_eq!(purpose(&st), None);
    let lib: Vec<Handle> = st.players[0].zones[DECK].iter().map(|c| c.handle).collect();
    assert_eq!(&lib[lib.len() - 3..], &[t3, t4, t[0]], "top to bottom in the chosen order");
    assert_eq!(st.players[0].known_bottom, vec![t3, t4, t[0]], "the owner knows the order");
    assert!(st.observe(1).known_order.is_empty(), "the opponent knows nothing of it");
}

#[test]
fn placing_a_card_from_your_hand_at_the_bottom_is_a_hidden_choice_and_reveals_the_card_while_it_moves() {
    // "You may place 1 card from your hand at the bottom of your deck": a choice in a secret area is always asked (even with
    // one card); moving a card between two secret areas reveals it (11-2-1) until the effect is over (11-2-2).
    let c = ch(
        "TX-B21",
        r#"[{"trigger": "activate", "cost": {"choose": [{"block": "move", "to": "deck", "count": 1, "filter": {"side": "self", "zone": "hand"}}]}, "actions": [{"block": "rest", "target": "self"}]}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    let u = unit(&mut st, 0, "TX-B21");
    assert!(!can_activate(&st, u), "an empty hand cannot pay");
    let h = hand(&mut st, 0, "TC-E02");
    activate(&mut st, u);
    assert_eq!(purpose(&st), Some(Purpose::CostPick), "asked even though one card can be chosen");
    assert_no_hidden_card_stated(&st, 1);
    choose(&mut st, h);
    assert_eq!(st.players[0].zones[DECK].last().map(|c| c.handle), Some(h));
    assert!(!st.players[0].zones[DECK].last().unwrap().face_up, "face down again once the effect is over");
    assert!(inst(&st, u).rested);
}

#[test]
fn a_cost_written_without_your_may_place_either_players_character_at_the_bottom_of_its_owners_deck() {
    // "You may place 1 Character with a cost of 2 or less at the bottom of the owner's deck" (open question 33: read as any
    // Character). The card goes to its owner's deck; that owner knows it lies at the bottom.
    let c = ch(
        "TX-B22",
        r#"[{"trigger": "activate", "cost": {"choose": [{"block": "move", "to": "deck", "count": 1, "filter": {"side": "any", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 1}]}}]}, "actions": [{"block": "draw", "count": 1}]}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    let u = unit(&mut st, 0, "TX-B22");
    assert!(!can_activate(&st, u), "no Character with a cost of 1 or less (this one costs 2)");
    let theirs = unit(&mut st, 1, "TC-R01");
    activate(&mut st, u);
    assert_eq!(st.players[1].zones[DECK].last().map(|c| c.handle), Some(theirs));
    assert_eq!(st.players[1].known_bottom, vec![theirs]);
}

// ---------------------------------------------------------------------------------------------
// cost-reveal-card (rules 8-3-1, 11-2-2)

#[test]
fn cards_revealed_as_payment_are_unrevealed_before_the_effect_resolves() {
    // CR 11-2-2: a cost reveals cards only until its payment finishes.
    let c = ch(
        "TX-B30",
        r#"[{"trigger": "activate", "cost": {"choose": [{"block": "reveal", "count": 2, "filter": {"side": "self", "zone": "hand", "kind": "event"}}]}, "actions": [{"block": "draw", "count": 1, "up_to": true}]}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    let u = unit(&mut st, 0, "TX-B30");
    let e1 = hand(&mut st, 0, "TC-E02");
    let _r = hand(&mut st, 0, "TC-R01");
    assert!(!can_activate(&st, u), "one Event cannot pay for two");
    let e2 = hand(&mut st, 0, "TC-E02");
    activate(&mut st, u);
    assert_eq!(purpose(&st), Some(Purpose::CostPick));
    assert_eq!(card_options(&st), vec![e1, e2]);
    choose(&mut st, e1);
    assert_eq!(card_options(&st), vec![e2], "a revealed card is not revealed twice");
    let opp = st.observe(1);
    assert!(opp.view.players[0].zones[HAND].face_up.iter().any(|f| f.card.handle == e1), "the opponent sees the revealed card");
    assert_no_hidden_card_stated(&st, 1);
    choose(&mut st, e2);
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    let opp = st.observe(1);
    assert!(opp.view.players[0].zones[HAND].face_up.is_empty());
    let revealed: Vec<_> = opp.view.players[0].turn_log.iter().filter(|mark| mark.kind == "revealed").collect();
    assert_eq!(revealed.len(), 2);
    assert!(revealed.iter().all(|mark| mark.card == "TC-E02" && mark.unit.is_none()));
    assert_no_hidden_card_stated(&st, 1);
}

// ---------------------------------------------------------------------------------------------
// cost-life-to-hand (rules 3-10-2, 4-6-3, 11-2-1, 8-3-1)

#[test]
fn adding_a_life_card_to_the_hand_as_a_cost_takes_the_top_or_the_chosen_end_and_asks_no_trigger_question() {
    let top = ch("TX-B40", r#"[{"trigger": "activate", "cost": {"life": {"count": 1, "from": "top", "to": "hand"}}, "actions": [{"block": "rest", "target": "self"}]}]"#);
    let either = ch("TX-B41", r#"[{"trigger": "activate", "cost": {"life": {"count": 1, "from": "top-or-bottom", "to": "hand"}}, "actions": [{"block": "rest", "target": "self"}]}]"#);
    let g = game(&[top, either]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-B40");
    let first = st.players[0].zones[LIFE][0].handle;
    activate(&mut st, a);
    assert_eq!(where_is(&st, first), Some((0, HAND)), "the top card (3-10-2)");
    assert_eq!(purpose(&st), None, "no [Trigger] question: only damage asks one (4-6-3)");
    let b = unit(&mut st, 0, "TX-B41");
    let bottom = st.players[0].zones[LIFE].last().unwrap().handle;
    activate(&mut st, b);
    assert_eq!(purpose(&st), Some(Purpose::TopOrBottom));
    assert_eq!(options(&st), vec![Opt::Yes, Opt::No]);
    assert_no_hidden_card_stated(&st, 1);
    say(&mut st, false);
    assert_eq!(where_is(&st, bottom), Some((0, HAND)), "the bottom card");
    assert!(inst(&st, b).rested);
    // one life card left: the top is the bottom, nothing to ask; no life card: cannot pay
    let mut st = table_in(&g);
    st.players[0].zones[LIFE].truncate(1);
    let b = unit(&mut st, 0, "TX-B41");
    activate(&mut st, b);
    assert_eq!(purpose(&st), None);
    assert_eq!(n(&st, 0, LIFE), 0);
    let c = unit(&mut st, 0, "TX-B40");
    assert!(!can_activate(&st, c));
}

#[test]
fn trashing_cards_from_the_top_of_the_deck_and_returning_active_don_as_costs() {
    // "You may trash 2 cards from the top of your deck" and "return 2 of your active DON!! cards to your DON!! deck": only
    // untired DON!! of the cost area count (rule 4-4-2: given DON!! are neither active nor rested).
    let mill = ch("TX-B50", r#"[{"trigger": "activate", "cost": {"mill": 2}, "actions": [{"block": "rest", "target": "self"}]}]"#);
    let don = ch("TX-B51", r#"[{"trigger": "activate", "cost": {"return_active_resources": 2}, "actions": [{"block": "rest", "target": "self"}]}]"#);
    let g = game(&[mill, don]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-B50");
    let top2: Vec<Handle> = st.players[0].zones[DECK][..2].iter().map(|c| c.handle).collect();
    activate(&mut st, a);
    assert!(top2.iter().all(|h| where_is(&st, *h) == Some((0, TRASH))));
    st.players[0].zones[DECK].truncate(1);
    let a2 = unit(&mut st, 0, "TX-B50");
    assert!(!can_activate(&st, a2), "one card cannot pay for two");
    let b = unit(&mut st, 0, "TX-B51");
    dons(&mut st, 0, 3);
    st.players[0].zones[COST][0].rested = true;
    st.players[0].zones[COST][1].rested = true;
    assert!(!can_activate(&st, b), "one active DON!! cannot pay for two");
    st.players[0].zones[COST][1].rested = false;
    activate(&mut st, b);
    assert_eq!(n(&st, 0, COST), 1);
    assert_eq!(rested_dons(&st, 0), 1, "the rested one stayed");
    assert_eq!(n(&st, 0, DON_DECK), 2);
}

// ---------------------------------------------------------------------------------------------
// trigger-with-cost (rules 10-1-5, 8-4-1, 8-3-1-3, 8-3-1-4)

/// Put a card on top of seat `victim`'s life and attack their leader; stop at the taken-card question.
fn hit_with_top_life(st: &mut State, victim: usize, card: &str) -> Handle {
    let h = put(st, victim, LIFE, card);
    let last = st.players[victim].zones[LIFE].pop().unwrap();
    st.players[victim].zones[LIFE].insert(0, last);
    let a = unit(st, 1 - victim, "TC-R23");
    let l = leader(st, victim);
    st.apply(Choice::Attack { action: 2, attacker: a, target: AttackTarget::Unit { card: l } }).unwrap();
    while purpose(st) == Some(Purpose::Respond) {
        st.apply(Choice::Pass).unwrap();
    }
    assert_eq!(purpose(st), Some(Purpose::Taken));
    h
}

fn trigger_card() -> String {
    // a [Trigger] that may discard one card as a cost to play the card itself
    r#"{"id": "TX-B60", "name": "Test TX-B60", "kind": "character", "stats": {"cost": 4, "power": 5000, "counter": 1000}, "colors": ["green"], "traits": [],
        "effects": [{"trigger": "on-taken", "cost": {"discard": {"count": 1}}, "actions": [{"block": "play", "source": "self"}]}], "text": "test"}"#
        .to_string()
}

#[test]
fn a_trigger_with_a_cost_is_paid_as_part_of_saying_yes_after_the_card_is_revealed() {
    let g = game(&[trigger_card()]);
    let mut st = table_in(&g);
    let keep = hand(&mut st, 1, "TC-R01");
    let h = hit_with_top_life(&mut st, 1, "TX-B60");
    say(&mut st, true);
    // revealed (it left the hand for the trash) before paying, so it cannot pay for itself; the discard is asked
    assert_eq!(purpose(&st), Some(Purpose::CostDiscard));
    assert_eq!(card_options(&st), vec![keep]);
    assert_no_hidden_card_stated(&st, 0);
    choose(&mut st, keep);
    assert_eq!(where_is(&st, h), Some((1, CHAR)), "played for free from the trash");
    assert_eq!(where_is(&st, keep), Some((1, TRASH)));
}

#[test]
fn a_trigger_whose_cost_cannot_be_paid_leaves_the_card_in_the_hand_exactly_as_saying_no() {
    // Rule 8-3-1-3: the cost cannot be paid, so the [Trigger] cannot be activated; the card goes to the hand unrevealed
    // (10-1-5-2). The opponent's observation is the same after "yes" as after "no".
    let g = game(&[trigger_card()]);
    let mut st = table_in(&g);
    let h = hit_with_top_life(&mut st, 1, "TX-B60");
    assert_eq!(n(&st, 1, HAND), 0, "the checked card has not entered the hand");
    let mut yes = st.clone();
    say(&mut yes, true);
    let mut no = st.clone();
    say(&mut no, false);
    assert_eq!(where_is(&yes, h), Some((1, HAND)));
    assert!(!inst(&yes, h).face_up);
    assert_eq!(yes.observe(0).view, no.observe(0).view, "the opponent cannot tell yes from no");
    assert_eq!(yes.save().players, no.save().players);
}

#[test]
fn a_trigger_with_a_don_return_cost_and_the_loader_rules_for_trigger_costs() {
    // "[Trigger] DON!! -1: play this card."
    let don = r#"{"id": "TX-B61", "name": "Test TX-B61", "kind": "character", "stats": {"cost": 4, "power": 5000}, "colors": ["green"], "traits": [],
        "effects": [{"trigger": "on-taken", "cost": {"return_resources": 1}, "actions": [{"block": "play", "source": "self"}]}], "text": "test"}"#;
    let g = game(&[don.to_string()]);
    let mut st = table_in(&g);
    dons(&mut st, 1, 1);
    let h = hit_with_top_life(&mut st, 1, "TX-B61");
    say(&mut st, true);
    assert_eq!(where_is(&st, h), Some((1, CHAR)));
    assert_eq!(n(&st, 1, DON_DECK), 1);
    // two on-taken effects with a cost: refused
    let two = r#"{"id": "TX-B62", "name": "Test TX-B62", "kind": "event", "stats": {"cost": 1}, "colors": ["green"], "traits": [],
        "effects": [{"trigger": "on-taken", "cost": {"return_resources": 1}, "actions": [{"block": "draw", "count": 1}]}, {"trigger": "on-taken", "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#;
    let mut files = op_files();
    files.push(("cards/test/TX-B62.json".into(), two.into()));
    let e = Game::load(&files).err().expect("refused").to_string();
    assert!(e.contains("only `on-taken` effect"), "{e}");
}

// ---------------------------------------------------------------------------------------------
// modal-choice (rules 8-4-4, 1-3-7, 4-10)

fn modal() -> String {
    // "Choose one: draw 2 cards / rest up to 1 of your opponent's Characters. Then, draw 1 card."
    ev(
        "TX-B70",
        r#"[{"trigger": "on-play", "actions": [{"block": "choose", "options": [
            [{"block": "draw", "count": 2}],
            [{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "check", "conditions": [{"cond": "zone-count", "zone": "hand", "op": ">=", "value": 99}]}, {"block": "draw", "count": 5}]
        ]}, {"block": "draw", "count": 1}]}]"#,
    )
}

#[test]
fn choose_one_carries_out_only_the_chosen_option_then_the_rest_of_the_effect() {
    let opp_choice = ev("TX-B71", r#"[{"trigger": "on-play", "actions": [{"block": "choose", "chooser": "opponent", "options": [[{"block": "draw", "count": 1}], [{"block": "draw", "count": 3}]]}]}]"#);
    let g = game(&[modal(), opp_choice]);
    let mut st = table_in(&g);
    let e = hand(&mut st, 0, "TX-B70");
    let before = n(&st, 0, HAND);
    play(&mut st, e);
    assert_eq!(purpose(&st), Some(Purpose::ChooseOne));
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1)]);
    pick_mode(&mut st, 0);
    assert_eq!(n(&st, 0, HAND), before - 1 + 2 + 1, "option 1 (draw 2), never option 2, then the shared draw");
    // option 2: its "if" fails, so the rest of the text is not resolved (4-10-1)
    let mut st = table_in(&g);
    let o = unit(&mut st, 1, "TC-R01");
    let e = hand(&mut st, 0, "TX-B70");
    let before = n(&st, 0, HAND);
    play(&mut st, e);
    pick_mode(&mut st, 1);
    assert_eq!(purpose(&st), Some(Purpose::Pick), "\"up to 1\": the player may also choose none");
    choose(&mut st, o);
    assert!(inst(&st, o).rested);
    assert_eq!(n(&st, 0, HAND), before - 1);
    // the opponent chooses
    let mut st = table_in(&g);
    let e = hand(&mut st, 0, "TX-B71");
    play(&mut st, e);
    assert_eq!(st.prompt.as_ref().map(|p| (p.player, p.purpose)), Some((1, Purpose::ChooseOne)));
    let before = n(&st, 0, HAND);
    pick_mode(&mut st, 0);
    assert_eq!(n(&st, 0, HAND), before + 1);
}

#[test]
fn choose_one_refuses_nesting_and_needs_two_options() {
    for (bad, what) in [
        (r#"[{"block": "choose", "options": [[{"block": "draw", "count": 1}]]}]"#, "2 to 8 options"),
        (r#"[{"block": "choose", "options": [[{"block": "choose", "options": [[{"block": "draw", "count": 1}], [{"block": "draw", "count": 1}]]}], [{"block": "draw", "count": 1}]]}]"#, "inside another"),
    ] {
        let c = ev("TX-B72", &format!(r#"[{{"trigger": "on-play", "actions": {bad}}}]"#));
        let mut files = op_files();
        files.push(("cards/test/TX-B72.json".into(), c));
        let e = Game::load(&files).err().expect("refused").to_string();
        assert!(e.contains(what), "{e}");
    }
}

#[test]
fn cost_parts_are_checked_when_the_pack_loads() {
    for (cost, what) in [
        (r#"{"move_self": {"to": "character"}}"#, "not a unit zone"),
        (r#"{"choose": [{"block": "remove", "count": 1, "filter": {"side": "opponent", "zone": "character"}}]}"#, "own cards"),
        (r#"{"choose": [{"block": "draw", "count": 1}]}"#, "cost part is"),
        (r#"{"choose": [{"block": "move", "to": "hand", "count": 2, "order": true, "filter": {"side": "self", "zone": "trash"}}]}"#, "`order` goes with"),
        (r#"{"choose": [{"block": "rest", "count": 1, "chooser": "self", "filter": {"side": "self", "zone": "character"}}]}"#, "leave this out"),
        (r#"{"life": {"count": 2, "from": "top-or-bottom", "to": "hand"}}"#, "exactly 1"),
        (r#"{"mill": 0}"#, "between 1 and 1000"),
    ] {
        let c = ch("TX-B73", &format!(r#"[{{"trigger": "activate", "cost": {cost}, "actions": [{{"block": "draw", "count": 1}}]}}]"#));
        let mut files = op_files();
        files.push(("cards/test/TX-B73.json".into(), c));
        let e = Game::load(&files).err().expect("refused").to_string();
        assert!(e.contains(what), "{cost}: {e}");
    }
}

// ---------------------------------------------------------------------------------------------
// random games with every new piece

fn feature_cards() -> Vec<String> {
    vec![
        ch("TX-BW1", r#"[{"trigger": "activate", "cost": {"move_self": {"to": "trash"}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        ch("TX-BW2", r#"[{"trigger": "activate", "once_per_turn": "card", "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "self", "zones": ["character", "leader", "stage", "cost-area"], "other_than_source": true}}]}, "actions": [{"block": "bonus", "stat": "power", "amount": 1000, "target": "self"}]}]"#),
        ch("TX-BW3", r#"[{"trigger": "on-play", "cost": {"choose": [{"block": "move", "to": "deck", "count": 2, "order": true, "filter": {"side": "self", "zone": "trash"}}]}, "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]}]"#),
        ch("TX-BW4", r#"[{"trigger": "on-attack", "cost": {"life": {"count": 1, "from": "top-or-bottom", "to": "hand"}}, "actions": [{"block": "bonus", "stat": "power", "amount": 2000, "target": "self"}]}]"#),
        ch("TX-BW5", r#"[{"trigger": "activate", "cost": {"choose": [{"block": "reveal", "count": 1, "filter": {"side": "self", "zone": "hand", "kind": "event"}}]}, "actions": [{"block": "draw", "count": 1}]}]"#),
        ev("TX-BW6", r#"[{"trigger": "on-play", "actions": [{"block": "choose", "options": [[{"block": "draw", "count": 1}], [{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]]}]},
                       {"trigger": "on-taken", "cost": {"discard": {"count": 1}}, "actions": [{"block": "draw", "count": 2}]}]"#),
        ch("TX-BW7", r#"[{"trigger": "activate", "cost": {"mill": 1, "choose": [{"block": "move", "to": "hand", "count": 1, "filter": {"side": "self", "zone": "character", "other_than_source": true}}]}, "actions": [{"block": "draw", "count": 1}]},
                       {"trigger": "on-taken", "cost": {"return_resources": 1}, "actions": [{"block": "play", "source": "self"}]}]"#),
        ch("TX-BW8", r#"[{"trigger": "activate", "cost": {"return_active_resources": 1}, "actions": [{"block": "choose", "chooser": "opponent", "options": [[{"block": "draw", "count": 1}], [{"block": "discard", "count": 1, "who": "opponent"}]]}]}]"#),
    ]
}

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string(), r#"{"id": "TC-E02", "count": 4}"#.to_string(), r#"{"id": "TC-R01", "count": 4}"#.to_string()];
    for c in feature_cards() {
        let v: serde_json::Value = serde_json::from_str(&c).unwrap();
        let id = v["id"].as_str().unwrap().to_string();
        entries.push(format!(r#"{{"id": "{id}", "count": 4}}"#));
        files.push((format!("cards/test/{id}.json"), c));
    }
    for (id, k) in [("TC-R03", 4), ("TC-R15", 4), ("TC-R22", 2)] {
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
    }
    files.push(("decks/w1b-red.json".to_string(), format!(r#"{{"id": "w1b-red", "name": "Wave 1 B", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_the_new_costs_and_choices_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..12u64 {
        let decks = if seed % 2 == 0 { ["w1b-red", "w1b-red"] } else { ["test-green", "w1b-red"] };
        let mut st = State::new(g.clone(), seed, &decks).unwrap();
        let mut rng = crate::Rng::new(seed * 37 + 11);
        for step in 0..20000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            if step % 5 == 0 || st.prompt.as_ref().is_some_and(|p| matches!(p.purpose, Purpose::CostPick | Purpose::TopOrBottom | Purpose::ChooseOne | Purpose::BottomOrder)) {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}"));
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
    assert_eq!(finished, 12);
    let hits = crate::cov::take();
    for m in ["cost-move-self", "cost-pick", "cost-order", "cost-life-top", "cost-life-bottom", "cost-mill", "sample-hidden-cost", "cost-return-active-resources", "choose-one", "choose-one-by-opponent", "trigger-cost-paid"] {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "{m} never ran: {hits:?}");
    }
}

#[test]
fn stage_constant_is_the_stage_zone() {
    // keeps the zone list of this file in step with the ruleset
    let g = game(&[]);
    assert_eq!(g.ruleset.zones[STAGE].name, "stage");
    assert_eq!(g.ruleset.zones[DON_DECK].name, "don-deck");
}
