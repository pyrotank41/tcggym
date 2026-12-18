//! the engine pieces the sentences the grammar did not recognise needed, proven on **original** test
//! cards (inline JSON, shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules
//! text is copied.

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

/// Check that no viewer is shown a hidden card (saves and samples are checked in the random games at the end, since the hand-built
/// tables here do not hold the cards of a deck list).
fn round_trip(_g: &Arc<Game>, st: &State) {
    for viewer in 0..2 {
        assert_no_hidden_card_stated(st, viewer);
    }
}

// ---------------------------------------------------------------------------------------------
// Rule 8-1-3-4: replacement effects of other cards, by whose effect, and any replacing action that can be carried out.

fn replacement_cards() -> Vec<String> {
    vec![
        // If your {Crew} type Character would be removed from the field by your opponent's effect, you may trash this Character
        // instead.
        ch_t("TX-F01", "Guard", 1000, r#"[{"trigger": "instead-of-leave", "when": {"kind": "character", "traits": {"any": ["Crew"]}}, "by": "opponent", "cost": {"move_self": {"to": "trash"}}, "actions": []}]"#),
        // [Activate: Main] K.O. up to 1 of your opponent's Characters; [Activate: Main] K.O. up to 1 of your Characters;
        // [Activate: Main] return up to 1 of your opponent's Characters to the owner's hand
        ch("TX-F02", r#"[{"trigger": "activate", "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]},
                        {"trigger": "activate", "actions": [{"block": "remove", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]},
                        {"trigger": "activate", "actions": [{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "hand"}]}]"#),
        // If this Character would be K.O.'d, you may rest 1 of your cards instead.
        ch("TX-F03", r#"[{"trigger": "instead-of-ko", "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "self", "zones": ["leader", "character", "stage", "cost-area"]}}]}, "actions": []}]"#),
        // once per turn, discarding an Event may replace this card's K.O.
        ch("TX-F04", r#"[{"trigger": "instead-of-ko", "once_per_turn": "card", "cost": {"discard": {"count": 1, "filter": {"kind": "event"}}}, "actions": []}]"#),
        // [Once Per Turn] If your Character with 5000 power or more would be K.O.'d, you may give that Character -1000 power during
        // this turn instead of that Character being K.O.'d.
        ch_t("TX-F05", "Guard", 1000, r#"[{"trigger": "instead-of-ko", "once_per_turn": "card", "when": {"kind": "character", "stats": [{"stat": "power", "op": ">=", "value": 5000}]}, "actions": [{"block": "bonus", "stat": "power", "amount": -1000, "target": "that-card"}]}]"#),
        // If your {Crew} type Character other than this Character would be K.O.'d, you may rest this Character instead.
        ch("TX-F06", r#"[{"trigger": "instead-of-ko", "when": {"kind": "character", "traits": {"any": ["Crew"]}, "other_than_source": true}, "cost": {"tire_self": true}, "actions": []}]"#),
        // If this Character would be removed from the field by your opponent's effect, you may return 1 DON!! card from your field to
        // your DON!! deck instead.
        ch("TX-F07", r#"[{"trigger": "instead-of-leave", "by": "opponent", "cost": {"return_chosen": {"count": 1}}, "actions": []}]"#),
        // a 6000-power Character of another type
        ch_t("TX-F08", "Other", 6000, "[]"),
        // an Event
        r#"{"id": "TX-F09", "name": "Test TX-F09", "kind": "event", "stats": {"cost": 1}, "colors": ["red"], "text": "test", "effects": [{"trigger": "activate", "actions": [{"block": "draw", "count": 1}]}]}"#.to_string(),
        // If this Character would be removed from the field by your opponent's effect or K.O.'d, trash this Character and draw 1
        // card instead: written as two effects with no limit, so the same event is offered once per effect that applies.
        ch("TX-F10", r#"[{"trigger": "instead-of-ko", "cost": {"move_self": {"to": "trash"}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        act("TX-F11", r#"[{"block": "draw", "count": 1}]"#),
        // [Once Per Turn] If your {Crew} type Character other than [Test TX-F12] would be removed from the field by your opponent's
        // effect, you may add it to the top of your Life cards face-down instead.
        ch_t("TX-F12", "Guard", 1000, r#"[{"trigger": "instead-of-leave", "once_per_turn": "card", "by": "opponent", "when": {"kind": "character", "traits": {"any": ["Crew"]}, "names": {"not": ["Test TX-F12"]}}, "actions": [{"block": "move", "target": "that-card", "to": "life", "top": true}]}]"#),
    ]
}

fn ko_with(st: &mut State, user: Handle, effect: usize, victim: Handle) {
    st.apply(Choice::Activate { card: user, effect }).unwrap_or_else(|e| panic!("{e}"));
    choose(st, victim);
}

#[test]
fn another_card_may_replace_the_removal_of_your_character_by_an_opponents_effect() {
    // 8-1-3-4 (another card's replacement), 8-1-3-4-7 (the replacing action is the owner's effect), 10-2-1-3 (trashing is not a K.O.)
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F02");
    let w = unit(&mut st, 1, "TX-F01");
    let v = unit(&mut st, 1, "TX-F11");
    ko_with(&mut st, k, 0, v);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1, "the owner of the replacement effect decides");
    round_trip(&g, &st);
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, CHAR)), "replaced: it stays");
    assert_eq!(where_is(&st, w), Some((1, TRASH)), "the replacing card was trashed instead");
    assert_eq!(purpose(&st), None);
    // a return to the hand is a removal from the field too; no replacing card is left now
    let v2 = unit(&mut st, 1, "TX-F11");
    st.apply(Choice::Activate { card: k, effect: 2 }).unwrap();
    choose(&mut st, v2);
    assert_eq!(where_is(&st, v2), Some((1, HAND)));
}

#[test]
fn a_replacement_limited_to_the_opponents_effects_does_not_see_battles_or_its_owners_effects() {
    // 8-1-3-4, 10-2-1-3: a K.O. in battle is not by an effect; a K.O. by the owner's own effect is not by the opponent's effect
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    unit(&mut st, 1, "TX-F01");
    let v = unit(&mut st, 1, "TX-F11");
    st.active = 1;
    let k = unit(&mut st, 1, "TX-F02");
    ko_with(&mut st, k, 1, v);
    assert_eq!(purpose(&st), None, "the owner's own effect: no question");
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    st.active = 0;
    let v = unit(&mut st, 1, "TX-F11");
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    let a = unit(&mut st, 0, "TX-F08");
    attack_unit(&mut st, a, v);
    pass_all(&mut st);
    assert_ne!(purpose(&st), Some(Purpose::ReplaceMay), "a battle K.O.: no question");
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
}

#[test]
fn a_replacing_cost_is_paid_with_its_questions_and_must_be_possible() {
    // 8-1-3-4-5: a replacement that cannot be carried out cannot be applied; 8-1-3-4-1: declining lets the card leave
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F02");
    let v = unit(&mut st, 1, "TX-F03");
    // the only card of seat 1 that could be rested is its Leader
    let l = leader(&st, 1);
    ko_with(&mut st, k, 0, v);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    assert_eq!(purpose(&st), Some(Purpose::CostPick), "which card to rest");
    round_trip(&g, &st);
    let opts = card_options(&st);
    assert!(opts.contains(&l) && opts.contains(&v), "any of your cards, the card that would leave included: {opts:?}");
    choose(&mut st, l);
    settle(&mut st);
    assert!(inst(&st, l).rested);
    assert_eq!(where_is(&st, v), Some((1, CHAR)));
    // everything is rested now: the replacement cannot be carried out, so nothing is asked
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    ko_with(&mut st, k, 0, v);
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    // no DON!! on the field: "return 1 DON!! card" cannot be carried out
    let v = unit(&mut st, 1, "TX-F07");
    ko_with(&mut st, k, 0, v);
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    // with one, it can
    dons(&mut st, 1, 1);
    let v = unit(&mut st, 1, "TX-F07");
    ko_with(&mut st, k, 0, v);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, CHAR)));
    assert_eq!(ready_dons(&st, 1) + rested_dons(&st, 1), 0);
}

#[test]
fn a_replacement_paid_with_a_hand_card_of_some_kind_is_asked_whatever_the_hand_holds() {
    // 3-4-3 (the hand is secret), 8-1-3-4-5: saying yes without such a card applies nothing, and the card leaves
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F02");
    let v = unit(&mut st, 1, "TX-F04");
    hand(&mut st, 1, "TC-R01");
    ko_with(&mut st, k, 0, v);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay), "asked although the hand holds no Event");
    round_trip(&g, &st);
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    // with an Event in the hand: trashed instead, once per turn
    let v = unit(&mut st, 1, "TX-F04");
    let e = hand(&mut st, 1, "TX-F09");
    ko_with(&mut st, k, 0, v);
    say(&mut st, true);
    assert_eq!(purpose(&st), Some(Purpose::CostDiscard));
    round_trip(&g, &st);
    choose(&mut st, e);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, CHAR)));
    assert_eq!(where_is(&st, e), Some((1, TRASH)));
    hand(&mut st, 1, "TX-F09");
    let k2 = unit(&mut st, 0, "TX-F02");
    ko_with(&mut st, k2, 0, v);
    assert_eq!(purpose(&st), None, "once per turn");
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
}

#[test]
fn a_replacement_may_act_on_the_card_that_stays_and_reads_its_power_now() {
    // 8-1-3-4: "give that Character -1000 power instead of that Character being K.O.'d"; the watched card is read as it is now
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F02");
    unit(&mut st, 1, "TX-F05");
    let small = unit(&mut st, 1, "TX-F11");
    let big = unit(&mut st, 1, "TX-F08");
    ko_with(&mut st, k, 0, small);
    assert_eq!(purpose(&st), None, "3000 power: not watched");
    ko_with(&mut st, k, 0, big);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, big), Some((1, CHAR)));
    assert_eq!(power(&st, big), 5000);
}

#[test]
fn a_card_that_watches_others_does_not_replace_its_own_leaving_when_it_says_other_than_this_card() {
    // 8-1-3-4: "other than this Character"; the card's own replacement is offered first, then the others' (8-1-3-4-2)
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F02");
    let w = unit(&mut st, 1, "TX-F06");
    ko_with(&mut st, k, 0, w);
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, w), Some((1, TRASH)));
    // two watchers and the card's own replacement: its own first, then the chosen watcher
    let w1 = unit(&mut st, 1, "TX-F06");
    let w2 = unit(&mut st, 1, "TX-F06");
    let v = unit(&mut st, 1, "TX-F10");
    ko_with(&mut st, k, 0, v);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, false);
    assert_eq!(purpose(&st), Some(Purpose::ReplacementOrder));
    st.apply(Choice::Mode { index: 0 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, false);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    round_trip(&g, &st);
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, CHAR)));
    assert!(!inst(&st, w1).rested && inst(&st, w2).rested, "the last one offered was the second watcher");
}

#[test]
fn trash_this_character_and_draw_instead() {
    // 8-1-3-4-4-1: the replacing action (trash it, then draw) is carried out, then the rest of the effect that was resolving
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F02");
    let v = unit(&mut st, 1, "TX-F10");
    ko_with(&mut st, k, 0, v);
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), 1, "drew 1 card");
}

// ---------------------------------------------------------------------------------------------
// "Add this card to your hand" out of the trash (a [Trigger] card while its effect resolves, a K.O.'d card); "It gains ...".

fn self_cards() -> Vec<String> {
    vec![
        // [Trigger] Draw 1 card and add this card to your hand.
        ch("TX-F20", r#"[{"trigger": "on-taken", "actions": [{"block": "draw", "count": 1}, {"block": "move", "chooser": "all", "filter": {"side": "self", "zones": ["resolving", "life"], "only_source": true}, "to": "hand"}]}]"#),
        // when K.O.'d, it may go from the trash back to the hand
        ch("TX-F21", r#"[{"trigger": "on-destroyed", "optional": true, "actions": [{"block": "move", "target": "self", "from": "trash", "to": "hand"}]}]"#),
        // [Activate: Main] Set up to 1 of your Characters as active. It gains +1000 power during this turn.
        act("TX-F22", r#"[{"block": "ready", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "bonus", "stat": "power", "amount": 1000, "target": "that-card"}]"#),
        // 6000 power, to attack with
        ch_t("TX-F23", "Other", 6000, "[]"),
    ]
}

#[test]
fn a_trigger_card_adds_itself_to_the_hand_after_its_effect_instead_of_staying_in_the_trash() {
    // 10-1-5-3: the [Trigger] card goes to the trash unless its effect says otherwise; 3-10-2 (the top Life card is taken)
    let g = game(&self_cards());
    let mut st = table_in(&g);
    let c = put(&mut st, 1, LIFE, "TX-F20");
    let last = st.players[1].zones[LIFE].pop().unwrap();
    st.players[1].zones[LIFE].insert(0, last);
    let a = unit(&mut st, 0, "TX-F23");
    let l = leader(&st, 1);
    attack_unit(&mut st, a, l);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, c), Some((1, HAND)));
    assert_eq!(n(&st, 1, HAND), 2, "the drawn card and the trigger card");
    round_trip(&g, &st);
}

#[test]
fn a_kod_card_may_add_itself_to_the_hand_and_only_from_the_trash() {
    // 3-1-6: the text names the card where its own effect expects it (the trash after a K.O.)
    let mut cards = self_cards();
    cards.extend(replacement_cards());
    let g = game(&cards);
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F02");
    let v = unit(&mut st, 1, "TX-F21");
    ko_with(&mut st, k, 0, v);
    assert_eq!(purpose(&st), Some(Purpose::PayCost));
    say(&mut st, true);
    assert_eq!(where_is(&st, v), Some((1, HAND)));
    // a card that left the trash before its effect resolves stays where it went
    let v = unit(&mut st, 1, "TX-F21");
    ko_with(&mut st, k, 0, v);
    let i = st.players[1].zones[TRASH].iter().position(|c| c.handle == v).unwrap();
    let card = st.players[1].zones[TRASH].remove(i);
    st.players[1].zones[DECK].push(card);
    say(&mut st, true);
    assert_eq!(where_is(&st, v), Some((1, DECK)));
}

#[test]
fn it_gains_power_names_the_card_the_step_before_set_active() {
    // 8-4-4: "It" is the card the earlier step chose
    let g = game(&self_cards());
    let mut st = table_in(&g);
    let r = unit(&mut st, 0, "TX-F22");
    let x = unit(&mut st, 0, "TX-F23");
    st.players[0].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    st.apply(Choice::Activate { card: r, effect: 0 }).unwrap();
    choose(&mut st, x);
    assert!(!inst(&st, x).rested);
    assert_eq!(power(&st, x), 7000);
    assert_eq!(power(&st, r), 3000);
}

// ---------------------------------------------------------------------------------------------
// An `if` with an `else`: one part or the other, and the effect goes on after either.

fn if_cards() -> Vec<String> {
    vec![
        // [Activate: Main] If you have 3 or more cards in your trash, K.O. up to 1 of your opponent's Characters with a cost of 6 or
        // less; otherwise up to 1 with a cost of 4 or less. Then, draw 1 card.
        act("TX-F30", r#"[{"block": "if", "conditions": [{"cond": "zone-count", "zone": "trash", "op": ">=", "value": 3}],
                          "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 6}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}],
                          "else": [{"block": "remove", "filter": {"side": "opponent", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 4}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}]},
                         {"block": "draw", "count": 1}]"#),
        format!(r#"{{"id": "TX-F31", "name": "Test TX-F31", "kind": "character", "stats": {{"cost": 5, "power": 6000, "counter": 1000}}, "colors": ["red"], "traits": ["Other"], "text": "test"}}"#),
    ]
}

#[test]
fn an_if_with_an_else_runs_one_part_and_the_effect_goes_on() {
    // 4-10-1: the part under "if" runs only when the condition holds; the other wording applies otherwise
    let g = game(&if_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F30");
    let big = unit(&mut st, 1, "TX-F31");
    let hand0 = n(&st, 0, HAND);
    st.apply(Choice::Activate { card: k, effect: 0 }).unwrap();
    // fewer than 3 cards in the trash: only cost 4 or less, so the cost-5 Character is not offered
    assert!(!card_options(&st).contains(&big));
    assert_eq!(n(&st, 0, HAND), hand0 + 1, "nothing to pick: the effect went on to the draw");
    for _ in 0..3 {
        put(&mut st, 0, TRASH, "TC-R01");
    }
    let k2 = unit(&mut st, 0, "TX-F30");
    st.apply(Choice::Activate { card: k2, effect: 0 }).unwrap();
    choose(&mut st, big);
    settle(&mut st);
    assert_eq!(where_is(&st, big), Some((1, TRASH)));
    assert_eq!(n(&st, 0, HAND), hand0 + 2);
}

// ---------------------------------------------------------------------------------------------
// "When this Character is rested by your opponent's effect" (`on-rested` with `by`).

fn rested_cards() -> Vec<String> {
    vec![
        // an optional draw when the opponent's effect rests this card
        ch("TX-F40", r#"[{"trigger": "on-rested", "by": "opponent", "optional": true, "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] Rest up to 1 of your opponent's Characters.
        act("TX-F41", r#"[{"block": "rest", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // [Once Per Turn] If a Character is rested by your effect, draw 1 card.
        ch("TX-F42", r#"[{"trigger": "on-rested", "when": {"side": "any", "kind": "character"}, "by": "self", "once_per_turn": "card", "actions": [{"block": "draw", "count": 1}]}]"#),
    ]
}

#[test]
fn any_character_rested_by_your_effect_sets_off_the_watcher_once_per_turn() {
    // 8-1-3-1 (an event on another card), 10-2-13 (once per turn)
    let g = game(&rested_cards());
    let mut st = table_in(&g);
    let r = unit(&mut st, 0, "TX-F41");
    unit(&mut st, 0, "TX-F42");
    let a = unit(&mut st, 1, "TX-F42");
    let b = unit(&mut st, 1, "TX-F42");
    let hand0 = n(&st, 0, HAND);
    st.apply(Choice::Activate { card: r, effect: 0 }).unwrap();
    choose(&mut st, a);
    settle(&mut st);
    assert_eq!(n(&st, 0, HAND), hand0 + 1, "the opponent's Character rested by my effect");
    assert_eq!(n(&st, 1, HAND), 0, "not the opponent's watchers: not their effect");
    let r2 = unit(&mut st, 0, "TX-F41");
    st.apply(Choice::Activate { card: r2, effect: 0 }).unwrap();
    choose(&mut st, b);
    settle(&mut st);
    assert_eq!(n(&st, 0, HAND), hand0 + 1, "once per turn");
}

#[test]
fn a_card_rested_by_the_opponents_effect_reacts_but_not_when_it_attacks() {
    // 8-1-3-1: the event is the opponent's effect resting it; declaring an attack rests it with no effect (7-1-1-1)
    let g = game(&rested_cards());
    let mut st = table_in(&g);
    let r = unit(&mut st, 0, "TX-F41");
    let v = unit(&mut st, 1, "TX-F40");
    st.apply(Choice::Activate { card: r, effect: 0 }).unwrap();
    choose(&mut st, v);
    assert_eq!(purpose(&st), Some(Purpose::PayCost), "the optional effect is offered to its owner");
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    say(&mut st, true);
    assert_eq!(n(&st, 1, HAND), 1);
    // its owner attacking with it: no reaction
    st.active = 1;
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = false);
    let target = unit(&mut st, 0, "TX-F41");
    st.players[0].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    attack_unit(&mut st, v, target);
    assert_ne!(purpose(&st), Some(Purpose::PayCost));
}

// ---------------------------------------------------------------------------------------------
// Hands kept to a number: "trash cards from your hand until you have N", "draw cards so that you have N".

fn hand_cards() -> Vec<String> {
    vec![
        // [Activate: Main] You and your opponent trash cards from your hands until you each have 2 cards in your hands.
        act("TX-F50", r#"[{"block": "discard-to", "keep": 2, "who": "each-player"}]"#),
        // [Activate: Main] Draw cards so that you have 4 cards in your hand.
        act("TX-F51", r#"[{"block": "draw-to", "keep": 4}]"#),
    ]
}

#[test]
fn each_player_trashes_down_to_the_number_choosing_each_card_and_the_opponent_sees_no_hand_card() {
    // 3-4-3 (the hand is secret: its owner chooses), turn order: the effect's controller first
    let g = game(&hand_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F50");
    let mine: Vec<Handle> = (0..3).map(|_| hand(&mut st, 0, "TC-R01")).collect();
    let theirs: Vec<Handle> = (0..4).map(|_| hand(&mut st, 1, "TC-R01")).collect();
    st.apply(Choice::Activate { card: k, effect: 0 }).unwrap();
    assert_eq!((purpose(&st), st.prompt.as_ref().unwrap().player), (Some(Purpose::Discard), 0));
    round_trip(&g, &st);
    choose(&mut st, mine[0]);
    // seat 0 is down to 2: seat 1 now, twice
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    round_trip(&g, &st);
    choose(&mut st, theirs[3]);
    choose(&mut st, theirs[1]);
    assert_eq!((n(&st, 0, HAND), n(&st, 1, HAND)), (2, 2));
    assert!(st.prompt.is_none());
    // already at or under the number: nothing is asked
    let k2 = unit(&mut st, 0, "TX-F50");
    st.apply(Choice::Activate { card: k2, effect: 0 }).unwrap();
    assert!(st.prompt.is_none());
}

#[test]
fn drawing_up_to_a_hand_size_draws_the_difference_or_nothing() {
    // 4-5: cards are drawn one at a time from the top of the deck
    let g = game(&hand_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F51");
    hand(&mut st, 0, "TC-R01");
    st.apply(Choice::Activate { card: k, effect: 0 }).unwrap();
    assert_eq!(n(&st, 0, HAND), 4);
    let k2 = unit(&mut st, 0, "TX-F51");
    for _ in 0..2 {
        hand(&mut st, 0, "TC-R01");
    }
    st.apply(Choice::Activate { card: k2, effect: 0 }).unwrap();
    assert_eq!(n(&st, 0, HAND), 6, "more than the number: no card drawn, none trashed");
}

// ---------------------------------------------------------------------------------------------
// A cost that gives an active DON!! card to a chosen unit of yours.

fn give_cost_cards() -> Vec<String> {
    vec![
        // [Activate: Main] You may give 1 active DON!! card to 1 of your {Crew} type Characters: Draw 1 card.
        ch("TX-F60", r#"[{"trigger": "activate", "cost": {"choose": [{"block": "give-resource", "count": 1, "each": 1, "active_only": true, "filter": {"side": "self", "zone": "character", "traits": {"any": ["Crew"]}}}]}, "actions": [{"block": "draw", "count": 1}]}]"#),
    ]
}

#[test]
fn a_cost_gives_an_active_don_to_the_chosen_unit_and_needs_one() {
    // 6-5-5 (a given DON!! card), 8-3-1-3 (a cost that cannot be paid in full cannot be paid at all)
    let g = game(&give_cost_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F60");
    dons(&mut st, 0, 1);
    st.players[0].zones[COST].iter_mut().for_each(|c| c.rested = true);
    assert!(!st.legal_choices().contains(&Choice::Activate { card: k, effect: 0 }), "only a rested DON!! card: cannot be paid");
    st.players[0].zones[COST].iter_mut().for_each(|c| c.rested = false);
    let hand0 = n(&st, 0, HAND);
    st.apply(Choice::Activate { card: k, effect: 0 }).unwrap();
    if purpose(&st) == Some(Purpose::CostPick) {
        choose(&mut st, k);
    }
    assert_eq!(inst(&st, k).attached.len(), 1);
    assert_eq!(n(&st, 0, COST), 0);
    assert_eq!(n(&st, 0, HAND), hand0 + 1);
}

// ---------------------------------------------------------------------------------------------
// Random games over decks of the new cards: every game finishes, replays, saves and loads, samples, and shows no hidden card.

fn feature_cards() -> Vec<String> {
    let mut v = Vec::new();
    v.extend(replacement_cards());
    v.extend(self_cards());
    v.extend(if_cards());
    v.extend(rested_cards());
    v.extend(hand_cards());
    v.extend(give_cost_cards());
    v
}

/// Coverage marks every feature must hit in the random games.
fn feature_marks() -> Vec<&'static str> {
    vec!["replacement-effect-applied", "replacement-declined", "move-self-from-zone", "discard-to-asked", "draw-to"]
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
        files.push((format!("decks/w2f-{k}.json"), format!(r#"{{"id": "w2f-{k}", "name": "Wave 2 F {k}", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

/// A position worth a save and a sample at every step.
fn interesting(st: &State) -> bool {
    st.prompt.as_ref().is_some_and(|p| matches!(p.purpose, Purpose::ReplaceMay | Purpose::CostPick | Purpose::CostDiscard)) || st.stack.iter().any(|t| matches!(t, Task::Replace { .. }))
}

#[test]
fn random_games_with_the_new_features_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..40u64 {
        let decks = match seed % 3 {
            0 => ["w2f-0", "w2f-1"],
            1 => ["w2f-1", "w2f-0"],
            _ => ["w2f-0", "w2f-0"],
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

#[test]
fn a_card_that_would_be_removed_may_go_to_the_top_of_its_life_face_down_instead() {
    // 8-1-3-4: the replacing action moves the card that stays; 3-10 (Life cards face down, hidden from the opponent once there)
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-F02");
    unit(&mut st, 1, "TX-F12");
    let v = unit(&mut st, 1, "TX-F11");
    let lives = n(&st, 1, LIFE);
    st.apply(Choice::Activate { card: k, effect: 2 }).unwrap();
    choose(&mut st, v);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(n(&st, 1, LIFE), lives + 1);
    assert!(!st.players[1].zones[LIFE][0].face_up, "face down");
    round_trip(&g, &st);
}
