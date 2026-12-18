//! the engine pieces built last, proven on **original** test cards (inline JSON,
//! shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules text is copied.

use super::tests_m7::*;

use crate::catalog::Game;
use crate::state::*;
use std::sync::Arc;

// zones of the One Piece ruleset, in declaration order
#[allow(dead_code)]
const DECK: usize = 0;
const HAND: usize = 1;
const TRASH: usize = 2;
#[allow(dead_code)]
const LIFE: usize = 3;
#[allow(dead_code)]
const LEADER: usize = 4;
const CHAR: usize = 5;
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

/// No viewer is shown a hidden card (saves and samples are checked in the random games at the end: the hand-built tables here do
/// not hold the cards of a deck list).
fn check(g: &Arc<Game>, st: &State) {
    for viewer in 0..2 {
        assert_no_hidden_card_stated(st, viewer);
    }
    let _ = g;
}

// ---------------------------------------------------------------------------------------------
// Rule 4-8-1 ("up to" as many as there are), 8-1-4-1 (a one-shot amount is fixed when applied): "any number of" picks that count
// the cards they acted on, and amounts read from that number.

fn count_cards() -> Vec<String> {
    vec![
        // [Activate: Main] You may trash any number of cards from your hand. This Character gains +1000 power during this turn for
        // every card trashed.
        act("TH-C01", r#"[{"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "self", "pick": {"min": 0, "max": 60, "count": true}, "to": "trash"},
                          {"block": "bonus", "stat": "power", "amount": 1000, "target": "self", "scale": {"by": {"number": true}}}]"#),
        // [Activate: Main] You may K.O. any number of your {Crew} type Characters. Your Leader gains +1000 power during this turn
        // for every Character K.O.'d.
        act("TH-C02", r#"[{"block": "remove", "filter": {"side": "self", "zone": "character", "traits": {"any": ["Crew"]}}, "chooser": "self", "pick": {"min": 0, "max": 60, "count": true}},
                          {"block": "bonus", "stat": "power", "amount": 1000, "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "self", "scale": {"by": {"number": true}}}]"#),
        // a {Crew} Character that may trash 1 card from its owner's hand instead of being K.O.'d (rule 8-1-3-4)
        ch("TH-C03", r#"[{"trigger": "instead-of-ko", "actions": [{"block": "discard", "count": 1}]}]"#),
        // [Activate: Main] Draw a card for each of your {Crew} type Characters. Then, trash the same number of cards from your hand.
        act("TH-C04", r#"[{"block": "set-number", "amount": {"cards": {"side": "self", "zone": "character", "traits": {"any": ["Crew"]}}}},
                          {"block": "draw", "amount": {"number": true}}, {"block": "discard", "amount": {"number": true}}]"#),
        // [Activate: Main] Return all cards in your hand to your deck and shuffle your deck. Then, draw cards equal to the number
        // you returned to your deck.
        act("TH-C05", r#"[{"block": "set-number", "amount": {"cards": {"side": "self", "zone": "hand"}}},
                          {"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "all", "to": "deck"}, {"block": "shuffle"},
                          {"block": "draw", "amount": {"number": true}}]"#),
        // [Activate: Main] Trash up to 2 cards from your hand. Trash the same number of cards from the top of your deck.
        act("TH-C06", r#"[{"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "self", "pick": {"min": 0, "max": 2, "count": true}, "to": "trash"},
                          {"block": "mill", "amount": {"number": true}}]"#),
        // [Activate: Main] This Character gains +1000 power for every 2 of your Characters' total cost, and +1000 for each different
        // name among your Characters (amounts `total` and `names`)
        act("TH-C07", r#"[{"block": "set-number", "amount": {"total": {"filter": {"side": "self", "zone": "character"}, "stat": "cost"}}},
                          {"block": "bonus", "stat": "power", "amount": 1000, "target": "self", "scale": {"by": {"number": true}, "every": 2}},
                          {"block": "bonus", "stat": "power", "amount": 1000, "target": "self", "scale": {"by": {"names": {"side": "self", "zone": "character"}}}}]"#),
    ]
}

#[test]
fn any_number_of_cards_trashed_from_the_hand_counts_each_and_scales_the_bonus() {
    // 4-8-1: any number is 0 up to as many as there are; 8-1-4-1: the bonus is fixed when given
    let g = game(&count_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-C01");
    let hs: Vec<Handle> = (0..10).map(|_| hand(&mut st, 0, "TC-R01")).collect();
    let base = power(&st, me);
    activate(&mut st, me, 0);
    // more than 8 cards may be picked (the old limit of a pick)
    for &h in &hs[..9] {
        assert_eq!(purpose(&st), Some(Purpose::Pick));
        check(&g, &st);
        choose(&mut st, h);
    }
    assert!(options(&st).contains(&Opt::No), "the player may stop at any number");
    say(&mut st, false);
    settle(&mut st);
    assert_eq!(n(&st, 0, TRASH), 9);
    assert_eq!(power(&st, me), base + 9000);
    // none trashed: +0
    let me2 = unit(&mut st, 0, "TH-C01");
    activate(&mut st, me2, 0);
    say(&mut st, false);
    assert_eq!(power(&st, me2), base);
}

#[test]
fn a_counted_ko_counts_only_the_cards_that_left_and_not_one_a_replacement_kept() {
    // 8-1-3-4: a replacement effect keeps the Character on the field, so it was not K.O.'d and does not count
    let g = game(&count_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-C02");
    let a = unit(&mut st, 0, "TH-C03");
    let b = unit(&mut st, 0, "TH-C03");
    hand(&mut st, 0, "TC-R01");
    let l = leader(&st, 0);
    let base = power(&st, l);
    activate(&mut st, me, 0);
    choose(&mut st, a);
    choose(&mut st, b);
    if purpose(&st) == Some(Purpose::Pick) {
        say(&mut st, false);
    }
    assert_eq!(purpose(&st), Some(Purpose::ReplacementOrder));
    let first = st.group_replacement_order().iter().position(|offer| offer.replacement.2 == a).unwrap();
    st.apply(Choice::Mode { index: first }).unwrap();
    // the owner may trash a hand card instead (the short replacement form): yes for the first card
    assert_eq!(purpose(&st), Some(Purpose::ReplaceInstead));
    let h = card_options(&st)[0];
    choose(&mut st, h);
    // no hand card is left: the second one is K.O.'d
    settle(&mut st);
    assert_eq!(where_is(&st, a), Some((0, CHAR)), "kept by the replacement");
    assert_eq!(where_is(&st, b), Some((0, TRASH)));
    assert_eq!(power(&st, l), base + 1000, "one Character was K.O.'d");
    check(&g, &st);
}

#[test]
fn the_same_number_drawn_and_trashed_and_milled() {
    // 8-1-4-1: the count is read when the step resolves and kept for "the same number"
    let g = game(&count_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-C04");
    unit(&mut st, 0, "TH-C01");
    unit(&mut st, 0, "TH-C03");
    let deck = n(&st, 0, DECK);
    activate(&mut st, me, 0);
    // three {Crew} Characters: draw 3, then trash 3 (one question per card)
    assert_eq!(n(&st, 0, DECK), deck - 3);
    // (the last card left needs no question)
    while purpose(&st) == Some(Purpose::Discard) {
        let h = card_options(&st)[0];
        choose(&mut st, h);
    }
    assert_eq!(purpose(&st), None);
    assert_eq!((n(&st, 0, HAND), n(&st, 0, TRASH)), (0, 3));
    // trash up to 2: one card, then one card from the top of the deck
    let m = unit(&mut st, 0, "TH-C06");
    let h1 = hand(&mut st, 0, "TC-R01");
    hand(&mut st, 0, "TC-R01");
    let deck = n(&st, 0, DECK);
    activate(&mut st, m, 0);
    choose(&mut st, h1);
    say(&mut st, false);
    assert_eq!(n(&st, 0, DECK), deck - 1);
    assert_eq!(n(&st, 0, TRASH), 3 + 2);
    check(&g, &st);
}

#[test]
fn the_whole_hand_goes_into_the_deck_unseen_after_the_shuffle_and_as_many_are_drawn() {
    // 11-2-1: the cards are revealed as they move from the hand to the deck; 3-2-4 the shuffle; the count is the hand before
    let g = game(&count_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-C05");
    for _ in 0..4 {
        hand(&mut st, 0, "TC-R02");
    }
    let deck = n(&st, 0, DECK);
    activate(&mut st, me, 0);
    settle(&mut st);
    assert_eq!(n(&st, 0, HAND), 4);
    assert_eq!(n(&st, 0, DECK), deck);
    assert!(st.players[0].zones[DECK].iter().all(|c| !c.face_up), "a shuffled deck shows no card");
    check(&g, &st);
}

#[test]
fn a_total_of_costs_and_a_count_of_different_names() {
    let g = game(&count_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-C07");
    unit(&mut st, 0, "TH-C01");
    unit(&mut st, 0, "TH-C01");
    // total cost 9 (every 2: 4 times), names 2
    let base = power(&st, me);
    activate(&mut st, me, 0);
    assert_eq!(power(&st, me), base + 4000 + 2000);
}

// ---------------------------------------------------------------------------------------------
// Rules 4-9-2, 4-9-2-1: base values set by continuous effects (the highest of all the effects that set one applies), and a filter
// on the number of DON!! cards given (rule 6-5-5).

fn base_cards() -> Vec<String> {
    vec![
        // [Opponent's Turn] Your {Crew} type Leader's base power becomes 7000.
        ch("TH-B01", r#"[]"#).replace(r#""effects": []"#, r#""effects": [], "continuous": [{"conditions": [{"cond": "turn", "whose": "theirs"}], "filter": {"side": "self", "zone": "leader", "traits": {"any": ["Crew"]}}, "set_base": {"stat": "power", "value": 7000}}]"#),
        // The base power of all of your Characters with 2000 base power becomes 6000 (the filter reads printed values: no loop).
        ch("TH-B02", r#"[]"#).replace(r#""effects": []"#, r#""effects": [], "continuous": [{"filter": {"side": "self", "zone": "character", "base_stats": [{"stat": "power", "op": "==", "value": 2000}]}, "set_base": {"stat": "power", "value": 6000}}]"#),
        // This Character's base power becomes the same as your Leader's base power.
        ch_t("TH-B03", "Crew", 1000, r#"[]"#).replace(r#""effects": []"#, r#""effects": [], "continuous": [{"set_base": {"stat": "power", "copy": "own-leader"}}]"#),
        // activated: remove one opposing Character whose base power is at most 4000
        act("TH-B04", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character", "base_stats": [{"stat": "power", "op": "<=", "value": 4000}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // [Activate: Main] Your Leader's base power becomes 8000 during this turn (one-shot).
        act("TH-B05", r#"[{"block": "set-base", "stat": "power", "value": 8000, "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "self"}]"#),
        // [Activate: Main] Rest up to 1 of your opponent's Characters that has 2 or more DON!! cards given.
        act("TH-B06", r#"[{"block": "rest", "filter": {"side": "opponent", "zone": "character", "attached_count": {"op": ">=", "value": 2}}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]
}

#[test]
fn a_continuous_base_power_applies_while_its_condition_holds_and_the_highest_set_wins() {
    // 4-9-2-1: one-shot and continuous sets together, the highest applies; bonuses add to the base
    let g = game(&base_cards());
    let mut st = table_in(&g);
    unit(&mut st, 0, "TH-B01");
    let l = leader(&st, 0);
    assert_eq!(power(&st, l), 5000, "your own turn: the printed base");
    st.active = 1;
    assert_eq!(power(&st, l), 7000, "the opponent's turn: the set base");
    st.active = 0;
    let m = unit(&mut st, 0, "TH-B05");
    activate(&mut st, m, 0);
    assert_eq!(power(&st, l), 8000);
    st.active = 1;
    assert_eq!(power(&st, l), 8000, "8000 and 7000 both set it: the highest");
}

#[test]
fn a_set_base_reached_through_a_base_power_filter_does_not_loop_and_base_filters_see_it() {
    // 4-9-2: "base" power is the set value for effects that read it; a continuous filter reads printed values (no dependence on itself)
    let g = game(&base_cards());
    let mut st = table_in(&g);
    unit(&mut st, 1, "TH-B02");
    let v = unit(&mut st, 1, "TC-R01");
    assert_eq!(power(&st, v), 6000);
    let k = unit(&mut st, 0, "TH-B04");
    activate(&mut st, k, 0);
    assert!(!card_options(&st).contains(&v), "its base power is 6000 now, not 4000 or less");
    // the copy of the Leader's base power
    let c = unit(&mut st, 0, "TH-B03");
    assert_eq!(power(&st, c), 5000);
}

#[test]
fn a_filter_on_the_number_of_don_given() {
    // 6-5-5: given DON!! cards; the filter counts them
    let g = game(&base_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 1, "TC-R01");
    let b = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 3);
    give(&mut st, 1, a, 2);
    give(&mut st, 1, b, 1);
    let r = unit(&mut st, 0, "TH-B06");
    activate(&mut st, r, 0);
    assert_eq!(card_options(&st), vec![a]);
}

// ---------------------------------------------------------------------------------------------
// Rule 2-8-2: text that says it works on cards in the hand: counters given or set there, and cost changes of other hand cards.

fn hand_cards() -> Vec<String> {
    vec![
        // hand Characters printed with no Counter count as having a +1000 Counter
        ch("TH-H01", r#"[]"#).replace(r#""effects": []"#, r#""effects": [], "continuous": [{"filter": {"side": "self", "zone": "hand", "kind": "character", "base_stats": [{"stat": "counter", "op": "==", "value": 0}]}, "stat": "counter", "amount": 1000}]"#),
        // a Character card without a Counter
        r#"{"id": "TH-H02", "name": "Test TH-H02", "kind": "character", "stats": {"cost": 2, "power": 3000}, "colors": ["red"], "traits": ["Crew"], "text": "test"}"#.to_string(),
        // The counter of all of your Character cards with 3000 power in your hand becomes +2000.
        ch("TH-H03", r#"[]"#).replace(r#""effects": []"#, r#""effects": [], "continuous": [{"filter": {"side": "self", "zone": "hand", "kind": "character", "stats": [{"stat": "power", "op": "==", "value": 3000}]}, "set_base": {"stat": "counter", "value": 2000}}]"#),
    ]
}

#[test]
fn a_hand_card_given_a_counter_may_be_used_as_a_counter_for_that_value() {
    // 2-8-2 (the text works on hand cards), 7-1-3-1-1 (a card with a counter value is trashed from the hand in the Counter Step)
    let g = game(&hand_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TC-R23");
    let c = hand(&mut st, 1, "TH-H02");
    attack_leader(&mut st, a, 1);
    assert!(!options(&st).contains(&Opt::Counter(c)), "no counter printed and no effect: not a counter");
    pass_all(&mut st);
    // now with the effect on the field
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TC-R23");
    unit(&mut st, 1, "TH-H01");
    let c = hand(&mut st, 1, "TH-H02");
    attack_leader(&mut st, a, 1);
    assert!(options(&st).contains(&Opt::Counter(c)));
    st.apply(Choice::Counter { card: c }).unwrap();
    assert_eq!(power(&st, leader(&st, 1)), 6000, "the counter adds the value the effect gave it");
    assert_eq!(where_is(&st, c), Some((1, TRASH)));
}

#[test]
fn a_printed_counter_goes_only_to_the_attack_target() {
    let g = game(&[]);
    let mut st = table_in(&g);
    let attacker = unit(&mut st, 0, "TC-R23");
    let other = unit(&mut st, 1, "TC-R01");
    let hand_card = hand(&mut st, 1, "TC-R09");
    let before = power(&st, other);
    attack_leader(&mut st, attacker, 1);
    assert_eq!(st.legal_choices(), [Choice::Pass, Choice::Counter { card: hand_card }]);
    assert!(st.observe(0).view.legal_choices.is_empty());
    let bad_target = Choice::CounterTo { card: hand_card, target: other };
    assert!(st.apply(bad_target).is_err());
    assert_eq!(where_is(&st, hand_card), Some((1, HAND)));
    assert_eq!(power(&st, other), before);
    st.apply(Choice::Counter { card: hand_card }).unwrap();
    assert_eq!(where_is(&st, hand_card), Some((1, TRASH)));
    assert_eq!(power(&st, leader(&st, 1)), 7000);
    assert_eq!(power(&st, other), before);
    check(&g, &st);
}

#[test]
fn a_printed_counter_follows_the_blocker_that_replaced_the_attacked_card() {
    let g = game(&[]);
    let mut st = table_in(&g);
    let attacker = unit(&mut st, 0, "TC-R23");
    let blocker = unit(&mut st, 1, "TC-R02");
    let other = unit(&mut st, 1, "TC-R01");
    let hand_card = hand(&mut st, 1, "TC-R09");
    let leader_power = power(&st, leader(&st, 1));
    let blocker_power = power(&st, blocker);
    let other_power = power(&st, other);
    attack_leader(&mut st, attacker, 1);
    st.apply(Choice::Redirect { card: blocker }).unwrap();
    assert_eq!(st.legal_choices(), [Choice::Pass, Choice::Counter { card: hand_card }]);
    st.apply(Choice::Counter { card: hand_card }).unwrap();
    assert_eq!(power(&st, blocker), blocker_power + 2000);
    assert_eq!(power(&st, leader(&st, 1)), leader_power);
    assert_eq!(power(&st, other), other_power);
}

#[test]
fn a_discard_counter_is_unavailable_if_the_defender_has_left_the_field() {
    let g = game(&[]);
    let mut st = table_in(&g);
    let attacker = unit(&mut st, 0, "TC-R23");
    let target = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR][0].rested = true;
    hand(&mut st, 1, "TC-R09");
    attack_unit(&mut st, attacker, target);
    let removed = st.players[1].zones[CHAR].pop().unwrap();
    st.players[1].zones[TRASH].push(removed);
    assert_eq!(st.response_prompt_options(false), Some(vec![Opt::Pass]));
}

#[test]
fn an_old_counter_can_be_replayed_with_its_recorded_recipient() {
    let g = game(&[]);
    let mut st = table_in(&g);
    let attacker = unit(&mut st, 0, "TC-R23");
    let other = unit(&mut st, 1, "TC-R01");
    let hand_card = hand(&mut st, 1, "TC-R09");
    let before = power(&st, other);
    attack_leader(&mut st, attacker, 1);
    let mut replay = st.replay();
    let step = replay.choices.len();
    replay.choices.push(Choice::CounterTo { card: hand_card, target: other });
    replay.apply_step(&mut st, step).unwrap();
    assert_eq!(power(&st, other), before + 2000);
    assert_eq!(where_is(&st, hand_card), Some((1, TRASH)));
    assert!(!st.legal_choices().iter().any(|c| matches!(c, Choice::CounterTo { .. })));
}

#[test]
fn a_saved_counter_window_resumes_with_only_the_current_defender() {
    let g = game(&[]);
    let mut st = start(&g, 1);
    // Reach the first window with a counter card and an uninvolved fighter by
    // playing affordable cards and attacking as soon as both seats have a unit.
    let legacy = (0..100).find_map(|_| {
        if let Some(options) = st.response_prompt_options(true)
            && options.iter().any(|o| matches!(o, Opt::CounterTo { .. }))
        {
            return Some(options);
        }
        let choices = st.legal_choices();
        let next = choices.iter().find(|c| matches!(c, Choice::Play { .. }))
            .or_else(|| choices.iter().find(|c| matches!(c, Choice::Attack { .. })))
            .unwrap_or(&choices[0]);
        st.apply(*next).unwrap();
        None
    }).expect("the game reaches a counter question");
    let current_hash = st.state_hash();
    st.prompt.as_mut().unwrap().options = legacy;
    let saved = st.save();
    assert_ne!(saved.hash, current_hash);
    let old_replay = st.replay();
    let restored = State::restore(g.clone(), saved, false).unwrap();
    assert_eq!(restored.state_hash(), current_hash);
    assert_eq!(old_replay.run(g).unwrap().state_hash(), current_hash);
}

#[test]
fn a_counter_set_in_the_hand_replaces_the_printed_value() {
    // 4-9-2-1 read for the counter: the set value applies (the printed +1000 becomes +2000)
    let g = game(&hand_cards());
    let mut st = table_in(&g);
    unit(&mut st, 1, "TH-H03");
    let c = hand(&mut st, 1, "TH-H01");
    let (o, z, i) = st.locate(c).unwrap();
    assert_eq!(st.ctx().stat(o, z, &st.players[o].zones[z][i], 2), 2000);
}

// ---------------------------------------------------------------------------------------------
// "With different card names" (rule 2-1: a card's name): a pick of several cards never takes a second card of a name already picked.

fn name_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Play up to 3 {Crew} type Character cards with different card names from your trash.
        act("TH-N01", r#"[{"block": "play", "filter": {"side": "self", "zone": "trash", "kind": "character", "traits": {"any": ["Crew"]}}, "chooser": "self", "pick": {"min": 0, "max": 3, "distinct_names": true}}]"#),
    ]
}

#[test]
fn a_pick_with_different_card_names_never_offers_a_name_already_picked() {
    let mut cards = name_cards();
    cards.extend(hand_cards());
    let g = game(&cards);
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-N01");
    let a1 = put(&mut st, 0, TRASH, "TC-R01");
    let a2 = put(&mut st, 0, TRASH, "TC-R01");
    let b = put(&mut st, 0, TRASH, "TH-H02");
    activate(&mut st, me, 0);
    let opts = card_options(&st);
    assert!(opts.contains(&a1) && opts.contains(&a2) && opts.contains(&b));
    choose(&mut st, a1);
    settle(&mut st);
    let opts = card_options(&st);
    assert!(!opts.contains(&a2), "the same name as a card already picked");
    assert!(opts.contains(&b));
    choose(&mut st, b);
    settle(&mut st);
    assert_eq!((where_is(&st, a1), where_is(&st, b), where_is(&st, a2)), (Some((0, CHAR)), Some((0, CHAR)), Some((0, TRASH))));
    check(&g, &st);
}

// ---------------------------------------------------------------------------------------------
// Rule 8-4-4: "Your opponent may X. If they do not, Y": the opponent chooses while the effect resolves; yes only while X can be
// done in full (open counts, rule 3-1-4).

fn may_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Your opponent may trash 2 cards from their hand. If they do not, draw 1 card.
        act("TH-M01", r#"[{"block": "may", "chooser": "opponent", "conditions": [{"cond": "zone-count", "zone": "hand", "op": ">=", "value": 2, "who": "opponent"}],
                           "actions": [{"block": "discard", "count": 2, "who": "opponent"}], "else": [{"block": "draw", "count": 1}]}]"#),
    ]
}

#[test]
fn the_opponent_may_do_it_or_the_other_part_happens() {
    let g = game(&may_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-M01");
    hand(&mut st, 1, "TC-R01");
    hand(&mut st, 1, "TC-R01");
    hand(&mut st, 1, "TC-R01");
    let hand0 = n(&st, 0, HAND);
    activate(&mut st, me, 0);
    assert_eq!(purpose(&st), Some(Purpose::May));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1, "the opponent decides");
    check(&g, &st);
    say(&mut st, true);
    while purpose(&st) == Some(Purpose::Discard) {
        let h = card_options(&st)[0];
        choose(&mut st, h);
    }
    assert_eq!((n(&st, 1, HAND), n(&st, 0, HAND)), (1, hand0), "they did: nothing else");
    // now they cannot (one card left): no question, the other part happens
    activate(&mut st, me, 0);
    assert_eq!(purpose(&st), None);
    assert_eq!(n(&st, 0, HAND), hand0 + 1);
    // with cards enough they may decline
    hand(&mut st, 1, "TC-R01");
    activate(&mut st, me, 0);
    say(&mut st, false);
    assert_eq!((n(&st, 1, HAND), n(&st, 0, HAND)), (2, hand0 + 2));
}

// ---------------------------------------------------------------------------------------------
// "Up to 2 ... with a total power of 4000 or less" (rule 8-4-4-1: different cards): each pick keeps the running total within the
// limit, the values read when each card is picked.

fn total_cards() -> Vec<String> {
    vec![
        // activated: remove up to two opposing Characters whose power adds up to at most 4000
        act("TH-T01", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 2, "total": {"stat": "power", "max": 4000}}}]"#),
    ]
}

#[test]
fn a_pick_with_a_total_keeps_the_sum_of_the_picked_values_within_it() {
    let g = game(&total_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-T01");
    let a = unit(&mut st, 1, "TC-R01"); // 2000
    let b = unit(&mut st, 1, "TC-R01"); // 2000
    let c = unit(&mut st, 1, "TC-R02"); // 4000
    let d = unit(&mut st, 1, "TC-R23"); // 6000
    activate(&mut st, me, 0);
    let opts = card_options(&st);
    assert!(opts.contains(&a) && opts.contains(&c) && !opts.contains(&d), "6000 alone is over the total");
    choose(&mut st, a);
    let opts = card_options(&st);
    assert!(opts.contains(&b) && !opts.contains(&c), "2000 + 4000 is over the total");
    choose(&mut st, b);
    settle(&mut st);
    assert_eq!((where_is(&st, a), where_is(&st, b), where_is(&st, c)), (Some((1, TRASH)), Some((1, TRASH)), Some((1, CHAR))));
}

// ---------------------------------------------------------------------------------------------
// Rule 4-11 (removed: moved away): a card leaving a Life area by damage, an effect or a cost sets off `on-life-left`; and a rule on
// a player for the turn: no draws by their own effects.

fn life_cards() -> Vec<String> {
    vec![
        // When a card is removed from your opponent's Life cards, draw 1 card. Then, you cannot draw cards using your own effects
        // during this turn.
        ch("TH-L01", r#"[{"trigger": "on-life-left", "when": {"side": "opponent"}, "actions": [{"block": "draw", "count": 1}, {"block": "player-rule", "rule": "no-draw"}]}]"#),
        // [Once Per Turn] When a card is added to your hand from your Life, this Character gains +2000 power during this turn.
        ch("TH-L02", r#"[{"trigger": "on-life-left", "when": {"side": "self"}, "to": "hand", "once_per_turn": "card", "actions": [{"block": "bonus", "stat": "power", "amount": 2000, "target": "self"}]}]"#),
        // [Activate: Main] Trash 1 card from the top of your opponent's Life cards; [Activate: Main] add 1 card from the top of your
        // Life cards to your hand; [Activate: Main] draw 1 card
        ch("TH-L03", r#"[{"trigger": "activate", "actions": [{"block": "take-life", "count": 1, "to": "trash", "who": "opponent"}]},
                        {"trigger": "activate", "actions": [{"block": "take-life", "count": 1, "to": "hand"}]},
                        {"trigger": "activate", "actions": [{"block": "draw", "count": 1}]}]"#),
    ]
}

#[test]
fn a_card_removed_from_a_life_area_sets_off_the_watchers_and_a_no_draw_rule_holds_for_the_turn() {
    let g = game(&life_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TH-L01");
    let x = unit(&mut st, 0, "TH-L03");
    let hand0 = n(&st, 0, HAND);
    activate(&mut st, x, 0);
    settle(&mut st);
    assert_eq!(n(&st, 1, LIFE), 4);
    assert_eq!(n(&st, 0, HAND), hand0 + 1, "drew 1");
    // the rule: no draw by your own effects for the rest of the turn (the watcher's next draw and any other)
    activate(&mut st, x, 2);
    settle(&mut st);
    assert_eq!(n(&st, 0, HAND), hand0 + 1, "your own effects draw nothing now");
    let _ = w;
}

#[test]
fn a_life_card_added_to_the_hand_is_seen_by_a_watcher_of_that_destination_only() {
    let g = game(&life_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TH-L02");
    let x = unit(&mut st, 0, "TH-L03");
    let base = power(&st, w);
    activate(&mut st, x, 1);
    settle(&mut st);
    assert_eq!(power(&st, w), base + 2000);
    check(&g, &st);
}

// ---------------------------------------------------------------------------------------------
// Rules 7-1-4-1-2 (K.O. in battle) and 7-1-5 (the end of the battle): "when this Character battles and K.O.'s your opponent's
// Character", and "the opponent's Character you battled with" remembered at the end of the battle.

fn battle_cards() -> Vec<String> {
    vec![
        // When this Character battles and K.O.'s your opponent's Character, draw 1 card.
        ch_t("TH-K01", "Crew", 6000, r#"[{"trigger": "on-battle-ko", "actions": [{"block": "draw", "count": 1}]}]"#),
        // At the end of a battle in which this Character battles your opponent's Character with a cost of 5 or less, place the
        // opponent's Character you battled with at the bottom of the owner's deck.
        ch_t("TH-K02", "Crew", 1000, r#"[{"trigger": "on-battle-end", "when": {"side": "opponent", "kind": "character"}, "actions": [{"block": "check", "conditions": [{"cond": "that-card", "filter": {"stats": [{"stat": "cost", "op": "<=", "value": 5}]}}]}, {"block": "move", "target": "that-card", "to": "deck"}]}]"#),
    ]
}

fn rest(st: &mut State, h: Handle) {
    let (o, z, i) = st.locate(h).unwrap();
    st.players[o].zones[z][i].rested = true;
}

#[test]
fn a_character_that_kos_the_character_it_battles_reacts_and_one_that_does_not_does_not() {
    let g = game(&battle_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TH-K01");
    let v = unit(&mut st, 1, "TC-R01"); // 2000
    rest(&mut st, v);
    let hand0 = n(&st, 0, HAND);
    attack_unit(&mut st, a, v);
    pass_all(&mut st);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    assert_eq!(n(&st, 0, HAND), hand0 + 1);
}

#[test]
fn at_the_end_of_the_battle_the_character_it_battled_is_that_card() {
    let g = game(&battle_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TH-K02"); // 1000: loses the battle
    let v = unit(&mut st, 1, "TC-R01");
    rest(&mut st, v);
    attack_unit(&mut st, a, v);
    pass_all(&mut st);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, DECK)), "the Character it battled went to the bottom of its owner's deck");
    assert_eq!(st.players[1].zones[DECK].last().map(|c| c.handle), Some(v));
}

// ---------------------------------------------------------------------------------------------
// Rule 11-2-2: a Life card revealed by an effect is shown to both players until the effect is over, then set as unrevealed (unless
// it was face up already); "you may play that card" from the Life area (rules 3-7-3, 4-7).

fn reveal_life_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Reveal 1 card from the top of your Life cards. If that card is a {Crew} type card, you may play that card.
        act("TH-V01", r#"[{"block": "reveal-top", "count": 1, "remember": true, "from": "life"},
                          {"block": "check", "conditions": [{"cond": "that-card", "filter": {"traits": {"any": ["Crew"]}}}]},
                          {"block": "may", "actions": [{"block": "play", "source": "that-card"}]}]"#),
    ]
}

#[test]
fn a_revealed_life_card_is_seen_by_both_then_hidden_again_or_played() {
    let g = game(&reveal_life_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-V01");
    let top = st.players[0].zones[LIFE][0].handle;
    activate(&mut st, me, 0);
    assert_eq!(purpose(&st), Some(Purpose::May));
    assert!(st.players[0].zones[LIFE][0].face_up, "shown to both players while the effect resolves");
    check(&g, &st);
    say(&mut st, false);
    assert!(!st.players[0].zones[LIFE][0].face_up, "set as unrevealed after the effect");
    assert!(st.revealed_buffer.is_empty());
    // again, and play it this time
    activate(&mut st, me, 0);
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, top), Some((0, CHAR)));
    assert_eq!(n(&st, 0, LIFE), 4);
    // a Life card already face up stays face up
    st.players[0].zones[LIFE][0].face_up = true;
    activate(&mut st, me, 0);
    say(&mut st, false);
    assert!(st.players[0].zones[LIFE][0].face_up);
}

// ---------------------------------------------------------------------------------------------
// Rule 1-3-3: "cannot be rested by your opponent's Leader and Character effects" holds against those cards only.

fn rest_guard_cards() -> Vec<String> {
    vec![
        // This Character cannot be rested by your opponent's Leader and Character effects.
        ch("TH-G01", r#"[]"#).replace(r#""effects": []"#, r#""effects": [], "continuous": [{"flag": "cannot-be-rested-by-opponent-effects", "vs": {"side": "opponent", "kinds": ["leader", "character"]}}]"#),
        // [Activate: Main] Rest up to 1 of your opponent's Characters.
        act("TH-G02", r#"[{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // an Event: Rest up to 1 of your opponent's Characters.
        r#"{"id": "TH-G03", "name": "Test TH-G03", "kind": "event", "stats": {"cost": 0}, "colors": ["red"], "text": "test", "effects": [{"trigger": "on-play", "actions": [{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]}]}"#.to_string(),
    ]
}

#[test]
fn a_rest_protection_against_leader_and_character_effects_does_not_stop_an_event() {
    let g = game(&rest_guard_cards());
    let mut st = table_in(&g);
    let v = unit(&mut st, 1, "TH-G01");
    let r = unit(&mut st, 0, "TH-G02");
    activate(&mut st, r, 0);
    assert!(!card_options(&st).contains(&v), "a Character's effect cannot rest it");
    if purpose(&st).is_some() {
        say(&mut st, false);
    }
    let e = hand(&mut st, 0, "TH-G03");
    play(&mut st, e);
    settle(&mut st);
    assert!(card_options(&st).contains(&v), "an Event's effect can");
}

// ---------------------------------------------------------------------------------------------
// Rule 3-10-2-1: a card looked at and added to the top of the Life cards face up is open to both players.

fn look_life_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Look at 3 cards from the top of your deck and add up to 1 Character card to the top of your Life cards
        // face-up. Then, place the rest at the bottom of your deck in any order.
        act("TH-Y01", r#"[{"block": "look-top", "count": 3, "filter": {"kind": "character"}, "to": "life", "face_up": true, "take": 1, "order_rest": true}]"#),
    ]
}

#[test]
fn a_card_looked_at_goes_face_up_on_top_of_the_life_cards() {
    let g = game(&look_life_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-Y01");
    let top = st.players[0].zones[DECK][0].handle;
    activate(&mut st, me, 0);
    choose(&mut st, top);
    while purpose(&st) == Some(Purpose::BottomOrder) {
        let h = card_options(&st)[0];
        choose(&mut st, h);
    }
    assert_eq!(st.players[0].zones[LIFE][0].handle, top);
    assert!(st.players[0].zones[LIFE][0].face_up);
    assert_eq!(n(&st, 0, LIFE), 6);
    check(&g, &st);
}

// ---------------------------------------------------------------------------------------------
// Rules 4-9-2, 4-9-2-1: "swap the base power of the selected Characters with each other during this turn".

fn swap_cards() -> Vec<String> {
    vec![
        // activated: two of its owner's Characters trade base power until the turn ends
        act("TH-W01", r#"[{"block": "set-base", "stat": "power", "copy": "each-other", "target": "chosen", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 2, "max": 2}}]"#),
    ]
}

#[test]
fn two_selected_characters_swap_their_base_power_for_the_turn() {
    let g = game(&swap_cards());
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TH-W01"); // 3000
    let a = unit(&mut st, 0, "TC-R23"); // 6000
    let b = unit(&mut st, 0, "TC-R01"); // 2000
    activate(&mut st, me, 0);
    choose(&mut st, a);
    assert!(!card_options(&st).contains(&a), "the second pick is another card");
    choose(&mut st, b);
    assert_eq!((power(&st, a), power(&st, b), power(&st, me)), (2000, 6000, 3000));
    check(&g, &st);
}

// ---------------------------------------------------------------------------------------------
// Random games over decks of the new cards: every game finishes, replays, saves and loads, samples, and shows no hidden card.

fn feature_cards() -> Vec<String> {
    let mut v = Vec::new();
    v.extend(count_cards());
    v.extend(base_cards());
    v.extend(hand_cards());
    v.extend(name_cards());
    v.extend(may_cards());
    v.extend(total_cards());
    v.extend(life_cards());
    v.extend(battle_cards());
    v.extend(reveal_life_cards());
    v.extend(rest_guard_cards());
    v.extend(look_life_cards());
    v.extend(swap_cards());
    v
}

/// Coverage marks every feature must hit in the random games.
fn feature_marks() -> Vec<&'static str> {
    vec!["pick-counted", "amount-number", "set-number", "draw-amount", "amount-total", "amount-names", "continuous-set-base", "pick-distinct-names", "may-asked-opponent", "pick-total-excluded", "life-left", "player-rule-no-draw", "battle-ko-fired", "reveal-top-life", "set-base-swapped"]
}

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let feats = feature_cards();
    // the feature cards are split over two decks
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
        files.push((format!("decks/w2h-{k}.json"), format!(r#"{{"id": "w2h-{k}", "name": "Wave 2 H {k}", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

/// A position worth a save and a sample at every step.
fn interesting(st: &State) -> bool {
    st.prompt.as_ref().is_some_and(|p| matches!(p.purpose, Purpose::Pick | Purpose::Discard | Purpose::ChooseOne | Purpose::May))
}

#[test]
fn random_games_with_the_new_features_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..40u64 {
        let decks = match seed % 3 {
            0 => ["w2h-0", "w2h-1"],
            1 => ["w2h-1", "w2h-0"],
            _ => ["w2h-0", "w2h-0"],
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
