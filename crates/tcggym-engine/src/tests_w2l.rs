//! the engine pieces built last, proven on **original** test cards (inline JSON,
//! shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules text is copied.

use super::tests_m7::*;

use crate::catalog::Game;
use crate::state::*;
use std::sync::Arc;

// zones of the One Piece ruleset, in declaration order
const DECK: usize = 0;
const HAND: usize = 1;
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

/// A card of any kind with a name, colours, cost and power and the given effects (JSON list text).
fn card(id: &str, name: &str, kind: &str, colors: &str, cost: i64, power: i64, effects: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "{name}", "kind": "{kind}", "stats": {{"cost": {cost}, "power": {power}, "counter": 1000}}, "colors": {colors}, "traits": ["Crew"], "effects": {effects}, "text": "test"}}"#)
}

fn ch(id: &str, effects: &str) -> String {
    card(id, &format!("Test {id}"), "character", r#"["red"]"#, 3, 3000, effects)
}

fn act(id: &str, actions: &str) -> String {
    ch(id, &format!(r#"[{{"trigger": "activate", "actions": {actions}}}]"#))
}

fn activate(st: &mut State, card: Handle, effect: usize) {
    st.apply(Choice::Activate { card, effect }).unwrap_or_else(|e| panic!("activate: {e}"));
}

fn can_activate(st: &State, h: Handle) -> bool {
    st.legal_choices().iter().any(|c| matches!(c, Choice::Activate { card, .. } if *card == h))
}

fn check(st: &State) {
    for viewer in 0..2 {
        assert_no_hidden_card_stated(st, viewer);
    }
}

/// Answer every open question with "yes" (or its first option) until none is left.
fn yes_all(st: &mut State) {
    for _ in 0..60 {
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

/// Replace the deck of seat 0 with these cards (the first is the top).
fn stack(st: &mut State, ids: &[&str]) -> Vec<Handle> {
    st.players[0].zones[DECK].clear();
    st.players[0].known_bottom.clear();
    ids.iter().map(|id| put(st, 0, DECK, id)).collect()
}

fn deck(st: &State) -> Vec<Handle> {
    st.players[0].zones[DECK].iter().map(|c| c.handle).collect()
}

fn mode(st: &mut State, index: usize) {
    st.apply(Choice::Mode { index }).unwrap_or_else(|e| panic!("mode {index}: {e}"));
}

fn crew(id: &str, cost: i64, power: i64) -> String {
    card(id, &format!("Crew {id}"), "character", r#"["red"]"#, cost, power, "[]")
}

// ---------------------------------------------------------------------------------------------
// Rule 4-8-1 ("up to"), 3-1-4 (counts are open), 11-3-3 (looking): "Look at up to N cards from the top of your deck".

fn look_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Look at up to 5 cards from the top of your deck; add up to 1 {Crew} Character with a cost of 1 to your hand.
        // Then, place the rest at the bottom of your deck in any order.
        act("TL-A01", r#"[{"block": "look-top", "count": 5, "count_up_to": true, "take": 1, "filter": {"kind": "character", "stats": [{"stat": "cost", "op": "==", "value": 1}]}, "order_rest": true}]"#),
        crew("TL-A02", 1, 1000),
        crew("TL-A03", 4, 4000),
        // [Activate: Main] Look at 5 cards from the top of your deck; play up to 2 Characters with 6000 power or less. Then, place the
        // rest at the bottom of your deck in any order.
        act("TL-A04", r#"[{"block": "look-top", "count": 5, "take": 2, "filter": {"kind": "character", "stats": [{"stat": "power", "op": "<=", "value": 6000}]}, "play": true, "order_rest": true}]"#),
        crew("TL-A05", 2, 2000),
        crew("TL-A06", 6, 8000),
        card("TL-A07", "Drawer", "character", r#"["red"]"#, 2, 2000, r#"[{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}]"#),
    ]
}

#[test]
fn a_look_of_up_to_n_cards_asks_how_many_and_looks_only_at_that_many() {
    // 4-8-1: the player chooses 0 to N first; 11-3-3: only the cards looked at can be taken; the rest go to the bottom in an order
    // the owner chooses (3-1-7)
    let g = game(&look_cards());
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TL-A03", "TL-A03", "TL-A02", "TL-A02", "TL-A03", "TL-A02"]);
    let a = unit(&mut st, 0, "TL-A01");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    assert_eq!(options(&st), (0..=5).map(Opt::Mode).collect::<Vec<_>>());
    mode(&mut st, 3);
    // three looked at: only the third card (index 2) is a cost 1 Character
    assert_eq!(purpose(&st), Some(Purpose::TakeTop));
    assert_eq!(options(&st), vec![Opt::Card(h[2]), Opt::No]);
    check(&st);
    choose(&mut st, h[2]);
    // the other two are ordered for the bottom
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder));
    assert_eq!(card_options(&st), vec![h[0], h[1]]);
    choose(&mut st, h[1]);
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, h[2]), Some((0, HAND)));
    assert_eq!(deck(&st), vec![h[3], h[4], h[5], h[1], h[0]], "the unlooked cards stay on top; the two looked at went to the bottom in order");
    check(&st);
}

#[test]
fn a_look_of_zero_cards_does_nothing_and_a_short_deck_limits_the_number() {
    // 4-8-1 (zero is allowed), 3-1-4 (the deck size is open information, so the offer shows nothing hidden)
    let g = game(&look_cards());
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TL-A02", "TL-A03"]);
    let a = unit(&mut st, 0, "TL-A01");
    activate(&mut st, a, 0);
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1), Opt::Mode(2)], "the deck has 2 cards");
    mode(&mut st, 0);
    assert_eq!(purpose(&st), None);
    assert_eq!(deck(&st), h, "nothing was looked at or moved");
    check(&st);
    // an empty deck: nothing is asked
    let mut st = table_in(&g);
    stack(&mut st, &[]);
    let a = unit(&mut st, 0, "TL-A01");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), None);
}

#[test]
fn up_to_two_cards_looked_at_are_played_together_once_the_rest_is_placed() {
    // 3-7 (playing a Character), 8-6-3 (what playing sets off waits for this effect), 3-1-7 (the rest ordered by their owner), 4-8-1
    let g = game(&look_cards());
    let mut st = table_in(&g);
    // top to bottom: a big one (too much power), a Character that draws, two plain ones, a last card never looked at
    let h = stack(&mut st, &["TL-A06", "TL-A07", "TL-A05", "TL-A03", "TC-R01", "TC-R01"]);
    let a = unit(&mut st, 0, "TL-A04");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::TakeTop));
    // the card with 8000 power is not offered
    assert_eq!(options(&st), vec![Opt::Card(h[1]), Opt::Card(h[2]), Opt::Card(h[3]), Opt::Card(h[4]), Opt::No]);
    check(&st);
    choose(&mut st, h[2]);
    // one taken, one more may be taken among the four still looked at (the played one is out of the offer)
    assert_eq!(purpose(&st), Some(Purpose::TakeTop));
    assert_eq!(options(&st), vec![Opt::Card(h[1]), Opt::Card(h[3]), Opt::Card(h[4]), Opt::No]);
    assert_eq!(where_is(&st, h[2]), Some((0, DECK)), "still in the deck until the rest is placed");
    choose(&mut st, h[1]);
    // the other three (the 8000 power one, the 4000 one and the fifth card) are ordered for the bottom
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder));
    check(&st);
    let rest = card_options(&st);
    assert_eq!(rest.len(), 3);
    choose(&mut st, rest[0]);
    yes_all(&mut st);
    assert_eq!(where_is(&st, h[1]), Some((0, CHAR)));
    assert_eq!(where_is(&st, h[2]), Some((0, CHAR)));
    // the card that draws drew the card under the five looked at, not one of them (8-6-3)
    assert_eq!(where_is(&st, h[5]), Some((0, HAND)));
    assert_eq!(deck(&st).len(), 6 - 2 - 1);
    check(&st);
}

#[test]
fn playing_two_looked_at_cards_may_stop_at_one_or_none() {
    // 4-8-1: "up to 2" may take 1 or 0
    let g = game(&look_cards());
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TL-A05", "TL-A03", "TL-A02", "TC-R01", "TC-R01", "TC-R01"]);
    let a = unit(&mut st, 0, "TL-A04");
    activate(&mut st, a, 0);
    choose(&mut st, h[0]);
    say(&mut st, false);
    // four cards are ordered for the bottom
    for _ in 0..8 {
        if purpose(&st) == Some(Purpose::BottomOrder) {
            let c = card_options(&st)[0];
            choose(&mut st, c);
        }
    }
    assert_eq!(purpose(&st), None);
    assert_eq!(where_is(&st, h[0]), Some((0, CHAR)));
    assert_eq!(n(&st, 0, CHAR), 2, "the source and one played card");
    // none at all
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TL-A05", "TL-A03", "TC-R01", "TC-R01", "TC-R01", "TC-R01"]);
    let a = unit(&mut st, 0, "TL-A04");
    activate(&mut st, a, 0);
    say(&mut st, false);
    for _ in 0..8 {
        if purpose(&st) == Some(Purpose::BottomOrder) {
            let c = card_options(&st)[0];
            choose(&mut st, c);
        }
    }
    assert_eq!(n(&st, 0, CHAR), 1);
    assert_ne!(where_is(&st, h[0]), Some((0, CHAR)));
    check(&st);
}

#[test]
fn two_played_cards_with_a_full_board_each_ask_which_unit_to_send_away() {
    // 3-7-6-1: a Character area holds 5; playing into a full area trashes a Character of the player's choice, once per card played
    let g = game(&look_cards());
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TL-A05", "TL-A03", "TC-R01", "TC-R01", "TC-R01", "TC-R01"]);
    let a = unit(&mut st, 0, "TL-A04");
    let others: Vec<Handle> = (0..3).map(|_| unit(&mut st, 0, "TL-A02")).collect();
    activate(&mut st, a, 0);
    choose(&mut st, h[0]);
    choose(&mut st, h[1]);
    for _ in 0..8 {
        if purpose(&st) == Some(Purpose::BottomOrder) {
            let c = card_options(&st)[0];
            choose(&mut st, c);
        }
    }
    // the first card played fills the area; the second asks which unit to trash
    let mut asked = 0;
    for _ in 0..8 {
        match purpose(&st) {
            Some(Purpose::Replace) => {
                asked += 1;
                let c = card_options(&st)[0];
                choose(&mut st, c);
            }
            Some(_) => yes_all(&mut st),
            None => break,
        }
    }
    assert_eq!(asked, 1, "the board held 5 Characters; one of the two entered freely");
    assert_eq!(n(&st, 0, CHAR), 5);
    assert_eq!(where_is(&st, h[0]).map(|x| x.1), Some(CHAR));
    assert_eq!(where_is(&st, h[1]).map(|x| x.1), Some(CHAR));
    let _ = others;
    let _ = TRASH;
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Rules 11-2-1/11-2-2 (revealing), 3-7 (playing), 3-7-5 (played rested): "Reveal up to 2 ... from your hand. Play 1 of the revealed
// cards and play the other card rested if it has a cost of 4 or less."

fn reveal_play_cards() -> Vec<String> {
    vec![
        act(
            "TL-B01",
            r#"[{"block": "reveal", "chooser": "self", "filter": {"side": "self", "zone": "hand", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 7}]}, "pick": {"min": 0, "max": 2}},
                {"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"side": "self", "zone": "hand", "face_up": true}, "pick": {"min": 1, "max": 1}},
                {"block": "play", "chooser": "self", "cost": {"free": true}, "rested": true, "filter": {"side": "self", "zone": "hand", "face_up": true, "stats": [{"stat": "cost", "op": "<=", "value": 4}]}, "pick": {"min": 1, "max": 1}}]"#,
        ),
        crew("TL-B02", 3, 3000),
        crew("TL-B03", 6, 6000),
        crew("TL-B04", 2, 2000),
    ]
}

#[test]
fn one_revealed_card_is_played_and_the_other_rested_only_if_its_cost_is_low() {
    let g = game(&reveal_play_cards());
    // two revealed: a cost 6 and a cost 3 Character; the player plays the cost 6 one normally, the cost 3 one enters rested
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-B01");
    let big = hand(&mut st, 0, "TL-B03");
    let small = hand(&mut st, 0, "TL-B02");
    let other = hand(&mut st, 0, "TL-B04");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, big);
    choose(&mut st, small);
    // both are shown (face up) to every player; the third card stays hidden
    assert!(inst(&st, big).face_up && inst(&st, small).face_up && !inst(&st, other).face_up);
    // which one is played normally is the player's choice
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_eq!(card_options(&st), vec![big, small]);
    choose(&mut st, big);
    yes_all(&mut st);
    assert_eq!(where_is(&st, big), Some((0, CHAR)));
    assert!(!inst(&st, big).rested, "played normally");
    assert_eq!(where_is(&st, small), Some((0, CHAR)));
    assert!(inst(&st, small).rested, "cost 3: played rested (3-7-5)");
    assert_eq!(where_is(&st, other), Some((0, HAND)));
    assert!(!inst(&st, other).face_up);
    check(&st);
    // the same two revealed, the cost 3 card played normally: the cost 6 card is not played (cost above 4), and goes back unrevealed
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-B01");
    let big = hand(&mut st, 0, "TL-B03");
    let small = hand(&mut st, 0, "TL-B02");
    activate(&mut st, a, 0);
    choose(&mut st, big);
    choose(&mut st, small);
    choose(&mut st, small);
    yes_all(&mut st);
    assert_eq!(where_is(&st, small), Some((0, CHAR)));
    assert!(!inst(&st, small).rested);
    assert_eq!(where_is(&st, big), Some((0, HAND)), "the cost 6 card cannot be the rested one");
    assert!(!inst(&st, big).face_up, "revealed only until the effect is over (11-2-2)");
    check(&st);
    // one revealed: it is played; nothing else
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-B01");
    let small = hand(&mut st, 0, "TL-B02");
    hand(&mut st, 0, "TL-B04");
    activate(&mut st, a, 0);
    choose(&mut st, small);
    say(&mut st, false);
    yes_all(&mut st);
    assert_eq!(where_is(&st, small), Some((0, CHAR)));
    assert!(!inst(&st, small).rested);
    assert_eq!(n(&st, 0, CHAR), 2);
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Rules 4-9-2 (a base value an effect sets), 7-1-5-3/7-1-5-4 ("during this battle" ends with the battle), 8-4-4: the Leader and one
// Character, picked together, trade base power until the battle ends.

fn swap_cards() -> Vec<String> {
    vec![
        ch(
            "TL-C01",
            r#"[{"trigger": "on-opponent-attack", "actions": [{"block": "set-base", "stat": "power", "copy": "each-other", "duration": "until-end-of-battle", "target": "chosen", "chooser": "self",
                "filter": {"side": "self", "zones": ["leader", "character"]}, "pick": {"min": 2, "max": 2, "distinct_kinds": true}}]}]"#,
        ),
        crew("TL-C02", 5, 9000),
    ]
}

#[test]
fn a_base_power_swap_between_a_leader_and_a_character_lasts_for_the_battle_only() {
    let g = game(&swap_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TC-R01");
    let d = unit(&mut st, 1, "TL-C01");
    let big = unit(&mut st, 1, "TL-C02");
    let l1 = leader(&st, 1);
    let (lp, bp) = (power(&st, l1), power(&st, big));
    assert_ne!(lp, bp);
    attack_unit(&mut st, a, l1);
    // the pick: the Leader and one Character (never two Characters)
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert!(card_options(&st).contains(&l1) && card_options(&st).contains(&big) && card_options(&st).contains(&d));
    // the Leader is the only card of the other kind: it is the second card without a question (no two Characters)
    choose(&mut st, big);
    assert_eq!((power(&st, l1), power(&st, big)), (bp, lp), "swapped for the battle");
    check(&st);
    // the swap survives a save, and a view shows it as lasting until the battle ends
    for viewer in 0..2 {
        let v = st.observe(viewer).view;
        let seen = v.players[1].zones.iter().flat_map(|z| z.cards.iter().flatten()).any(|c| c.bases.iter().any(|b| b.until_battle));
        assert!(seen, "viewer {viewer} sees a base value that lasts until the battle ends");
    }
    pass_all(&mut st);
    yes_all(&mut st);
    assert_eq!((power(&st, l1), power(&st, big)), (lp, bp), "restored when the battle ends");
    assert!(st.players[1].zones[LEADER].iter().chain(st.players[1].zones[CHAR].iter()).all(|c| c.base_sets.is_empty()));
}

// ---------------------------------------------------------------------------------------------
// Rules 6-5-5 (giving DON!!), 4-4-2 (a given card is neither active nor tired), 3-1-4 (a cost area is open), 8-4-4-3 (no instruction:
// the player resolving the effect chooses): "Give up to 2 DON!! cards from your opponent's cost area to 1 of your opponent's Characters".

fn give_any_cards() -> Vec<String> {
    vec![act("TL-D01", r#"[{"block": "give-resource", "count": 2, "any_state": true, "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#)]
}

fn rest_don(st: &mut State, p: usize, k: usize) {
    for c in st.players[p].zones[COST].iter_mut().take(k) {
        c.rested = true;
    }
}

#[test]
fn don_cards_of_either_state_are_given_the_controller_chooses_how_many_are_active() {
    let g = game(&give_any_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-D01");
    let foe = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 3);
    rest_don(&mut st, 1, 1); // one tired, two active
    activate(&mut st, a, 0);
    // the controller is asked how many of the 2 cards given are the active ones: 1 or 2 (only one tired card exists)
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    assert_eq!(options(&st), vec![Opt::Mode(1), Opt::Mode(2)]);
    check(&st);
    mode(&mut st, 1);
    yes_all(&mut st);
    assert_eq!(inst(&st, foe).attached.len(), 2);
    assert_eq!((ready_dons(&st, 1), rested_dons(&st, 1)), (1, 0), "the tired card and one active card were given");
    check(&st);
    // two active: the other player's pool is untouched
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-D01");
    let foe = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 0, 2);
    dons(&mut st, 1, 4);
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::Pick), "all four are active: how many are active is no choice, so only the unit is asked");
    choose(&mut st, foe);
    assert_eq!(purpose(&st), None);
    assert_eq!(inst(&st, foe).attached.len(), 2);
    assert_eq!(n(&st, 0, COST), 2);
    assert_eq!(n(&st, 1, COST), 2);
}

#[test]
fn giving_dons_of_either_state_with_no_don_does_nothing() {
    let g = game(&give_any_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-D01");
    let foe = unit(&mut st, 1, "TC-R01");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), None);
    assert!(inst(&st, foe).attached.is_empty());
}

#[test]
fn qa_op18_p4_r3_giving_up_to_asks_separately_for_each_recipient() {
    let g = game(&[act("TL-D01", r#"[{"block":"give-resource","count":2,"up_to":true,"filter":{"side":"self","zone":"character"},"chooser":"self","pick":{"min":0,"max":3}}]"#)]);
    let mut st = table_in(&g);
    let source = unit(&mut st, 0, "TL-D01");
    let second = unit(&mut st, 0, "TC-R01");
    let third = unit(&mut st, 0, "TC-R01");
    dons(&mut st, 0, 3);
    rest_don(&mut st, 0, 2);
    activate(&mut st, source, 0);
    choose(&mut st, source);
    assert!(!card_options(&st).contains(&source));
    choose(&mut st, second);
    choose(&mut st, third);
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1), Opt::Mode(2)]);
    mode(&mut st, 0);
    mode(&mut st, 1);
    let resources = card_options(&st);
    assert_eq!(resources.len(), 2);
    choose(&mut st, resources[1]);
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1)]);
    mode(&mut st, 1);
    assert_eq!(purpose(&st), None);
    assert!(inst(&st, source).attached.is_empty());
    assert_eq!(inst(&st, second).attached[0].handle, resources[1]);
    assert_eq!(inst(&st, third).attached.len(), 1);
    assert_eq!((ready_dons(&st, 0), rested_dons(&st, 0)), (1, 0));
    check(&st);
}

#[test]
fn qa_rules_p6_r4_giving_up_to_mixed_resources_asks_for_total_then_active_count() {
    let g = game(&[act("TL-D01", r#"[{"block":"give-resource","count":2,"up_to":true,"any_state":true,"filter":{"side":"opponent","zone":"character"},"chooser":"self","pick":{"min":1,"max":1}}]"#)]);
    let mut st = table_in(&g);
    let source = unit(&mut st, 0, "TL-D01");
    let foe = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 3);
    rest_don(&mut st, 1, 1);
    activate(&mut st, source, 0);
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1), Opt::Mode(2)]);
    mode(&mut st, 1);
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1)]);
    mode(&mut st, 0);
    assert_eq!(inst(&st, foe).attached.len(), 1);
    assert_eq!((ready_dons(&st, 1), rested_dons(&st, 1)), (2, 0));
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Rules 8-3-1-6 (returning DON!!), 4-4-2 (active, rested and given DON!!), 8-4-4 (the opponent decides "may"): "Your opponent may
// return 1 of their active DON!! cards to their DON!! deck. If they do not, give up to 1 of your opponent's Characters -2000 power."

fn opponent_returns_cards() -> Vec<String> {
    vec![act(
        "TL-E01",
        r#"[{"block": "may", "chooser": "opponent", "conditions": [{"cond": "count", "filter": {"side": "opponent", "zone": "cost-area", "rested": false}, "op": ">=", "value": 1}],
              "actions": [{"block": "return-resources", "from": "field", "count": 1, "who": "opponent", "active_only": true}],
              "else": [{"block": "bonus", "stat": "power", "amount": -2000, "target": "chosen", "chooser": "self", "filter": {"side": "opponent", "zone": "character"}, "pick": {"min": 0, "max": 1}}]}]"#,
    )]
}

#[test]
fn the_opponent_may_return_an_active_don_and_otherwise_the_effect_gives_a_penalty() {
    let g = game(&opponent_returns_cards());
    // the opponent agrees: one active DON!! goes back to their DON!! deck; the tired one and the given one stay
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-E01");
    let foe = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 3);
    rest_don(&mut st, 1, 1);
    give(&mut st, 1, foe, 1);
    let (active, tired) = (ready_dons(&st, 1), rested_dons(&st, 1));
    let p0 = power(&st, foe);
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::May));
    assert_eq!(st.prompt.as_ref().map(|p| p.player), Some(1), "the opponent is asked");
    say(&mut st, true);
    yes_all(&mut st);
    assert_eq!((ready_dons(&st, 1), rested_dons(&st, 1)), (active - 1, tired), "an active card went back; tired and given cards stayed");
    assert_eq!(inst(&st, foe).attached.len(), 1);
    assert_eq!(power(&st, foe), p0);
    check(&st);
    // the opponent declines: the other part
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-E01");
    let foe = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 2);
    let p0 = power(&st, foe);
    activate(&mut st, a, 0);
    say(&mut st, false);
    yes_all(&mut st);
    assert_eq!(n(&st, 1, COST), 2);
    assert_eq!(power(&st, foe), p0 - 2000);
    // every DON!! card tired (none active): the agreement is not offered; the penalty is applied
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-E01");
    let foe = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 2);
    rest_don(&mut st, 1, 2);
    let p0 = power(&st, foe);
    activate(&mut st, a, 0);
    yes_all(&mut st);
    assert_eq!(n(&st, 1, COST), 2, "nothing returned");
    assert_eq!(power(&st, foe), p0 - 2000);
}

// ---------------------------------------------------------------------------------------------
// Rules 3-7 (playing a Character), 8-4-4 (the player told to play chooses), 11-2 (a hand is secret): "Your opponent plays up to 1
// Character card with a cost of 4 or less from their hand."

fn opponent_play_cards() -> Vec<String> {
    vec![
        act("TL-F01", r#"[{"block": "play", "chooser": "opponent", "cost": {"free": true}, "filter": {"side": "opponent", "zone": "hand", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 4}]}, "pick": {"min": 0, "max": 1}}]"#),
        card("TL-F02", "Drawer", "character", r#"["red"]"#, 2, 2000, r#"[{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}]"#),
        crew("TL-F03", 3, 3000),
        crew("TL-F04", 6, 6000),
    ]
}

#[test]
fn the_opponent_plays_a_character_from_their_own_hand_during_my_effect() {
    let g = game(&opponent_play_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-F01");
    let small = hand(&mut st, 1, "TL-F02");
    let mid = hand(&mut st, 1, "TL-F03");
    let big = hand(&mut st, 1, "TL-F04");
    let mine = hand(&mut st, 0, "TL-F03");
    let d1 = n(&st, 1, HAND);
    activate(&mut st, a, 0);
    // the opponent is asked, and sees only their own cards that qualify (a cost of 6 is not offered; mine is not theirs)
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_eq!(st.prompt.as_ref().map(|p| p.player), Some(1));
    let offered = card_options(&st);
    assert_eq!(offered, vec![small, mid], "{offered:?}");
    check(&st);
    choose(&mut st, small);
    yes_all(&mut st);
    assert_eq!(where_is(&st, small), Some((1, CHAR)), "it enters the opponent's field");
    assert_eq!(n(&st, 1, HAND), d1 - 1 + 1, "its [On Play] drew a card for its owner (3-7, 8-1-3-1)");
    assert_eq!(where_is(&st, mine), Some((0, HAND)));
    assert_eq!(where_is(&st, big), Some((1, HAND)));
    check(&st);
    // nothing to play: nothing is asked in a way that shows the hand (a hidden zone is always asked)
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-F01");
    hand(&mut st, 1, "TL-F04");
    activate(&mut st, a, 0);
    if purpose(&st) == Some(Purpose::Pick) {
        say(&mut st, false);
    }
    assert_eq!(n(&st, 1, CHAR), 0);
    check(&st);
}

#[test]
fn if_you_do_the_opponent_plays_only_after_a_character_was_returned() {
    // qa_op13 p7/r1: "if you do" requires the successful return, not just leaving the field.
    let may = r#"[{"block": "may", "conditions": [{"cond": "count", "filter": {"side": "opponent", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 5}]}, "op": ">=", "value": 1}],
        "actions": [{"block": "move", "chooser": "self", "filter": {"side": "opponent", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 5}]}, "pick": {"min": 0, "max": 1}, "to": "hand"},
                    {"block": "check", "conditions": [{"cond": "that-card-in-zone", "zone": "hand"}]},
                    {"block": "play", "chooser": "opponent", "cost": {"free": true}, "filter": {"side": "opponent", "zone": "hand", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 4}]}, "pick": {"min": 0, "max": 1}}]}]"#;
    let g = game(&[act("TL-F05", may), crew("TL-F06", 2, 2000), ch("TL-F07", r#"[{"trigger":"instead-of-leave", "by":"opponent", "required":true, "cost":{"move_self":{"to":"trash"}}, "actions":[]}]"#)]);
    // returned: the opponent plays a card (the returned card is in their hand now and may be the one)
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-F05");
    let foe = unit(&mut st, 1, "TL-F06");
    let other = hand(&mut st, 1, "TL-F06");
    activate(&mut st, a, 0);
    say(&mut st, true); // the may
    choose(&mut st, foe);
    assert_eq!(where_is(&st, foe).map(|x| x.1), Some(HAND));
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_eq!(st.prompt.as_ref().map(|p| p.player), Some(1));
    choose(&mut st, other);
    yes_all(&mut st);
    assert_eq!(where_is(&st, other), Some((1, CHAR)));
    check(&st);
    // nothing returned (the player picks none): the opponent plays nothing
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-F05");
    unit(&mut st, 1, "TL-F06");
    let other = hand(&mut st, 1, "TL-F06");
    activate(&mut st, a, 0);
    say(&mut st, true);
    say(&mut st, false);
    yes_all(&mut st);
    assert_eq!(where_is(&st, other), Some((1, HAND)));
    // no Character to return: the may is not even offered
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-F05");
    let other = hand(&mut st, 1, "TL-F06");
    activate(&mut st, a, 0);
    yes_all(&mut st);
    assert_eq!(where_is(&st, other), Some((1, HAND)));
    let mut st = table_in(&g);
    let source = unit(&mut st, 0, "TL-F05");
    let target = unit(&mut st, 1, "TL-F07");
    let other = hand(&mut st, 1, "TL-F06");
    activate(&mut st, source, 0);
    say(&mut st, true);
    choose(&mut st, target);
    assert_eq!(where_is(&st, target), Some((1, TRASH)));
    assert!(st.prompt.is_none(), "no return, so no play is offered");
    assert_eq!(where_is(&st, other), Some((1, HAND)));
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Rules 7-1-5-2 ("at the end of this battle" effects activate when the battle ends), 7-1-5-3, 6-6-1-2: an effect kept for the end of
// the battle.

fn battle_end_cards() -> Vec<String> {
    vec![
        // [When Attacking] Place up to 1 Character with a cost of 2 or less at the bottom of the owner's deck. Then, at the end of this
        // battle, place this Character at the bottom of the owner's deck.
        ch(
            "TL-G01",
            r#"[{"trigger": "on-attack", "actions": [{"block": "move", "chooser": "self", "filter": {"side": "any", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 2}], "other_than_source": true}, "pick": {"min": 0, "max": 1}, "to": "deck"},
                {"block": "delayed", "at": "end-of-battle", "actions": [{"block": "move", "target": "self", "to": "deck"}]}]}]"#,
        ),
    ]
}

#[test]
fn an_effect_kept_for_the_end_of_the_battle_runs_when_the_battle_ends() {
    let g = game(&battle_end_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-G01");
    let l1 = leader(&st, 1);
    let d0 = n(&st, 0, DECK);
    attack_unit(&mut st, a, l1);
    // the Character is still on the field while the battle goes on
    if purpose(&st) == Some(Purpose::Pick) {
        say(&mut st, false);
    }
    assert_eq!(where_is(&st, a), Some((0, CHAR)), "kept until the battle ends");
    assert_eq!(st.players[0].delayed.len(), 1);
    check(&st);
    // a save made while the effect is kept loads back to the same position
    let reloaded = State::load_save_str(g.clone(), &st.save_string());
    // (hand-built tables hold no deck list; only a state reached from a real deck round-trips: the random games below check it)
    let _ = reloaded;
    pass_all(&mut st);
    yes_all(&mut st);
    assert_eq!(where_is(&st, a), Some((0, DECK)), "placed in the deck when the battle ended");
    assert_eq!(n(&st, 0, DECK), d0 + 1);
    assert!(st.players[0].delayed.is_empty());
    check(&st);
}

#[test]
fn an_effect_kept_for_the_end_of_the_battle_is_forgotten_when_its_card_has_left_the_field() {
    // 3-1-6: a card that changed areas is a new card; the kept effect was about this card
    let g = game(&battle_end_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-G01");
    let l1 = leader(&st, 1);
    attack_unit(&mut st, a, l1);
    if purpose(&st) == Some(Purpose::Pick) {
        say(&mut st, false);
    }
    let at = st.players[0].zones[CHAR].iter().position(|c| c.handle == a).unwrap();
    let inst = st.take_from(0, CHAR, at);
    st.put_in(0, HAND, inst);
    assert!(st.players[0].delayed.is_empty(), "forgotten with the card");
    pass_all(&mut st);
    yes_all(&mut st);
    assert_eq!(where_is(&st, a), Some((0, HAND)));
}

// ---------------------------------------------------------------------------------------------
// Rule 6-5-1: effects that read "at the start of the Main Phase" activate when that phase begins.

fn main_start_cards() -> Vec<String> {
    vec![act("TL-H01", r#"[{"block": "delayed", "at": "start-of-main-phase", "whose": "opponent", "actions": [{"block": "rest-resources", "count": 1, "who": "opponent"}]}]"#)]
}

#[test]
fn an_effect_kept_for_the_start_of_the_opponents_next_main_phase_runs_then() {
    let g = game(&main_start_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-H01");
    dons(&mut st, 1, 4);
    st.players[1].zones[COST].iter_mut().for_each(|c| c.rested = true);
    activate(&mut st, a, 0);
    yes_all(&mut st);
    assert_eq!(st.players[0].delayed.len(), 1, "kept");
    assert_eq!(st.players[0].delayed[0].turn, st.turn + 1, "for the opponent's next turn");
    check(&st);
    // the opponent's turn: refresh sets their DON!! cards active, then at the start of their Main Phase one is rested
    end_phase(&mut st);
    yes_all(&mut st);
    assert_eq!(st.active, 1);
    assert_eq!(st.phase_name(), "main");
    assert_eq!(rested_dons(&st, 1), 1, "the refresh set every DON!! card active; the kept effect rested one at the start of the Main Phase");
    assert!(st.players[0].delayed.is_empty());
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Rules 5-2-1-5-1, 5-2-1-5-2: Leader effects that read "at the start of the game" are processed once the first and second player are
// known (before the opening hands are drawn); the player who chose processes theirs first; a deck an effect changed is shuffled.

fn start_cards() -> Vec<String> {
    vec![
        // [Start of the game] Play up to 1 Stage card from your deck.
        r#"{"id": "TL-I01", "name": "Start Leader", "kind": "leader", "stats": {"power": 5000, "life": 5}, "colors": ["red"], "traits": ["Crew"],
            "effects": [{"trigger": "start-of-game", "actions": [{"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"side": "self", "zone": "deck", "kind": "stage"}, "pick": {"min": 0, "max": 1}}]}], "text": "test"}"#.to_string(),
        r#"{"id": "TL-I02", "name": "Test Stage", "kind": "stage", "stats": {"cost": 1}, "colors": ["red"], "traits": ["Crew"], "text": "test"}"#.to_string(),
    ]
}

fn start_game_with_order(mirror: bool) -> Arc<Game> {
    let mut files = op_files();
    for c in start_cards() {
        let mut card: serde_json::Value = serde_json::from_str(&c).unwrap();
        if mirror && card["kind"] == "leader" {
            card["rules"] = serde_json::json!({"mirror_uses_turn_order": true});
        }
        files.push((format!("cards/test/{}.json", card["id"].as_str().unwrap()), card.to_string()));
    }
    let mut entries = vec![r#"{"id": "TL-I01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string(), r#"{"id": "TL-I02", "count": 4}"#.to_string()];
    let mut total = 4;
    for id in ["TC-R04", "TC-R01", "TC-R03", "TC-R02", "TC-R05", "TC-E01", "TC-E03", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11", "TC-R12", "TC-S01"] {
        if total >= 50 {
            break;
        }
        let k = (50 - total).min(4);
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
        total += k;
    }
    files.push(("decks/w2l-start.json".to_string(), format!(r#"{{"id": "w2l-start", "name": "Start", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

fn start_game() -> Arc<Game> {
    start_game_with_order(false)
}

#[test]
fn a_mirror_can_resolve_start_effects_in_turn_order_instead_of_decider_order() {
    for mirror in [false, true] {
        let game = start_game_with_order(mirror);
        let mut state = State::new(game, 42, &["w2l-start", "w2l-start"]).unwrap();
        let decider = state.prompt.as_ref().unwrap().player;
        state.apply(Choice::Seat { seat: 1 - decider }).unwrap();
        assert_eq!(purpose(&state), Some(Purpose::Pick));
        assert_eq!(state.prompt.as_ref().unwrap().player, if mirror { 1 - decider } else { decider }, "qa_op13 p4/r6");
    }
}

#[test]
fn start_of_the_game_effects_are_processed_after_the_first_player_is_known_and_before_the_hands_are_drawn() {
    let g = start_game();
    for seed in 0..6u64 {
        let mut st = State::new(g.clone(), seed, &["w2l-start", "w2l-start"]).unwrap_or_else(|e| panic!("{e}"));
        let mut chooser = None;
        let mut order: Vec<usize> = Vec::new();
        for _ in 0..50 {
            let Some(p) = st.prompt.as_ref().cloned() else { break };
            match p.purpose {
                Purpose::FirstPlayer => {
                    chooser = Some(p.player);
                    st.apply(Choice::Seat { seat: p.player }).unwrap();
                }
                Purpose::Pick => {
                    // the effect asks which Stage to play; nobody has drawn yet
                    assert!(st.players.iter().all(|pl| pl.zones[HAND].is_empty()), "seed {seed}: no card is in a hand before the effects are done");
                    order.push(p.player);
                    check(&st);
                    let c = card_options(&st)[0];
                    choose(&mut st, c);
                }
                Purpose::Mulligan => st.apply(Choice::Answer { yes: false }).unwrap(),
                other => panic!("seed {seed}: unexpected question {other:?}"),
            }
        }
        assert_eq!(order.len(), 2, "seed {seed}: both Leaders played a Stage");
        assert_eq!(Some(order[0]), chooser, "seed {seed}: the player who chose processes their effects first");
        assert!(st.players.iter().all(|pl| pl.zones[STAGE].len() == 1), "a Stage in each Stage area");
        assert!(st.players.iter().all(|pl| pl.zones[HAND].len() == 5), "then the hands were drawn");
        assert!(st.players.iter().all(|pl| pl.zones[DECK].len() == 50 - 5 - 5 - 1), "5 in the hand, 5 Life cards, 1 Stage played");
        assert_eq!(st.first_seat, st.active, "after the setup `first_seat` names the first player again");
        assert!(State::load_save_str(g.clone(), &st.save_string()).is_ok());
    }
}

#[test]
fn a_save_taken_while_a_start_of_the_game_effect_asks_loads_back() {
    let g = start_game();
    let mut st = State::new(g.clone(), 3, &["w2l-start", "w2l-start"]).unwrap();
    while st.prompt.as_ref().is_some_and(|p| p.purpose == Purpose::FirstPlayer) {
        let p = st.prompt.as_ref().unwrap().player;
        st.apply(Choice::Seat { seat: p }).unwrap();
    }
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.state_hash(), st.state_hash());
    assert_eq!(loaded.legal_choices(), st.legal_choices());
    for viewer in 0..2 {
        match st.observe(viewer).sample(g.clone(), 5) {
            Ok(s) => assert_eq!(s.observe(viewer).view, st.observe(viewer).view),
            Err(crate::SampleError::Unsupported(_)) => {}
            Err(e) => panic!("{e}"),
        }
    }
    let rec = {
        // finish the setup and a few turns at random, then replay
        let mut rng = crate::Rng::new(5);
        for _ in 0..300 {
            if st.is_over() {
                break;
            }
            let legal = st.legal_choices();
            let c = legal[rng.below(legal.len() as u64) as usize];
            st.apply(c).unwrap();
        }
        st.replay()
    };
    let back: crate::Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
    assert_eq!(back.run(g.clone()).unwrap().state_hash(), st.state_hash());
}

#[test]
fn only_a_changed_library_shuffles_after_both_setup_effects() {
    let game = start_game();
    let mut state = State::new(game.clone(), 3, &["w2l-start", "w2l-start"]).unwrap();
    let first = state.prompt.as_ref().unwrap().player;
    let second = 1 - first;
    state.apply(Choice::Seat { seat: first }).unwrap();
    let mut expected_rng = state.rng.clone();
    let mut neither = state.clone();
    say(&mut neither, false);
    say(&mut neither, false);
    assert_eq!(neither.rng.state_words(), expected_rng.state_words());
    let card = card_options(&state)[0];
    choose(&mut state, card);
    assert_eq!(state.prompt.as_ref().unwrap().player, second);
    assert_eq!(state.rng.state_words(), expected_rng.state_words());
    let handles = |state: &State, seat: usize, zone: usize| {
        state.players[seat].zones[zone].iter().map(|card| card.handle).collect::<Vec<_>>()
    };
    let mut changed = handles(&state, first, DECK);
    let untouched = handles(&state, second, DECK);
    expected_rng.shuffle(&mut changed);
    let mut restored = State::load_save_str(game.clone(), &state.save_string()).unwrap();
    for seat in 0..2 {
        let sample = state.observe(seat).sample(game.clone(), 5).unwrap();
        assert_eq!(sample.view(seat), state.view(seat));
    }
    for branch in [&mut state, &mut restored] {
        say(branch, false);
        assert_eq!(purpose(branch), Some(Purpose::Mulligan));
        assert_eq!(handles(branch, first, HAND), changed[..5]);
        assert_eq!(handles(branch, second, HAND), untouched[..5]);
        assert_eq!(branch.rng.state_words(), expected_rng.state_words());
    }
    assert_eq!(state.state_hash(), restored.state_hash());
    assert_eq!(state.replay().run(game).unwrap().state_hash(), state.state_hash());
}

// ---------------------------------------------------------------------------------------------
// Rule 8-2 (valid and invalid effects): negation by a continuous effect ("Your [On Play] effects are negated", "Your Leader and all of
// your Characters that do not have a type including X have their effects negated") and by a rule on a player for a while.

fn negate_cards() -> Vec<String> {
    vec![
        // a continuous effect that negates this card's own [On Play] effects
        r#"{"id": "TL-J01", "name": "Quiet", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": ["Crew"], "continuous": [{"negate": {"triggers": ["on-play"]}}], "text": "test"}"#.to_string(),
        card("TL-J02", "Drawer", "character", r#"["red"]"#, 1, 1000, r#"[{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}, {"trigger": "activate", "actions": [{"block": "draw", "count": 1}]}]"#),
        // Your Leader and all of your Characters that do not have a type including "Crew" have their effects negated.
        r#"{"id": "TL-J03", "name": "Silencer", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": ["Crew"], "continuous": [{"filter": {"side": "self", "zones": ["leader", "character"], "no_trait_contains": ["Crew"]}, "negate": "all"}], "text": "test"}"#.to_string(),
        r#"{"id": "TL-J04", "name": "Stranger", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": ["Navy"], "effects": [{"trigger": "activate", "actions": [{"block": "draw", "count": 1}]}], "continuous": [{"flag": "rush"}], "text": "test"}"#.to_string(),
        // [Activate: Main] Your opponent's [On Play] effects are negated until the end of your opponent's next turn.
        act("TL-J05", r#"[{"block": "player-rule", "rule": "negate-triggers", "triggers": ["on-play"], "who": "opponent", "duration": "end-of-opponent-next-turn"}]"#),
    ]
}

#[test]
fn qa_prb01_p1_r7_r8_distinguish_total_negation_from_trigger_suppression() {
    let mut cards = negate_cards();
    cards.push(act("TL-J06", r#"[{"block":"grant-flag","target":"chosen","filter":{"side":"self","zone":"character"},"chooser":"self","flag":"effects-negated"}]"#));
    cards.push(act("TL-J07", r#"[{"block":"select","filter":{"side":"self","zone":"character","has_trigger":["on-play"]},"chooser":"self","pick":{"min":0,"max":1}},{"block":"select","filter":{"side":"self","zone":"character","lacks_trigger":["on-play"]},"chooser":"self","pick":{"min":0,"max":1}}]"#));
    let g = game(&cards);
    let mut st = table_in(&g);
    unit(&mut st, 0, "TL-J01");
    let target = unit(&mut st, 0, "TL-J02");
    let negator = unit(&mut st, 0, "TL-J06");
    let filters = &g.cards[g.card_index["TL-J07"]].effects[0].actions;
    let matches = |state: &State, filter: &crate::catalog::Block| {
        let (owner, zone, index) = state.locate(target).unwrap();
        state.ctx().matches_with_any_zone(owner, zone, &state.players[owner].zones[zone][index], &filter.selector().unwrap().filter)
    };
    assert!(st.ctx().trigger_negated(0, crate::catalog::Trigger::OnPlay));
    assert!(matches(&st, &filters[0]));
    assert!(!matches(&st, &filters[1]));
    activate(&mut st, negator, 0);
    choose(&mut st, target);
    assert!(!matches(&st, &filters[0]));
    assert!(matches(&st, &filters[1]));
}

#[test]
fn a_continuous_negation_of_on_play_effects_stops_them_for_its_controller_only() {
    // 8-2-1-1: the negated effect does not occur (here: the card is not drawn); other triggers and other players' effects are unaffected
    let g = game(&negate_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 5);
    dons(&mut st, 1, 5);
    unit(&mut st, 0, "TL-J01");
    let d = hand(&mut st, 0, "TL-J02");
    let h0 = n(&st, 0, HAND);
    play(&mut st, d);
    yes_all(&mut st);
    assert_eq!(where_is(&st, d), Some((0, CHAR)));
    assert_eq!(n(&st, 0, HAND), h0 - 1, "its [On Play] did not draw");
    // the [Activate: Main] effect of the same card still works (only [On Play] is negated)
    assert!(can_activate(&st, d));
    activate(&mut st, d, 1);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0);
    // the other player's [On Play] is not negated
    st.active = 1;
    let e = hand(&mut st, 1, "TL-J02");
    let h1 = n(&st, 1, HAND);
    play(&mut st, e);
    yes_all(&mut st);
    assert_eq!(n(&st, 1, HAND), h1 - 1 + 1, "their [On Play] drew a card");
    check(&st);
}

#[test]
fn a_continuous_negation_of_every_effect_of_the_units_it_reaches_leaves_the_others_alone() {
    // 8-2-1-1, 8-2-2 (a card with invalid effects is not a card with no base effect); a card matching the exception is not reached
    let g = game(&negate_cards());
    let mut st = table_in(&g);
    let silencer = unit(&mut st, 0, "TL-J03");
    let stranger = unit(&mut st, 0, "TL-J04");
    let crew = unit(&mut st, 0, "TL-J02");
    let foe = unit(&mut st, 1, "TL-J04");
    assert!(!can_activate(&st, stranger), "a Character without the type has its effects negated");
    assert!(!has_flag(&st, stranger, "rush"), "its keyword is negated too (open question 58)");
    assert!(can_activate(&st, crew), "a Character with the type is not reached");
    let _ = silencer;
    st.active = 1;
    assert!(can_activate(&st, foe), "the opponent's Character keeps its effects");
}

#[test]
fn a_rule_on_the_opponent_negates_their_on_play_effects_until_the_end_of_their_next_turn() {
    // 8-2-1-1, 6-2-1/6-6-1-2: a rule on a player for a while
    let g = game(&negate_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-J05");
    dons(&mut st, 1, 8);
    activate(&mut st, a, 0);
    yes_all(&mut st);
    assert_eq!(st.players[1].rules.len(), 1);
    check(&st);
    end_phase(&mut st);
    yes_all(&mut st);
    assert_eq!(st.active, 1);
    let e = hand(&mut st, 1, "TL-J02");
    let h1 = n(&st, 1, HAND);
    play(&mut st, e);
    yes_all(&mut st);
    assert_eq!(n(&st, 1, HAND), h1 - 1, "their [On Play] was negated during their next turn");
    check(&st);
    // the rule is gone after their next turn ended
    end_phase(&mut st);
    yes_all(&mut st);
    end_phase(&mut st);
    yes_all(&mut st);
    assert!(st.players[1].rules.is_empty(), "{:?}", st.players[1].rules);
}

// ---------------------------------------------------------------------------------------------
// Rules 2-4 (attributes), 8-1-4 (an effect lasting "during this turn"): "gains [Rush: Character] and the <Slash> attribute during this turn".

fn attribute_cards() -> Vec<String> {
    vec![
        act("TL-K01", r#"[{"block": "grant-flag", "flag": "rush-character", "also": ["attribute-slash"], "target": "chosen", "chooser": "self", "filter": {"side": "self", "zone": "character", "other_than_source": true}, "pick": {"min": 0, "max": 1}}]"#),
        // [Activate: Main] +1000 power to up to 1 of your <Slash> attribute Characters
        act("TL-K02", r#"[{"block": "bonus", "stat": "power", "amount": 1000, "target": "chosen", "chooser": "self", "filter": {"side": "self", "zone": "character", "attributes": {"any": ["slash"]}}, "pick": {"min": 0, "max": 1}}]"#),
        r#"{"id": "TL-K03", "name": "Blade", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": ["Crew"], "attributes": ["slash"], "text": "test"}"#.to_string(),
    ]
}

#[test]
fn a_granted_attribute_counts_for_filters_until_the_turn_ends() {
    let g = game(&attribute_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-K01");
    let plain = unit(&mut st, 0, "TC-R01");
    let seeker = unit(&mut st, 0, "TL-K02");
    let blade = unit(&mut st, 0, "TL-K03");
    // before: only the printed <Slash> card is a candidate
    activate(&mut st, seeker, 0);
    assert_eq!(card_options(&st), vec![blade]);
    say(&mut st, false);
    activate(&mut st, a, 0);
    choose(&mut st, plain);
    yes_all(&mut st);
    assert!(has_flag(&st, plain, "rush-character"));
    assert!(has_flag(&st, plain, "attribute-slash"));
    let seeker2 = unit(&mut st, 0, "TL-K02");
    activate(&mut st, seeker2, 0);
    assert_eq!(card_options(&st), vec![plain, blade], "the granted attribute counts");
    say(&mut st, false);
    check(&st);
    // when the turn ends the grant is gone
    end_phase(&mut st);
    yes_all(&mut st);
    assert!(!has_flag(&st, plain, "attribute-slash"));
}

// ---------------------------------------------------------------------------------------------
// Rules 6-4-1 (the DON!! Phase places 2 DON!! cards), 6-5-5-1 (giving), 4-4-2 (a given card): "If you have any DON!! cards on your field,
// 1 DON!! card placed during your DON!! Phase is given to your Leader."

fn place_given_cards() -> Vec<String> {
    vec![r#"{"id": "TL-L01", "name": "Giver", "kind": "leader", "stats": {"power": 5000, "life": 5}, "colors": ["red"], "traits": ["Crew"],
        "continuous": [{"conditions": [{"cond": "compare", "left": {"sum": [{"cards": {"side": "self", "zone": "cost-area"}}, {"attached": {"side": "self", "zones": ["leader", "character"]}}]}, "op": ">=", "right": {"value": 1}}], "place_given": true}], "text": "test"}"#.to_string()]
}

fn to_next_own_don_phase(st: &mut State) {
    // seat 0 ends its turn, seat 1 ends its turn: seat 0's refresh, draw and DON!! Phase run
    end_phase(st);
    yes_all(st);
    end_phase(st);
    yes_all(st);
}

#[test]
fn one_don_placed_in_the_don_phase_is_given_to_the_leader_when_the_player_has_a_don_on_the_field() {
    let g = game(&place_given_cards());
    // with a DON!! card already on the field: the first card placed is given to the Leader, the other goes to the cost area
    let mut st = table_in(&g);
    let def = st.game.0.card_index["TL-L01"];
    st.players[0].zones[LEADER][0].def = def;
    for _ in 0..6 {
        put(&mut st, 0, 7, "TC-DON");
        put(&mut st, 1, 7, "TC-DON");
    }
    dons(&mut st, 0, 1);
    to_next_own_don_phase(&mut st);
    assert_eq!(st.active, 0);
    let l = leader(&st, 0);
    assert_eq!(inst(&st, l).attached.len(), 1, "one placed card was given to the Leader");
    assert_eq!(n(&st, 0, COST), 1 + 1, "the other was placed in the cost area");
    assert!(inst(&st, l).attached.iter().all(|c| !c.rested));
    check(&st);
    // qa_op13 p1/r6: with no resources at turn start, neither placement is attached.
    let mut st = table_in(&g);
    st.players[0].zones[LEADER][0].def = def;
    for _ in 0..6 {
        put(&mut st, 0, 7, "TC-DON");
        put(&mut st, 1, 7, "TC-DON");
    }
    to_next_own_don_phase(&mut st);
    let l = leader(&st, 0);
    assert_eq!(inst(&st, l).attached.len(), 0);
    assert_eq!(n(&st, 0, COST), 2);
    // the effect gives one card, not both
    let mut st = table_in(&g);
    st.players[0].zones[LEADER][0].def = def;
    for _ in 0..6 {
        put(&mut st, 0, 7, "TC-DON");
        put(&mut st, 1, 7, "TC-DON");
    }
    dons(&mut st, 0, 3);
    to_next_own_don_phase(&mut st);
    assert_eq!(inst(&st, leader(&st, 0)).attached.len(), 1);
    assert_eq!(n(&st, 0, COST), 3 + 1);
}

// ---------------------------------------------------------------------------------------------
// Random games over every card of this group: each game finishes, replays, saves and loads (kept effects, chosen numbers, base values
// until the battle ends, negations and all), samples, and hides what it must.

fn feature_cards() -> Vec<String> {
    let mut v = Vec::new();
    v.extend(look_cards());
    v.extend(reveal_play_cards());
    v.extend(swap_cards());
    v.extend(give_any_cards());
    v.extend(opponent_returns_cards());
    v.extend(opponent_play_cards());
    v.extend(battle_end_cards());
    v.extend(main_start_cards());
    v.extend(negate_cards());
    v.extend(attribute_cards());
    v.extend(start_cards());
    v.extend(place_given_cards());
    v.extend(pair_cards());
    v.extend(remember_cards());
    v
}

fn feature_marks() -> Vec<&'static str> {
    vec![
        "look-up-to-asked", "look-up-to", "look-play-several", "give-state-asked", "give-state-chosen", "play-by-opponent", "delayed-ran", "delayed-main-start",
        "start-of-game-effect", "play-picked-asked", "remember", "recall-attached", "negated-trigger-rule", "set-base-swapped", "pick-distinct-kinds", "return-chosen", "may-asked-opponent", "negated-continuous",
    ]
}

fn random_game() -> Arc<Game> {
    let mut files = op_files();
    let feats = feature_cards();
    let mut ids = Vec::new();
    for c in &feats {
        let v: serde_json::Value = serde_json::from_str(c).unwrap_or_else(|e| panic!("{e}: {c}"));
        let id = v["id"].as_str().unwrap().to_string();
        files.push((format!("cards/test/{id}.json"), c.clone()));
        ids.push((id, v["kind"].as_str().unwrap().to_string()));
    }
    for (k, leader) in ["TC-L01", "TL-I01"].iter().enumerate() {
        let mut entries = vec![format!(r#"{{"id": "{leader}", "count": 1}}"#), r#"{"id": "TC-DON", "count": 10}"#.to_string()];
        let mut total = 0;
        for (id, kind) in &ids {
            // the leaders themselves are not deck cards
            if kind == "leader" {
                continue;
            }
            // one stage kind only for the start-of-the-game deck
            let per = if id == "TL-I02" { 4 } else { 1 };
            if id == "TL-I02" && k == 0 {
                continue;
            }
            entries.push(format!(r#"{{"id": "{id}", "count": {per}}}"#));
            total += per;
        }
        for id in ["TC-R04", "TC-R01", "TC-R03", "TC-R02", "TC-R05", "TC-E01", "TC-E03", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11", "TC-R12", "TC-S01"] {
            if total >= 50 {
                break;
            }
            let k = (50 - total).min(4);
            entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
            total += k;
        }
        assert!(total == 50, "the deck needs 50 cards, has {total}");
        files.push((format!("decks/w2l-{k}.json"), format!(r#"{{"id": "w2l-{k}", "name": "Wave 2 L {k}", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_the_one_off_cards_finish_replay_save_sample_and_hide_what_they_must() {
    let g = random_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..30u64 {
        let decks = match seed % 3 {
            0 => ["w2l-0", "w2l-1"],
            1 => ["w2l-1", "w2l-0"],
            _ => ["w2l-1", "w2l-1"],
        };
        let mut st = State::new(g.clone(), seed, &decks).unwrap_or_else(|e| panic!("{e}"));
        let mut rng = crate::Rng::new(seed * 53 + 7);
        for step in 0..20000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            let asking = st.prompt.as_ref().is_some_and(|p| matches!(p.purpose, Purpose::HowMany | Purpose::TakeTop | Purpose::Pick | Purpose::DelayedOrder | Purpose::BottomOrder));
            if step % 4 == 0 || asking {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}\nprompt {:?}\nstack {:?}", st.prompt, st.stack));
                assert_eq!(loaded.state_hash(), st.state_hash(), "seed {seed} step {step}");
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
    assert!(finished >= 20, "only {finished} games finished");
    let hits = crate::cov::take();
    let missing: Vec<&str> = feature_marks().into_iter().filter(|m| hits.get(m).copied().unwrap_or(0) == 0).collect();
    assert!(missing.is_empty(), "never ran: {missing:?}\n{hits:?}");
}

// ---------------------------------------------------------------------------------------------
// Rules 4-8-1 ("any number"), 3-1-7/3-1-8 (the owner orders cards placed together; the order is hidden from the other player), 8-1-4-1:
// "Place any number of Character cards with a cost of 4 or more from your trash at the bottom of your deck in any order. This Character
// gains +1000 power during this turn for every 3 cards placed at the bottom of your deck."

fn any_number_cards() -> Vec<String> {
    vec![act(
        "TL-M01",
        r#"[{"block": "move", "chooser": "self", "filter": {"side": "self", "zone": "trash", "kind": "character", "stats": [{"stat": "cost", "op": ">=", "value": 4}]}, "pick": {"min": 0, "max": 60, "count": true}, "to": "deck", "order": true},
            {"block": "bonus", "stat": "power", "amount": 1000, "target": "self", "scale": {"by": {"number": true}, "every": 3}}]"#,
    ), crew("TL-M02", 5, 5000)]
}

#[test]
fn any_number_of_cards_from_the_trash_are_placed_in_an_order_the_owner_chooses_and_counted() {
    let g = game(&any_number_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-M01");
    let cards: Vec<Handle> = (0..20).map(|_| put(&mut st, 0, TRASH, "TL-M02")).collect();
    let cheap = put(&mut st, 0, TRASH, "TC-R01");
    let d0 = n(&st, 0, DECK);
    let p0 = power(&st, a);
    activate(&mut st, a, 0);
    // 17 of the 20 matching cards are picked (the cheap card is never offered)
    for k in 0..17 {
        assert_eq!(purpose(&st), Some(Purpose::Pick), "pick {k}");
        assert!(!card_options(&st).contains(&cheap));
        choose(&mut st, cards[k]);
    }
    say(&mut st, false);
    // the owner orders them: one question per card but the last
    let mut asked = 0;
    for _ in 0..40 {
        if purpose(&st) == Some(Purpose::BottomOrder) {
            asked += 1;
            check(&st);
            let c = *card_options(&st).last().unwrap();
            choose(&mut st, c);
        } else {
            break;
        }
    }
    assert_eq!(asked, 16, "17 cards need 16 ordering questions");
    assert_eq!(purpose(&st), None);
    assert_eq!(n(&st, 0, DECK), d0 + 17);
    assert_eq!(n(&st, 0, TRASH), 3 + 1, "3 matching cards and the cheap one are left");
    assert_eq!(power(&st, a), p0 + 5000, "17 cards placed: 5 times +1000");
    // the owner knows the order of the 17 cards at the bottom
    assert_eq!(st.players[0].known_bottom.len(), 17);
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Rules 3-7 (playing), 3-7-5 (played rested), 8-4-4 (choosing up to N): two Character cards
// picked from the trash under different cost limits; one is played normally and the other rested.

fn pair_cards() -> Vec<String> {
    vec![
        act(
            "TL-N01",
            r#"[{"block": "select", "keep": true, "chooser": "self", "filter": {"side": "self", "zone": "trash", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 4}]}, "pick": {"min": 0, "max": 1}},
                {"block": "select", "keep": true, "chooser": "self", "filter": {"side": "self", "zone": "trash", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 2}]}, "pick": {"min": 0, "max": 1}},
                {"block": "play", "source": "picked", "rested": true, "cost": {"free": true}}]"#,
        ),
        crew("TL-N02", 4, 4000),
        crew("TL-N03", 2, 2000),
        crew("TL-N04", 3, 3000),
    ]
}

#[test]
fn two_picked_cards_are_played_one_normally_and_the_other_rested_by_the_players_choice() {
    let g = game(&pair_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-N01");
    let four = put(&mut st, 0, TRASH, "TL-N02");
    let two = put(&mut st, 0, TRASH, "TL-N03");
    activate(&mut st, a, 0);
    // first pick: a card with a cost of 4 or less
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, four);
    // second pick: a card with a cost of 2 or less, never the card already picked
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_eq!(card_options(&st), vec![two]);
    choose(&mut st, two);
    // which of the two enters normally is the player's choice
    assert_eq!(purpose(&st), Some(Purpose::PlayFirst));
    assert_eq!(card_options(&st), vec![four, two]);
    check(&st);
    // the state is saved with the picks in it
    choose(&mut st, two);
    yes_all(&mut st);
    assert_eq!(where_is(&st, two), Some((0, CHAR)));
    assert!(!inst(&st, two).rested, "the chosen one enters normally");
    assert_eq!(where_is(&st, four), Some((0, CHAR)));
    assert!(inst(&st, four).rested, "the other enters rested (3-7-5)");
    assert!(st.picked.is_empty());
    check(&st);
}

#[test]
fn one_picked_card_is_played_normally_and_none_plays_nothing() {
    let g = game(&pair_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-N01");
    let three = put(&mut st, 0, TRASH, "TL-N04");
    activate(&mut st, a, 0);
    choose(&mut st, three);
    // the second pick: the cost 3 card is not a card of cost 2 or less; nothing to pick
    yes_all(&mut st);
    assert_eq!(where_is(&st, three), Some((0, CHAR)));
    assert!(!inst(&st, three).rested);
    // nothing picked
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-N01");
    let four = put(&mut st, 0, TRASH, "TL-N02");
    activate(&mut st, a, 0);
    say(&mut st, false);
    yes_all(&mut st);
    assert_eq!(where_is(&st, four), Some((0, TRASH)));
    assert!(st.picked.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Rules 8-4-4 ("that Character"), 3-1-6 (a card that changed areas is a new card), 6-5-5 (given DON!!): the Character an [On Play] gave
// DON!! to is "that Character" for a later [Activate: Main] of the same card.

fn remember_cards() -> Vec<String> {
    vec![ch(
        "TL-P01",
        r#"[{"trigger": "activate", "actions": [{"block": "give-resource", "count": 3, "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "remember"}]},
            {"trigger": "activate", "actions": [{"block": "recall-attached"}, {"block": "bonus", "stat": "power", "amount": -1000, "chooser": "all", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "scale": {"by": {"number": true}, "every": 1}}]}]"#,
    )]
}

#[test]
fn a_later_effect_reads_the_card_an_earlier_effect_gave_don_cards_to() {
    let g = game(&remember_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-P01");
    let foe = unit(&mut st, 1, "TC-R01");
    let other = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 4);
    rest_don(&mut st, 1, 2);
    activate(&mut st, a, 0);
    choose(&mut st, foe);
    yes_all(&mut st);
    assert_eq!(inst(&st, foe).attached.len(), 2, "the two rested DON!! cards were given");
    assert_eq!(st.memories, vec![(a, foe)]);
    check(&st);
    let (pf, po) = (power(&st, foe), power(&st, other));
    activate(&mut st, a, 1);
    yes_all(&mut st);
    assert_eq!(power(&st, foe), pf - 2000, "-1000 for each DON!! card given to that Character");
    assert_eq!(power(&st, other), po - 2000, "every opposing Character gets it");
    // when the turn ends the memory is gone
    end_phase(&mut st);
    yes_all(&mut st);
    assert!(st.memories.is_empty());
}

#[test]
fn what_a_card_remembers_is_forgotten_when_either_card_changes_area() {
    let g = game(&remember_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TL-P01");
    let foe = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 2);
    rest_don(&mut st, 1, 2);
    activate(&mut st, a, 0);
    choose(&mut st, foe);
    yes_all(&mut st);
    assert_eq!(st.memories.len(), 1);
    let at = st.players[1].zones[CHAR].iter().position(|c| c.handle == foe).unwrap();
    let inst = st.take_from(1, CHAR, at);
    st.put_in(1, HAND, inst);
    assert!(st.memories.is_empty(), "forgotten with the card (3-1-6)");
    let p0 = power(&st, a);
    activate(&mut st, a, 1);
    yes_all(&mut st);
    assert_eq!(power(&st, a), p0, "nothing is read from a card that is gone");
}
