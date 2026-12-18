//! conditions, filters, amounts and targets, proven on **original** test cards (inline JSON,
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
const COST: usize = 8;

/// A zero-cost event whose on-play effect has the given conditions and actions (JSON text).
fn event(id: &str, conditions: &str, actions: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "event", "stats": {{"cost": 0}}, "colors": ["red"], "traits": [],
        "effects": [{{"trigger": "on-play", "conditions": {conditions}, "actions": {actions}}}], "text": "test"}}"#)
}

fn game(cards: &[String]) -> Arc<Game> {
    let refs: Vec<&str> = cards.iter().map(|s| s.as_str()).collect();
    with_cards(&refs)
}

/// Play a card from the hand and answer nothing else.
fn cast(st: &mut State, h: Handle) {
    assert!(can_play(st, h), "the card can be played");
    play(st, h);
}

fn hand_size(st: &State, p: usize) -> usize {
    n(st, p, HAND)
}

/// The DON!! cards on a player's field (rule 3-1-2: the cost area, plus the cards given to the Leader and Characters).
const DON_ON_FIELD_SELF: &str = r#"{"sum": [{"cards": {"side": "self", "zone": "cost-area"}}, {"attached": {"side": "self", "zones": ["leader", "character"]}}]}"#;
const DON_ON_FIELD_OPP: &str = r#"{"sum": [{"cards": {"side": "opponent", "zone": "cost-area"}}, {"attached": {"side": "opponent", "zones": ["leader", "character"]}}]}"#;

// ---------------------------------------------------------------------------------------------
// cond-don-count, cond-compare-counts, cond-total-life (rules 3-1-2, 3-9, 4-4-2, 6-5-5, 8-3-3)

#[test]
fn a_compare_condition_counts_don_in_the_cost_area_and_given_to_units_on_each_side() {
    // "If the number of DON!! on your field is equal to or less than the number on your opponent's field, draw 1."
    // Rule 3-1-2: the field is the Leader, Character, Stage and cost areas, so given DON!! count too (rule 6-5-5).
    let c = event("TX-A01", &format!(r#"[{{"cond": "compare", "left": {DON_ON_FIELD_SELF}, "op": "<=", "right": {DON_ON_FIELD_OPP}}}]"#), r#"[{"block": "draw", "count": 1}]"#);
    let g = game(&[c]);
    // Seat 0: 2 DON, one of them given to its leader; seat 1: 1 DON in the cost area and 1 given to a character.
    let mut st = table_in(&g);
    dons(&mut st, 0, 2);
    let l0 = leader(&st, 0);
    give(&mut st, 0, l0, 1);
    dons(&mut st, 1, 2);
    let u1 = unit(&mut st, 1, "TC-R01");
    give(&mut st, 1, u1, 1);
    let e = hand(&mut st, 0, "TX-A01");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(hand_size(&st, 0), before, "2 <= 2: the event left the hand and drew one card");
    // Now seat 0 has one more DON than seat 1: the condition fails.
    let mut st = table_in(&g);
    dons(&mut st, 0, 3);
    dons(&mut st, 1, 2);
    let e = hand(&mut st, 0, "TX-A01");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(hand_size(&st, 0), before - 1, "3 > 2: nothing is drawn");
}

#[test]
fn at_least_n_less_than_is_a_sum_with_a_negative_value_and_active_or_rested_don_are_cost_area_states() {
    // "at least 2 less than the opponent's": mine <= theirs - 2. Rule 4-4-2: given DON are neither active nor rested, so
    // "active DON!!" counts only the cost area's untired cards.
    let less = event("TX-A02", &format!(r#"[{{"cond": "compare", "left": {DON_ON_FIELD_SELF}, "op": "<=", "right": {{"sum": [{DON_ON_FIELD_OPP}, {{"value": -2}}]}}}}]"#), r#"[{"block": "draw", "count": 1}]"#);
    let active = event("TX-A03", r#"[{"cond": "compare", "left": {"cards": {"side": "self", "zone": "cost-area", "rested": false}}, "op": ">=", "right": {"value": 2}}]"#, r#"[{"block": "draw", "count": 1}]"#);
    let g = game(&[less, active]);
    for (mine, theirs, draws) in [(1, 3, true), (2, 3, false), (0, 2, true)] {
        let mut st = table_in(&g);
        dons(&mut st, 0, mine);
        dons(&mut st, 1, theirs);
        let e = hand(&mut st, 0, "TX-A02");
        let before = hand_size(&st, 0);
        cast(&mut st, e);
        assert_eq!(hand_size(&st, 0) == before, draws, "{mine} against {theirs}");
    }
    // Two DON in the cost area, but one is given to the leader and one is rested: only one is active.
    let mut st = table_in(&g);
    dons(&mut st, 0, 3);
    let l0 = leader(&st, 0);
    give(&mut st, 0, l0, 1);
    st.players[0].zones[COST][0].rested = true;
    let e = hand(&mut st, 0, "TX-A03");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(hand_size(&st, 0), before - 1, "one active DON is not two");
}

#[test]
fn total_life_of_both_players_and_life_compared_between_players() {
    // "If you and your opponent have a total of 4 or less Life cards" and "if your Life is equal to or less than your
    // opponent's" (rules 3-10, 3-1-4: the number of cards in an area is open information).
    let total = event("TX-A04", r#"[{"cond": "compare", "left": {"sum": [{"cards": {"side": "self", "zone": "life"}}, {"cards": {"side": "opponent", "zone": "life"}}]}, "op": "<=", "right": {"value": 4}}]"#, r#"[{"block": "draw", "count": 1}]"#);
    let cmp = event("TX-A05", r#"[{"cond": "compare", "left": {"cards": {"side": "self", "zone": "life"}}, "op": "<=", "right": {"cards": {"side": "opponent", "zone": "life"}}}]"#, r#"[{"block": "draw", "count": 1}]"#);
    let g = game(&[total, cmp]);
    let run = |id: &str, mine: usize, theirs: usize| -> bool {
        let mut st = table_in(&g);
        st.players[0].zones[LIFE].truncate(mine);
        st.players[1].zones[LIFE].truncate(theirs);
        let e = hand(&mut st, 0, id);
        let before = hand_size(&st, 0);
        cast(&mut st, e);
        hand_size(&st, 0) == before
    };
    assert!(run("TX-A04", 2, 2));
    assert!(!run("TX-A04", 3, 2));
    assert!(run("TX-A05", 3, 3));
    assert!(!run("TX-A05", 4, 3));
}

// ---------------------------------------------------------------------------------------------
// cond-or (rule 8-3-2-1: several conditions must all hold; "or" makes alternatives)

#[test]
fn an_any_condition_holds_when_one_alternative_holds() {
    let c = event(
        "TX-A06",
        r#"[{"cond": "any", "of": [[{"cond": "count", "filter": {"side": "self", "zone": "leader", "traits": {"any": ["Nobody"]}}, "op": ">=", "value": 1}],
                                    [{"cond": "count", "filter": {"side": "self", "zone": "leader", "names": {"any": ["Captain Rowan"]}}, "op": ">=", "value": 1}]]}]"#,
        r#"[{"block": "draw", "count": 1}]"#,
    );
    let d = event(
        "TX-A07",
        r#"[{"cond": "any", "of": [[{"cond": "zone-count", "zone": "hand", "op": ">=", "value": 30}], [{"cond": "zone-count", "zone": "life", "op": "==", "value": 0}]]}]"#,
        r#"[{"block": "draw", "count": 1}]"#,
    );
    let g = game(&[c, d]);
    let mut st = table_in(&g);
    let e = hand(&mut st, 0, "TX-A06");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(hand_size(&st, 0), before, "the second alternative (the leader's name) holds");
    let mut st = table_in(&g);
    let e = hand(&mut st, 0, "TX-A07");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(hand_size(&st, 0), before - 1, "neither alternative holds");
}

// ---------------------------------------------------------------------------------------------
// mid-effect-condition (rules 4-10-1, 4-10-2, 8-3-3)

#[test]
fn a_check_block_stops_the_rest_of_the_effect_when_its_condition_fails() {
    // "Draw 1 card. Then, if you have 3 or less Life cards, draw 1 card. Then, trash 1 card from your hand."
    // 4-10-2: after a failed "if", the following text is not resolved either.
    let c = event(
        "TX-A08",
        "[]",
        r#"[{"block": "draw", "count": 1}, {"block": "check", "conditions": [{"cond": "zone-count", "zone": "life", "op": "<=", "value": 3}]},
            {"block": "draw", "count": 1}, {"block": "discard", "count": 1}]"#,
    );
    let g = game(&[c]);
    let mut st = table_in(&g);
    let e = hand(&mut st, 0, "TX-A08");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert!(st.prompt.is_none(), "no discard question: the effect stopped at the check");
    assert_eq!(hand_size(&st, 0), before, "the first draw happened (the event itself left the hand)");
    let mut st = table_in(&g);
    st.players[0].zones[LIFE].truncate(3);
    let e = hand(&mut st, 0, "TX-A08");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(purpose(&st), Some(Purpose::Discard), "the check passed: the second draw and the discard follow");
    let h = card_options(&st)[0];
    choose(&mut st, h);
    assert_eq!(hand_size(&st, 0), before, "drew two, played one, discarded one");
}

#[test]
fn a_check_is_read_when_it_is_reached_not_when_the_effect_starts() {
    // The first action changes what the check sees: "Draw 1 card. Then, if you have 7 or more cards in your hand, draw 1."
    let c = event("TX-A09", "[]", r#"[{"block": "draw", "count": 1}, {"block": "check", "conditions": [{"cond": "zone-count", "zone": "hand", "op": ">=", "value": 7}]}, {"block": "draw", "count": 1}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    for _ in 0..6 {
        hand(&mut st, 0, "TC-R01");
    }
    let e = hand(&mut st, 0, "TX-A09");
    cast(&mut st, e);
    // 7 cards in hand, the event leaves (6), the draw makes 7: the check holds and the second draw follows.
    assert_eq!(hand_size(&st, 0), 8);
}

// ---------------------------------------------------------------------------------------------
// filter-base-stat (rules 4-9-1, 4-9-2), filter-has-trigger (2-11-2), multicolour (2-3-4..2-3-6), several kinds (2-2)

#[test]
fn a_base_stat_filter_reads_the_printed_value_and_ignores_bonuses_and_given_don() {
    // "K.O. up to 1 of your opponent's Characters with 3000 base power or less": a Character whose printed power is 2000 and
    // that has +5000 from given DON and a bonus is still a target; a printed 4000 with -3000 is not.
    let ko = event("TX-B01", "[]", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character", "base_stats": [{"stat": "power", "op": "<=", "value": 3000}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let small = r#"{"id": "TX-B02", "name": "Small", "kind": "character", "stats": {"cost": 1, "power": 2000}, "colors": ["green"], "traits": [], "text": "test"}"#.to_string();
    let big = r#"{"id": "TX-B03", "name": "Big", "kind": "character", "stats": {"cost": 4, "power": 4000}, "colors": ["green"], "traits": [], "text": "test"}"#.to_string();
    let g = game(&[ko, small, big]);
    let mut st = table_in(&g);
    st.active = 1;
    let s = unit(&mut st, 1, "TX-B02");
    dons(&mut st, 1, 2);
    give(&mut st, 1, s, 2);
    let b = unit(&mut st, 1, "TX-B03");
    let (o, z, i) = st.locate(b).unwrap();
    st.players[o].zones[z][i].mods.push((1, -3000));
    st.active = 0;
    assert!(power(&st, b) < 2000);
    let e = hand(&mut st, 0, "TX-B01");
    cast(&mut st, e);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_eq!(card_options(&st), vec![s], "only the printed 2000 qualifies");
}

#[test]
fn has_trigger_multicolored_and_kinds_are_printed_card_tests() {
    // A discard cost of "1 Event or Stage card"; a pick of "a card with a [Trigger]"; "if your Leader is multicolored".
    let ev = r#"{"id": "TX-B04", "name": "Spark", "kind": "event", "stats": {"cost": 1}, "colors": ["red"], "traits": [],
        "effects": [{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}, {"trigger": "on-taken", "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#.to_string();
    let st_card = r#"{"id": "TX-B05", "name": "Dock", "kind": "stage", "stats": {"cost": 1}, "colors": ["red"], "traits": [], "text": "test"}"#.to_string();
    let pick = event("TX-B06", "[]", r#"[{"block": "move", "filter": {"side": "self", "zone": "trash", "has_trigger": ["on-taken"]}, "to": "hand", "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let kinds = event("TX-B07", "[]", r#"[{"block": "move", "filter": {"side": "self", "zone": "trash", "kinds": ["event", "stage"]}, "to": "hand", "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let multi = event("TX-B08", r#"[{"cond": "count", "filter": {"side": "self", "zone": "leader", "multicolored": true}, "op": ">=", "value": 1}]"#, r#"[{"block": "draw", "count": 1}]"#);
    let g = game(&[ev, st_card, pick, kinds, multi]);
    let mut st = table_in(&g);
    let with_trigger = put(&mut st, 0, TRASH, "TX-B04");
    let stage = put(&mut st, 0, TRASH, "TX-B05");
    let plain = put(&mut st, 0, TRASH, "TC-R01");
    let e = hand(&mut st, 0, "TX-B06");
    cast(&mut st, e);
    assert_eq!(card_options(&st), vec![with_trigger], "only the card whose text has a [Trigger]");
    say(&mut st, false);
    let e2 = hand(&mut st, 0, "TX-B07");
    cast(&mut st, e2);
    let mut got = card_options(&st);
    got.sort();
    // the two events just played lie in the trash too (rule 2-7-3)
    let mut want = vec![with_trigger, stage, e, e2];
    want.sort();
    assert_eq!(got, want, "an Event or a Stage, not the Character {plain:?}");
    say(&mut st, false);
    // The test leader is red only: not multicolored.
    let e = hand(&mut st, 0, "TX-B08");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(hand_size(&st, 0), before - 1);
    let lid = st.players[0].zones[LEADER][0].def;
    assert!(g.cards[lid].colors.len() < 2);
}

#[test]
fn a_condition_on_this_card_reads_its_current_power() {
    // "If this Character has 7000 power or more, draw 1": `only_source` limits the count to the effect's own card.
    let c = r#"{"id": "TX-B09", "name": "Climber", "kind": "character", "stats": {"cost": 1, "power": 5000}, "colors": ["red"], "traits": [],
        "effects": [{"trigger": "activate", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "character", "only_source": true, "stats": [{"stat": "power", "op": ">=", "value": 7000}]}, "op": ">=", "value": 1}],
                     "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#.to_string();
    let big = r#"{"id": "TX-B10", "name": "Other", "kind": "character", "stats": {"cost": 1, "power": 9000}, "colors": ["red"], "traits": [], "text": "test"}"#.to_string();
    let g = game(&[c, big]);
    let mut st = table_in(&g);
    let me = unit(&mut st, 0, "TX-B09");
    unit(&mut st, 0, "TX-B10");
    let act = |st: &State| st.legal_choices().iter().any(|c| matches!(c, Choice::Activate { card, .. } if *card == me));
    assert!(!act(&st), "5000: another card's 9000 does not count");
    dons(&mut st, 0, 2);
    give(&mut st, 0, me, 2);
    assert!(act(&st), "5000 + 2000 from given DON (rule 6-5-5-2)");
}

#[test]
fn an_extra_name_is_seen_by_name_filters_in_every_zone() {
    // Rule 2-1-3: a card treated as also having another name has it in every area (8-1-3-3-3 "according to the rules").
    let alias = r#"{"id": "TX-B11", "name": "Masked Rider", "also_names": ["Old Hero"], "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [], "text": "test"}"#.to_string();
    let pick = event("TX-B12", "[]", r#"[{"block": "move", "filter": {"side": "self", "zone": "trash", "names": {"any": ["Old Hero"]}}, "to": "hand", "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let have = event("TX-B13", r#"[{"cond": "count", "filter": {"side": "self", "zones": ["character", "leader", "stage"], "names": {"any": ["Old Hero"]}}, "op": ">=", "value": 1}]"#, r#"[{"block": "draw", "count": 1}]"#);
    let g = game(&[alias, pick, have]);
    let mut st = table_in(&g);
    let a = put(&mut st, 0, TRASH, "TX-B11");
    let e = hand(&mut st, 0, "TX-B12");
    cast(&mut st, e);
    assert_eq!(card_options(&st), vec![a]);
    choose(&mut st, a);
    // On the field it counts for "if you have [Old Hero]" (rule 3-1-2-1: the field).
    let mut st = table_in(&g);
    unit(&mut st, 0, "TX-B11");
    let e = hand(&mut st, 0, "TX-B13");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(hand_size(&st, 0), before);
}

// ---------------------------------------------------------------------------------------------
// filter-stat-vs-count (rules 3-1-4, 3-10)

#[test]
fn a_stat_compared_with_a_count_reads_the_count_when_the_choice_is_made() {
    // "K.O. up to 1 of your opponent's Characters with a cost equal to or less than the number of your opponent's Life cards."
    let ko = event("TX-C01", "[]", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "amount": {"cards": {"side": "opponent", "zone": "life"}}}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let three = r#"{"id": "TX-C02", "name": "Three", "kind": "character", "stats": {"cost": 3, "power": 3000}, "colors": ["green"], "traits": [], "text": "test"}"#.to_string();
    let g = game(&[ko, three]);
    let mut st = table_in(&g);
    let one = unit(&mut st, 1, "TC-R01");
    let t = unit(&mut st, 1, "TX-C02");
    st.players[1].zones[LIFE].truncate(2);
    let e = hand(&mut st, 0, "TX-C01");
    cast(&mut st, e);
    assert_eq!(card_options(&st), vec![one], "2 life: cost 1 yes, cost 3 no");
    say(&mut st, false);
    let mut st = table_in(&g);
    unit(&mut st, 1, "TC-R01");
    let t2 = unit(&mut st, 1, "TX-C02");
    let e = hand(&mut st, 0, "TX-C01");
    cast(&mut st, e);
    assert!(card_options(&st).contains(&t2), "5 life: cost 3 qualifies");
    let _ = t;
}

#[test]
fn a_pick_from_the_deck_with_a_stat_compared_with_a_count_is_not_sampled() {
    // The sampler cannot test such a filter on an unseen card, so it declines instead of guessing.
    let look = event("TX-C03", "[]", r#"[{"block": "move", "filter": {"side": "self", "zone": "deck", "stats": [{"stat": "cost", "op": "<=", "amount": {"cards": {"side": "self", "zone": "life"}}}]}, "to": "hand", "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let g = game(&[look]);
    let mut st = table_in(&g);
    let e = hand(&mut st, 0, "TX-C03");
    cast(&mut st, e);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_no_hidden_card_stated(&st, 1);
    let r = st.observe(0).sample(g.clone(), 1);
    assert!(matches!(r, Err(crate::SampleError::Unsupported(_))), "{:?}", r.err());
}

// ---------------------------------------------------------------------------------------------
// hand-cost-change-self (rules 2-8-2, 2-7-6, 6-5-3-1)

#[test]
fn a_cost_change_in_the_hand_applies_to_that_card_only_while_its_condition_holds() {
    // "If you have 2 or less Life cards, give this card in your hand -2 cost."
    let c = r#"{"id": "TX-D01", "name": "Late Bloomer", "kind": "character", "stats": {"cost": 3, "power": 5000}, "colors": ["red"], "traits": [],
        "continuous": [{"in_hand": true, "cost": -2, "conditions": [{"cond": "zone-count", "zone": "life", "op": "<=", "value": 2}]}], "text": "test"}"#.to_string();
    let g = game(&[c]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let h = hand(&mut st, 0, "TX-D01");
    let other = hand(&mut st, 0, "TX-D01");
    assert!(!can_play(&st, h), "cost 3 with one DON");
    st.players[0].zones[LIFE].truncate(2);
    assert!(can_play(&st, h), "cost 1 now");
    let cost_of = |st: &State, viewer: Option<usize>, h: Handle| {
        let (o, z, i) = st.locate(h).unwrap();
        st.ctx().stat_as_seen_by(viewer, o, z, &st.players[o].zones[z][i], 0)
    };
    assert_eq!(cost_of(&st, None, h), 1);
    assert_eq!(cost_of(&st, Some(1), h), 3, "the opponent cannot see the hand card, so nothing of it shows");
    play(&mut st, h);
    assert_eq!(where_is(&st, h), Some((0, CHAR)));
    assert_eq!(cost_of(&st, None, h), 3, "in play the hand effect does not apply");
    assert_eq!(cost_of(&st, None, other), 1, "each copy in the hand changes only itself");
    assert_no_hidden_card_stated(&st, 1);
}

// ---------------------------------------------------------------------------------------------
// ko-leader-or-stage, target-any-card-on-field (rules 1-3-1, 3-1-2, 3-8, 4-4-1)

#[test]
fn remove_reaches_the_stage_and_rest_reaches_any_card_of_the_field_including_don() {
    let ko = event("TX-E01", "[]", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "stage"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let rest = event("TX-E02", "[]", r#"[{"block": "rest", "filter": {"side": "opponent", "zones": ["character", "leader", "stage", "cost-area"]}, "chooser": "self", "pick": {"min": 0, "max": 2}}]"#);
    let rested = event("TX-E03", r#"[{"cond": "count", "filter": {"side": "opponent", "zones": ["character", "leader", "stage", "cost-area"], "rested": true}, "op": ">=", "value": 2}]"#, r#"[{"block": "draw", "count": 1}]"#);
    let g = game(&[ko, rest, rested]);
    let mut st = table_in(&g);
    let s = put(&mut st, 1, STAGE, "TC-S01");
    let e = hand(&mut st, 0, "TX-E01");
    cast(&mut st, e);
    assert_eq!(card_options(&st), vec![s]);
    choose(&mut st, s);
    assert_eq!(where_is(&st, s), Some((1, TRASH)), "the Stage went to its owner's trash");
    let mut st = table_in(&g);
    let s = put(&mut st, 1, STAGE, "TC-S01");
    dons(&mut st, 1, 1);
    let don = st.players[1].zones[COST][0].handle;
    let l1 = leader(&st, 1);
    let e = hand(&mut st, 0, "TX-E02");
    cast(&mut st, e);
    let mut opts = card_options(&st);
    opts.sort();
    let mut want = vec![l1, s, don];
    want.sort();
    assert_eq!(opts, want, "the Leader, the Stage and the DON!! card are cards of the field");
    choose(&mut st, don);
    choose(&mut st, s);
    assert!(inst(&st, don).rested && inst(&st, s).rested);
    let e = hand(&mut st, 0, "TX-E03");
    let before = hand_size(&st, 0);
    cast(&mut st, e);
    assert_eq!(hand_size(&st, 0), before, "two rested cards on the opponent's field");
}

// ---------------------------------------------------------------------------------------------
// The loader refuses what the engine cannot do exactly

#[test]
fn the_loader_names_the_field_of_a_bad_amount_check_or_filter() {
    let bad = |card: String, needle: &str| {
        let mut files = op_files();
        let v: serde_json::Value = serde_json::from_str(&card).unwrap();
        files.push((format!("cards/test/{}.json", v["id"].as_str().unwrap()), card));
        let e = Game::load(&files).unwrap_err().to_string();
        assert!(e.contains(needle), "{e}");
    };
    bad(event("TX-F01", r#"[{"cond": "compare", "left": {"value": 1, "cards": {}}, "op": "<", "right": {"value": 2}}]"#, r#"[{"block": "draw", "count": 1}]"#), "conditions[0].left");
    bad(event("TX-F02", r#"[{"cond": "any", "of": [[{"cond": "turn", "whose": "yours"}]]}]"#, r#"[{"block": "draw", "count": 1}]"#), "conditions[0].of");
    bad(event("TX-F03", "[]", r#"[{"block": "check", "conditions": []}]"#), "actions[0].conditions");
    bad(event("TX-F04", "[]", r#"[{"block": "remove", "filter": {"side": "opponent", "zone": "character", "kind": "character", "kinds": ["stage"]}, "chooser": "self"}]"#), "filter.kinds");
    bad(event("TX-F05", "[]", r#"[{"block": "find", "filter": {"zone": "deck", "stats": [{"stat": "cost", "op": "<=", "amount": {"value": 2}}]}, "to": "hand"}]"#), "filter.stats");
    bad(event("TX-F06", "[]", r#"[{"block": "rest", "filter": {"side": "opponent", "zone": "trash"}, "chooser": "self"}]"#), "not restable");
    bad(r#"{"id": "TX-F07", "name": "X", "kind": "character", "stats": {"cost": 1}, "colors": ["red"], "traits": [], "continuous": [{"in_hand": true, "stat": "power", "amount": 1000}], "text": "t"}"#.to_string(), "in_hand");
    bad(r#"{"id": "TX-F08", "name": "X", "kind": "character", "stats": {"cost": 1}, "colors": ["red"], "traits": [], "continuous": [{"filter": {"side": "self", "zone": "character", "only_source": true}, "stat": "power", "amount": 1000}], "text": "t"}"#.to_string(), "continuous[0].filter");
    bad(event("TX-F09", "[]", r#"[{"block": "move", "filter": {"side": "self", "zone": "trash", "has_trigger": ["on-nothing"]}, "to": "hand", "chooser": "self"}]"#), "has_trigger[0]");
}

/// Original cards that use every feature of this group, for random full games.
fn feature_cards() -> Vec<String> {
    let ch = |id: &str, cost: i64, power: i64, extra: &str| {
        format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "character", "stats": {{"cost": {cost}, "power": {power}, "counter": 1000}}, "colors": ["red"], "traits": ["Crew"]{extra}, "text": "test"}}"#)
    };
    let ev = |id: &str, cost: i64, extra: &str| format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "event", "stats": {{"cost": {cost}}}, "colors": ["red"], "traits": []{extra}, "text": "test"}}"#);
    let ko_vs_life = r#"{"block": "remove", "filter": {"side": "opponent", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "amount": {"cards": {"side": "opponent", "zone": "life"}}}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}"#;
    vec![
        ch("TX-W01", 1, 2000, &format!(r#", "effects": [{{"trigger": "on-play", "conditions": [{{"cond": "compare", "left": {DON_ON_FIELD_SELF}, "op": "<=", "right": {DON_ON_FIELD_OPP}}}], "actions": [{{"block": "draw", "count": 1}}]}}]"#)),
        ev("TX-W02", 1, &format!(r#", "effects": [{{"trigger": "on-play", "actions": [{{"block": "draw", "count": 1}}, {{"block": "check", "conditions": [{{"cond": "zone-count", "zone": "life", "op": "<=", "value": 4}}]}}, {ko_vs_life}]}}]"#)),
        ch("TX-W03", 3, 5000, r#", "continuous": [{"in_hand": true, "cost": -2, "conditions": [{"cond": "zone-count", "zone": "life", "op": "<=", "value": 3}]}]"#),
        ch("TX-W04", 2, 4000, r#", "effects": [{"trigger": "activate", "once_per_turn": "card", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "character", "only_source": true, "stats": [{"stat": "power", "op": ">=", "value": 5000}]}, "op": ">=", "value": 1}], "actions": [{"block": "draw", "count": 1}, {"block": "discard", "count": 1}, {"block": "bonus", "stat": "power", "amount": 1000, "target": "self", "scale": {"by": {"cards": {"side": "self", "zone": "hand"}}, "every": 2}}]}]"#),
        ev("TX-W05", 1, r#", "effects": [{"trigger": "on-play", "actions": [{"block": "rest", "filter": {"side": "opponent", "zones": ["character", "leader", "stage", "cost-area"]}, "chooser": "self", "pick": {"min": 0, "max": 2}}]}]"#),
        ev("TX-W06", 0, r#", "effects": [{"trigger": "on-play", "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "stage"}, "chooser": "self", "pick": {"min": 0, "max": 1}},
            {"block": "bonus", "stat": "power", "amount": 1000, "target": "chosen", "filter": {"side": "self", "zones": ["character", "leader"]}, "chooser": "self", "pick": {"min": 0, "max": 1}},
            {"block": "discard", "count": 1}, {"block": "grant-flag", "flag": "double-attack", "target": "that-card"},
            {"block": "move", "filter": {"side": "self", "zone": "deck", "kind": "event"}, "to": "hand", "chooser": "self", "pick": {"min": 0, "max": 1}},
            {"block": "discard", "count": 1}, {"block": "bonus", "stat": "power", "amount": 1000, "target": "that-card"}]}]"#),
        ch("TX-W07", 1, 3000, r#", "also_names": ["Captain Rowan"], "effects": [{"trigger": "on-play", "actions": [{"block": "check", "conditions": [{"cond": "zone-count", "zone": "hand", "op": ">=", "value": 2}]}, {"block": "move", "target": "self", "to": "deck"}]}]"#),
        ch("TX-W08", 2, 3000, r#", "effects": [{"trigger": "on-play", "actions": [{"block": "move", "filter": {"side": "self", "zone": "trash", "has_trigger": ["on-taken"], "kinds": ["event", "stage"]}, "to": "hand", "chooser": "self", "pick": {"min": 0, "max": 1}}]}, {"trigger": "on-taken", "actions": [{"block": "play", "source": "self"}]}]"#),
        ev("TX-W09", 1, r#", "effects": [{"trigger": "on-play", "conditions": [{"cond": "any", "of": [[{"cond": "zone-count", "zone": "life", "op": "<=", "value": 2}], [{"cond": "count", "filter": {"side": "self", "zones": ["character", "leader", "stage"], "names": {"any": ["Captain Rowan"]}}, "op": ">=", "value": 2}]]}], "actions": [{"block": "draw", "count": 2}]}, {"trigger": "on-taken", "actions": [{"block": "draw", "count": 1}]}]"#),
        ch("TX-W10", 2, 3000, r#", "effects": [{"trigger": "on-play", "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character", "base_stats": [{"stat": "power", "op": "<=", "value": 3000}]}, "chooser": "self", "pick": {"min": 0, "max": 1}}]}]"#),
        ev("TX-W11", 1, r#", "effects": [{"trigger": "on-response", "window": "counter", "actions": [{"block": "bonus", "stat": "power", "amount": 2000, "target": "attacked-unit", "duration": "until-end-of-battle"}, {"block": "check", "conditions": [{"cond": "compare", "left": {"cards": {"side": "self", "zone": "life"}}, "op": "<", "right": {"cards": {"side": "opponent", "zone": "life"}}}]}, {"block": "bonus", "stat": "power", "amount": 2000, "target": "attacked-unit", "duration": "until-end-of-battle"}]}]"#),
        ch("TX-W12", 2, 3000, &format!(r#", "continuous": [{{"conditions": [{{"cond": "compare", "left": {DON_ON_FIELD_SELF}, "op": ">=", "right": {{"value": 4}}}}], "stat": "power", "amount": 2000}}, {{"stat": "power", "amount": 1000, "scale": {{"by": {{"cards": {{"side": "self", "zone": "trash"}}}}, "every": 3}}}}]"#)),
    ]
}

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string(), r#"{"id": "TC-R01", "count": 2}"#.to_string()];
    for c in feature_cards() {
        let v: serde_json::Value = serde_json::from_str(&c).unwrap();
        let id = v["id"].as_str().unwrap().to_string();
        entries.push(format!(r#"{{"id": "{id}", "count": 4}}"#));
        files.push((format!("cards/test/{id}.json"), c));
    }
    files.push(("decks/w1a-red.json".to_string(), format!(r#"{{"id": "w1a-red", "name": "Wave 1 A", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_the_new_features_finish_replay_save_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..16u64 {
        let decks = if seed % 2 == 0 { ["w1a-red", "test-green"] } else { ["test-green", "w1a-red"] };
        let mut st = State::new(g.clone(), seed, &decks).unwrap();
        let mut rng = crate::Rng::new(seed * 31 + 7);
        for step in 0..20000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            if step % 7 == 0 {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}"));
                assert_eq!(loaded.state_hash(), st.state_hash());
                assert_eq!(loaded.legal_choices(), st.legal_choices());
                for viewer in 0..2 {
                    match st.observe(viewer).sample(g.clone(), step as u64) {
                        Ok(s) => assert_eq!(s.observe(viewer).view, st.observe(viewer).view, "seed {seed} step {step}: a sample shows the viewer what it saw"),
                        Err(crate::SampleError::Unsupported(_)) => {}
                        Err(e) => panic!("seed {seed} step {step}: {e}"),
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
    assert_eq!(finished, 16);
    // every new mechanic occurred in these games
    let hits = crate::cov::take();
    for m in ["cond-compare", "cond-any", "check-passed", "check-stopped", "block-rest-ready-non-unit", "filter-names", "continuous-scaled", "bonus-scaled", "target-that-card", "sample-chosen-hidden", "move-self"] {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "{m} never ran: {hits:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// scaled-amount (rules 8-1-3-3 permanent effects read continuously, 8-1-4-1 one-shot effects fixed when resolved)

#[test]
fn a_scaled_continuous_bonus_follows_the_count_and_a_scaled_one_shot_bonus_is_fixed_when_given() {
    // "+1000 power for every 2 Events in your trash" (continuous) and "your Leader gains +1000 power for each of your
    // Characters during this turn" (one shot).
    let grow = r#"{"id": "TX-H01", "name": "Archivist", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [],
        "continuous": [{"stat": "power", "amount": 1000, "scale": {"by": {"cards": {"side": "self", "zone": "trash", "kind": "event"}}, "every": 2}}], "text": "test"}"#.to_string();
    let rally = event("TX-H02", "[]", r#"[{"block": "bonus", "stat": "power", "amount": 1000, "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "self",
        "scale": {"by": {"cards": {"side": "self", "zone": "character"}}}}]"#);
    let g = game(&[grow, rally]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-H01");
    assert_eq!(power(&st, a), 1000);
    put(&mut st, 0, TRASH, "TC-E01");
    assert_eq!(power(&st, a), 1000, "one Event: 0 times");
    put(&mut st, 0, TRASH, "TC-E01");
    put(&mut st, 0, TRASH, "TC-R01");
    assert_eq!(power(&st, a), 2000, "two Events (a Character does not count)");
    unit(&mut st, 0, "TC-R01");
    let l = leader(&st, 0);
    let base = power(&st, l);
    let e = hand(&mut st, 0, "TX-H02");
    cast(&mut st, e);
    assert_eq!(power(&st, l), base + 2000, "two Characters when it resolved");
    unit(&mut st, 0, "TC-R01");
    assert_eq!(power(&st, l), base + 2000, "a one-shot bonus does not follow the count afterwards");
    assert_eq!(power(&st, a), 2000, "three Events now (the played event is in the trash): still floor(3 / 2) = 1");
}

#[test]
fn a_no_text_filter_matches_only_cards_without_any_text() {
    // Rule 2-8-5: a card without card text has "no base effect"; a keyword (2-8-1) or a [Trigger] (2-11-2) is text.
    let vanilla = r#"{"id": "TX-I01", "name": "Plain", "kind": "character", "stats": {"cost": 1, "power": 3000}, "colors": ["red"], "traits": [], "text": ""}"#.to_string();
    let keyword = r#"{"id": "TX-I02", "name": "Guard", "kind": "character", "stats": {"cost": 1, "power": 3000}, "colors": ["red"], "traits": [], "flags": ["blocker"], "text": "test"}"#.to_string();
    let play = event("TX-I03", "[]", r#"[{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character", "no_text": true}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let g = game(&[vanilla, keyword, play]);
    let mut st = table_in(&g);
    let v = hand(&mut st, 0, "TX-I01");
    hand(&mut st, 0, "TX-I02");
    hand(&mut st, 0, "TC-E01");
    let e = hand(&mut st, 0, "TX-I03");
    cast(&mut st, e);
    assert_eq!(card_options(&st), vec![v]);
}

// ---------------------------------------------------------------------------------------------
// target-union-name-or-kind (rules 2-1-2, 2-2-4-3: a union of a kind and a name)

#[test]
fn an_either_filter_offers_the_union_of_its_alternatives() {
    // "Up to 1 of your Characters or [Captain Rowan] gains +2000 power": any own Character, or the card named so (here the Leader).
    let c = event("TX-J01", "[]", r#"[{"block": "bonus", "stat": "power", "amount": 2000, "target": "chosen", "chooser": "self", "pick": {"min": 0, "max": 1},
        "filter": {"side": "self", "either": [{"zone": "character"}, {"zones": ["character", "leader"], "names": {"any": ["Captain Rowan"]}}]}}]"#);
    let other = event("TX-J02", "[]", r#"[{"block": "bonus", "stat": "power", "amount": 2000, "target": "chosen", "chooser": "self", "pick": {"min": 0, "max": 1},
        "filter": {"side": "self", "either": [{"zone": "character", "traits": {"any": ["Nobody"]}}, {"zones": ["character", "leader"], "names": {"any": ["Nobody Either"]}}]}}]"#);
    let g = game(&[c, other]);
    let mut st = table_in(&g);
    let u = unit(&mut st, 0, "TC-R01");
    let l = leader(&st, 0);
    let e = hand(&mut st, 0, "TX-J01");
    cast(&mut st, e);
    let mut got = card_options(&st);
    got.sort();
    let mut want = vec![u, l];
    want.sort();
    assert_eq!(got, want);
    choose(&mut st, l);
    let e = hand(&mut st, 0, "TX-J02");
    cast(&mut st, e);
    assert!(st.prompt.is_none(), "no alternative matches: nothing to pick in an open zone");
    // the loader: an alternative keeps the side of the whole filter
    let bad = event("TX-J03", "[]", r#"[{"block": "remove", "chooser": "self", "filter": {"side": "opponent", "either": [{"zone": "character"}, {"side": "self", "zone": "character"}]}}]"#);
    let mut files = op_files();
    files.push(("cards/test/TX-J03.json".into(), bad));
    let err = Game::load(&files).unwrap_err().to_string();
    assert!(err.contains("either[1].side"), "{err}");
}

// ---------------------------------------------------------------------------------------------
// select-then-refer (rules 8-4-4: a chosen card; 3-1-6: a card that changed areas is a new card)

#[test]
fn that_card_is_the_card_an_earlier_step_of_the_effect_chose() {
    // "Up to 1 of your Characters gains +1000 power during this turn. Then, if you have 1 or more cards in your hand, that card
    // gains [Double Attack] during this turn."
    let c = event("TX-K01", "[]", r#"[{"block": "bonus", "stat": "power", "amount": 1000, "target": "chosen", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}},
        {"block": "draw", "count": 1}, {"block": "check", "conditions": [{"cond": "zone-count", "zone": "hand", "op": ">=", "value": 1}]},
        {"block": "discard", "count": 1}, {"block": "grant-flag", "flag": "double-attack", "target": "that-card"}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TC-R01");
    let b = unit(&mut st, 0, "TC-R01");
    hand(&mut st, 0, "TC-R01");
    let e = hand(&mut st, 0, "TX-K01");
    cast(&mut st, e);
    choose(&mut st, b);
    assert_eq!(purpose(&st), Some(Purpose::Discard));
    // the effect remembers `b`; the opponent sees it (an open zone). Saves and replays keep it: see the random games below.
    let obs = st.observe(1);
    let txt = serde_json::to_string(&obs).unwrap();
    assert!(txt.contains(&format!("\"chosen\":{}", b.0)), "{txt}");
    let h = card_options(&st)[0];
    choose(&mut st, h);
    assert!(has_flag(&st, b, "double-attack") && !has_flag(&st, a, "double-attack"));
    // with nothing chosen, "that card" is nobody
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TC-R01");
    hand(&mut st, 0, "TC-R01");
    let e = hand(&mut st, 0, "TX-K01");
    cast(&mut st, e);
    say(&mut st, false);
    let h = card_options(&st)[0];
    choose(&mut st, h);
    assert!(!has_flag(&st, a, "double-attack"));
}

#[test]
fn a_remembered_card_in_a_hidden_zone_is_not_shown() {
    // A pick from the deck to the hand, then a bonus to "that card" (nothing: it is not a unit). The opponent learns nothing.
    let c = event("TX-K02", "[]", r#"[{"block": "move", "filter": {"side": "self", "zone": "deck"}, "to": "hand", "chooser": "self", "pick": {"min": 0, "max": 1}},
        {"block": "discard", "count": 1}, {"block": "bonus", "stat": "power", "amount": 1000, "target": "that-card"}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    hand(&mut st, 0, "TC-R01");
    let e = hand(&mut st, 0, "TX-K02");
    cast(&mut st, e);
    let pick = card_options(&st)[0];
    choose(&mut st, pick);
    assert_eq!(purpose(&st), Some(Purpose::Discard));
    let obs = st.observe(1);
    let txt = serde_json::to_string(&obs).unwrap();
    assert!(!txt.contains(&format!("\"chosen\":{}", pick.0)) && txt.contains("\"chosen_hidden\":true"), "{txt}");
    assert_no_hidden_card_stated(&st, 1);
}

#[test]
fn a_grant_of_several_statuses_offers_a_unit_that_lacks_any_of_them() {
    // "cannot be K.O.'d during this battle" is two statuses (rule 10-2-1-3); a unit with one of them printed may still be chosen.
    let c = event("TX-K03", "[]", r#"[{"block": "grant-flag", "flag": "cannot-be-koed-in-battle", "also": ["cannot-be-koed-by-effects"], "target": "chosen", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#);
    let tough = r#"{"id": "TX-K04", "name": "Tough", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [], "flags": ["cannot-be-koed-in-battle"], "text": "test"}"#.to_string();
    let g = game(&[c, tough]);
    let mut st = table_in(&g);
    let t = unit(&mut st, 0, "TX-K04");
    let e = hand(&mut st, 0, "TX-K03");
    cast(&mut st, e);
    assert_eq!(card_options(&st), vec![t]);
    choose(&mut st, t);
    assert!(has_flag(&st, t, "cannot-be-koed-by-effects") && has_flag(&st, t, "cannot-be-koed-in-battle"));
}

// ---------------------------------------------------------------------------------------------
// if-you-do shapes: a "do not have N" condition, then the effect's own card leaves the field (rules 3-1-6, 6-5-5-4)

#[test]
fn the_effects_own_card_can_move_from_the_field_to_the_bottom_of_its_deck() {
    // "[On Play] If you do not have 2 Characters with a cost of 1 or more, place this Character at the bottom of the owner's deck."
    let c = r#"{"id": "TX-L01", "name": "Drifter", "kind": "character", "stats": {"cost": 1, "power": 4000}, "colors": ["red"], "traits": [],
        "effects": [{"trigger": "on-play", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "character", "stats": [{"stat": "cost", "op": ">=", "value": 1}]}, "op": "<", "value": 2}],
                     "actions": [{"block": "move", "target": "self", "to": "deck"}]}], "text": "test"}"#.to_string();
    let g = game(&[c]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let h = hand(&mut st, 0, "TX-L01");
    play(&mut st, h);
    assert_eq!(where_is(&st, h), Some((0, DECK)), "only itself on the field: back to the deck");
    assert_eq!(st.players[0].zones[DECK].last().unwrap().handle, h, "at the bottom");
    assert_eq!(rested_dons(&st, 0), 1);
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    unit(&mut st, 0, "TC-R01");
    let h = hand(&mut st, 0, "TX-L01");
    play(&mut st, h);
    assert_eq!(where_is(&st, h), Some((0, CHAR)), "two Characters with a cost of 1 or more: it stays");
    // the loader: a self move cannot go to a unit zone, and takes no filter
    let bad = event("TX-L02", "[]", r#"[{"block": "move", "target": "self", "to": "character"}]"#);
    let mut files = op_files();
    files.push(("cards/test/TX-L02.json".into(), bad));
    assert!(Game::load(&files).unwrap_err().to_string().contains("actions[0].to"));
}
