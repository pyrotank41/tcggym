//! the rest of the ranked engine features, proven on **original** test cards (inline JSON, shaped
//! like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules text is copied.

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
#[allow(dead_code)]
const CHAR: usize = 5;
#[allow(dead_code)]
const COST: usize = 8;
const POWER: usize = 1;

fn game(cards: &[String]) -> Arc<Game> {
    let refs: Vec<&str> = cards.iter().map(|s| s.as_str()).collect();
    with_cards(&refs)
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

fn load_err(cards: &[String]) -> String {
    let mut files = op_files();
    for t in cards {
        let v: serde_json::Value = serde_json::from_str(t).unwrap();
        files.push((format!("cards/test/{}.json", v["id"].as_str().unwrap()), t.clone()));
    }
    match Game::load(&files) {
        Ok(_) => panic!("the pack should be refused"),
        Err(e) => e.to_string(),
    }
}

fn hidden_ok(st: &State) {
    for viewer in 0..2 {
        assert_no_hidden_card_stated(st, viewer);
    }
}

// ---------------------------------------------------------------------------------------------
// Cards of a hand chosen by a player who cannot see them (rules 3-4-2, 3-4-3, 8-4-4-2; open question 59).

fn blind_cards() -> Vec<String> {
    vec![
        // trash 1 card from your opponent's hand (a blind pick: at random)
        act("TX-G01", r#"[{"block": "discard", "count": 1, "who": "opponent", "mode": "random"}]"#),
        // choose 2 cards from your opponent's hand; your opponent reveals those cards
        act("TX-G02", r#"[{"block": "reveal", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "random"}, {"block": "reveal", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "random"}, {"block": "draw", "count": 1, "up_to": true}]"#),
        // your opponent trashes 1 card from their hand and reveals their hand
        act("TX-G03", r#"[{"block": "discard", "count": 1, "who": "opponent"}, {"block": "reveal", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "all"}, {"block": "draw", "count": 1, "up_to": true}]"#),
    ]
}

#[test]
fn a_card_trashed_from_the_opponents_hand_unseen_is_picked_at_random_with_no_question() {
    // 3-4-3: the hand of the other player is not seen; 8-4-4-2: the chooser cannot know what an unrevealed card is, so the pick is
    // blind (the engine picks at random; open question 59). Nobody is asked, and nobody learns more than which card went to the trash.
    let g = game(&blind_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G01");
    let cards: Vec<Handle> = (0..3).map(|_| hand(&mut st, 1, "TC-R01")).collect();
    activate(&mut st, a);
    assert!(st.prompt.is_none(), "nobody is asked");
    assert_eq!(n(&st, 1, HAND), 2);
    assert_eq!(n(&st, 1, TRASH), 1);
    assert!(cards.iter().filter(|h| where_is(&st, **h) == Some((1, TRASH))).count() == 1);
    hidden_ok(&st);
}

#[test]
fn two_blind_picks_reveal_two_different_cards_of_the_opponents_hand_until_the_effect_is_over() {
    // 8-4-4-2 blind picks; a card already revealed is not picked again (8-4-4-1: different cards); 11-2-2: the cards are shown to
    // both players until the effect has resolved, then hidden again.
    let g = game(&blind_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G02");
    let cards: Vec<Handle> = (0..3).map(|_| hand(&mut st, 1, "TC-R01")).collect();
    activate(&mut st, a);
    // the draw question keeps the effect open: the two revealed cards are face up now
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    let up: Vec<Handle> = cards.iter().copied().filter(|h| inst(&st, *h).face_up).collect();
    assert_eq!(up.len(), 2, "two different cards are revealed");
    let obs = st.observe(0);
    for h in &up {
        assert!(serde_json::to_string(&obs.view).unwrap().contains(&format!("\"handle\":{}", h.0)) || obs.exposed[1][HAND].contains(h), "viewer 0 sees the revealed card");
    }
    hidden_ok(&st);
    st.apply(Choice::Mode { index: 0 }).unwrap();
    assert!(st.prompt.is_none());
    assert!(cards.iter().all(|h| !inst(&st, *h).face_up), "face down again once the effect is over (11-2-2)");
    hidden_ok(&st);
}

#[test]
fn the_opponent_trashes_one_card_of_their_choice_then_reveals_the_whole_hand() {
    let g = game(&blind_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G03");
    let cards: Vec<Handle> = (0..3).map(|_| hand(&mut st, 1, "TC-R01")).collect();
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::Discard));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1, "the opponent chooses their own card");
    choose(&mut st, cards[0]);
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    assert!(cards[1..].iter().all(|h| inst(&st, *h).face_up), "every card left in the hand is revealed");
    hidden_ok(&st);
}

#[test]
fn revealing_the_opponents_cards_needs_a_blind_chooser() {
    let e = load_err(&[act("TX-G09", r#"[{"block": "reveal", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#)]);
    assert!(e.contains("filter.side") || e.contains("chooser"), "{e}");
}

// ---------------------------------------------------------------------------------------------
// "You may ..." in the middle of an effect (rule 8-4-4: chosen while the effect resolves; 4-10-1, 4-10-2).

fn may_cards() -> Vec<String> {
    vec![
        // draw 1; then you may rest 1 of your DON!! cards: if you do, draw 1 more (the check that the DON!! can be rested in full)
        act("TX-G10", r#"[{"block": "draw", "count": 1}, {"block": "may", "actions": [{"block": "check", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "cost-area", "rested": false}, "op": ">=", "value": 1}]}, {"block": "rest-resources", "count": 1, "who": "self"}, {"block": "draw", "count": 1}]}]"#),
        // you may trash 2 cards from the top of your deck; then draw 1 (the text after the optional part happens either way)
        act("TX-G11", r#"[{"block": "may", "actions": [{"block": "mill", "count": 2}]}, {"block": "draw", "count": 1}]"#),
    ]
}

#[test]
fn yes_to_an_optional_part_does_it_and_what_depends_on_it() {
    let g = game(&may_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 2);
    let a = unit(&mut st, 0, "TX-G10");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::May));
    assert_eq!(options(&st), vec![Opt::Yes, Opt::No]);
    assert_eq!(n(&st, 0, HAND), 1, "the step before the optional part is done");
    hidden_ok(&st);
    say(&mut st, true);
    assert_eq!(rested_dons(&st, 0), 1);
    assert_eq!(n(&st, 0, HAND), 2, "if you do: the second draw");
    assert!(st.prompt.is_none());
}

#[test]
fn no_to_an_optional_part_skips_it_and_what_depends_on_it() {
    let g = game(&may_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 2);
    let a = unit(&mut st, 0, "TX-G10");
    activate(&mut st, a);
    say(&mut st, false);
    assert_eq!(rested_dons(&st, 0), 0);
    assert_eq!(n(&st, 0, HAND), 1);
    assert!(st.prompt.is_none());
}

#[test]
fn an_optional_part_that_cannot_be_done_in_full_does_nothing_and_its_if_you_do_part_does_not_happen() {
    // 8-3-1-3 by analogy, 4-10-1: "if you do" needs the action done; with no active DON!! none is rested and nothing follows
    let g = game(&may_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G10");
    activate(&mut st, a);
    say(&mut st, true);
    assert_eq!(n(&st, 0, HAND), 1, "no second draw");
    assert!(st.prompt.is_none());
}

#[test]
fn the_text_after_an_optional_part_happens_whether_or_not_it_was_done() {
    // 4-10-2: text after a "then" still resolves
    let g = game(&may_cards());
    for yes in [true, false] {
        let mut st = table_in(&g);
        let a = unit(&mut st, 0, "TX-G11");
        let deck = n(&st, 0, DECK);
        activate(&mut st, a);
        say(&mut st, yes);
        assert_eq!(n(&st, 0, TRASH), if yes { 2 } else { 0 });
        assert_eq!(n(&st, 0, HAND), 1);
        assert_eq!(n(&st, 0, DECK), deck - 1 - if yes { 2 } else { 0 });
    }
}

#[test]
fn a_may_block_needs_actions() {
    let e = load_err(&[act("TX-G19", r#"[{"block": "may", "actions": []}]"#)]);
    assert!(e.contains("actions"), "{e}");
}

// ---------------------------------------------------------------------------------------------
// Giving DON!! cards by effect (rules 6-5-5, 8-4-4-1): to the card itself, to several picked units once each, to the opponent's
// units from the opponent's own cost area.

fn give_cards() -> Vec<String> {
    vec![
        // give this Character up to 2 rested DON!! cards
        act("TX-G20", r#"[{"block": "give-resource", "count": 2, "filter": {"side": "self", "zone": "character", "only_source": true}, "chooser": "all"}]"#),
        // give up to 2 of your Characters up to 1 rested DON!! card each
        act("TX-G21", r#"[{"block": "give-resource", "count": 1, "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 2}}]"#),
        // give up to 1 of your opponent's rested DON!! cards to 1 of your opponent's Characters
        act("TX-G22", r#"[{"block": "give-resource", "count": 1, "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]
}

fn rest_dons(st: &mut State, p: usize, k: usize) {
    for c in st.players[p].zones[COST].iter_mut().filter(|c| !c.rested).take(k) {
        c.rested = true;
    }
}

#[test]
fn a_card_gives_itself_rested_don_with_no_question() {
    let g = game(&give_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 3);
    rest_dons(&mut st, 0, 3);
    let a = unit(&mut st, 0, "TX-G20");
    let other = unit(&mut st, 0, "TC-R01");
    activate(&mut st, a);
    assert!(st.prompt.is_none(), "the card itself is the only candidate");
    assert_eq!(inst(&st, a).attached.len(), 2);
    assert_eq!(inst(&st, other).attached.len(), 0);
    assert_eq!(rested_dons(&st, 0), 1);
}

#[test]
fn several_units_are_given_a_card_each_and_none_is_offered_twice() {
    // 8-4-4-1: "up to 2" different units; each gets 1 rested DON!!
    let g = game(&give_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 3);
    rest_dons(&mut st, 0, 3);
    let a = unit(&mut st, 0, "TX-G21");
    let b = unit(&mut st, 0, "TC-R01");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert!(card_options(&st).contains(&b) && card_options(&st).contains(&a));
    choose(&mut st, b);
    assert!(!card_options(&st).contains(&b), "a unit already given one is not offered again");
    choose(&mut st, a);
    assert!(st.prompt.is_none());
    assert_eq!(inst(&st, a).attached.len(), 1);
    assert_eq!(inst(&st, b).attached.len(), 1);
    assert!(st.picked.is_empty());
}

#[test]
fn the_opponents_rested_don_is_given_to_the_opponents_character_and_stays_theirs() {
    // 6-5-5: a given DON!! is still its owner's; at the owner's Refresh Phase it returns to their cost area (6-2-3)
    let g = game(&give_cards());
    let mut st = table_in(&g);
    dons(&mut st, 1, 2);
    rest_dons(&mut st, 1, 1);
    dons(&mut st, 0, 2);
    rest_dons(&mut st, 0, 2);
    let a = unit(&mut st, 0, "TX-G22");
    let t = unit(&mut st, 1, "TC-R01");
    activate(&mut st, a);
    assert_eq!(card_options(&st), vec![t]);
    choose(&mut st, t);
    assert_eq!(inst(&st, t).attached.len(), 1);
    assert_eq!(n(&st, 1, COST), 1, "the opponent's rested DON!! was given");
    assert_eq!(ready_dons(&st, 1), 1, "their active DON!! stays");
    assert_eq!(n(&st, 0, COST), 2, "none of yours is used");
}

#[test]
fn no_opponent_unit_is_offered_when_the_opponent_has_no_rested_don() {
    let g = game(&give_cards());
    let mut st = table_in(&g);
    dons(&mut st, 1, 2);
    let a = unit(&mut st, 0, "TX-G22");
    let _t = unit(&mut st, 1, "TC-R01");
    activate(&mut st, a);
    assert!(st.prompt.is_none(), "nothing to give");
}

// ---------------------------------------------------------------------------------------------
// DON!! cards returned from the field to the DON!! deck, chosen by their owner (rules 3-1-2, 8-3-1-6; question 5 for costs).

fn return_cards() -> Vec<String> {
    vec![
        // your opponent returns 2 DON!! cards from their field to their DON!! deck
        act("TX-G30", r#"[{"block": "return-resources", "from": "field", "count": 2, "who": "opponent"}]"#),
        // when 2 or more DON!! cards on your field are returned to your DON!! deck, draw 1 card
        ch("TX-G31", r#"[{"trigger": "on-resources-returned", "min_count": 2, "actions": [{"block": "draw", "count": 1}]}]"#),
    ]
}

#[test]
fn the_owner_chooses_which_don_cards_of_their_field_go_back_and_equal_cards_are_offered_once() {
    // 8-3-1-6: the player selects the DON!! from the Leader, Character and cost areas; rested and active DON!! of the cost area and
    // each unit's given DON!! are the real choices
    let g = game(&return_cards());
    let mut st = table_in(&g);
    dons(&mut st, 1, 4);
    rest_dons(&mut st, 1, 2);
    let t = unit(&mut st, 1, "TX-G31");
    give(&mut st, 1, t, 1);
    let a = unit(&mut st, 0, "TX-G30");
    let deck = n(&st, 1, 7);
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::ReturnResource));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1, "the owner chooses");
    assert_eq!(card_options(&st).len(), 3, "a rested one, an active one, the one given to the Character");
    let given = inst(&st, t).attached[0].handle;
    assert!(card_options(&st).contains(&given));
    hidden_ok(&st);
    choose(&mut st, given);
    assert_eq!(inst(&st, t).attached.len(), 0);
    let rested = card_options(&st)[0];
    choose(&mut st, rested);
    // 2 rested and 1 active were left in the cost area after the give; one rested went back
    assert_eq!(rested_dons(&st, 1), 1, "one rested and the given one went back");
    assert_eq!(ready_dons(&st, 1), 1);
    assert_eq!(n(&st, 1, 7), deck + 2);
    // one event for both cards: the opponent's "2 or more returned" reacts (3-1-6-1: the DON!! deck cards are new cards)
    settle(&mut st);
    assert_eq!(n(&st, 1, HAND), 1, "the 2-or-more trigger saw both cards at once");
}

#[test]
fn returning_more_don_than_the_field_holds_returns_them_all_without_a_question_once_one_choice_is_left() {
    let g = game(&return_cards());
    let mut st = table_in(&g);
    dons(&mut st, 1, 1);
    let a = unit(&mut st, 0, "TX-G30");
    activate(&mut st, a);
    assert!(st.prompt.is_none(), "a single kind of card needs no question");
    assert_eq!(n(&st, 1, COST), 0);
}

/// Cards paying a "DON!! -X" cost and a "return 1 or more DON!! cards" cost (rule 8-3-1-6, open questions 5 and 40).
fn return_cost_cards() -> Vec<String> {
    vec![
        ch("TX-G32", r#"[{"trigger": "activate", "cost": {"return_chosen": {"count": 2}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        ch("TX-G33", r#"[{"trigger": "activate", "cost": {"return_chosen": {"count": 1, "or_more": true}}, "actions": [{"block": "draw", "count": 1}]}]"#),
    ]
}

#[test]
fn a_don_minus_cost_lets_the_player_choose_each_don_card_it_returns() {
    // 8-3-1-6: the player selects a total of X DON!! cards from the Leader, Character and cost areas
    let mut cards = return_cost_cards();
    cards.extend(return_cards());
    let g = game(&cards);
    let mut st = table_in(&g);
    dons(&mut st, 0, 3);
    rest_dons(&mut st, 0, 1);
    let a = unit(&mut st, 0, "TX-G32");
    give(&mut st, 0, a, 1);
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::ReturnResource));
    assert_eq!(card_options(&st).len(), 3);
    let active = st.players[0].zones[COST].iter().find(|c| !c.rested).unwrap().handle;
    choose(&mut st, active);
    let given = inst(&st, a).attached[0].handle;
    choose(&mut st, given);
    assert_eq!(rested_dons(&st, 0), 1, "the rested DON!! the player kept is still there");
    assert_eq!(ready_dons(&st, 0), 0);
    assert_eq!(n(&st, 0, HAND), 1, "the effect resolved");
}

#[test]
fn a_cost_of_one_or_more_don_cards_lets_the_player_stop_after_the_first_and_counts_all_of_them_at_once() {
    // "1 or more": the player chooses how many (open question 40); 8-3-1-6 which ones; the return is one event with the total
    let mut cards = return_cost_cards();
    cards.extend(return_cards());
    let g = game(&cards);
    let mut st = table_in(&g);
    dons(&mut st, 0, 3);
    let a = unit(&mut st, 0, "TX-G33");
    let w = unit(&mut st, 0, "TX-G31");
    activate(&mut st, a);
    // one kind of card (all active): the first is returned with no question; then "one more, or stop?"
    assert_eq!(purpose(&st), Some(Purpose::ReturnResource));
    assert!(options(&st).contains(&Opt::No));
    let first = card_options(&st)[0];
    choose(&mut st, first);
    say(&mut st, false);
    assert_eq!(n(&st, 0, COST), 1);
    settle(&mut st);
    assert!(st.prompt.is_none());
    // the effect drew 1, and the "2 or more returned" card drew 1 more
    assert_eq!(n(&st, 0, HAND), 2);
    let _ = w;
}

#[test]
fn a_don_minus_cost_cannot_be_paid_with_too_few_don_on_the_field() {
    let g = game(&return_cost_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 1);
    let a = unit(&mut st, 0, "TX-G32");
    assert!(!st.legal_choices().contains(&Choice::Activate { card: a, effect: 0 }), "8-3-1-3: a cost that cannot be paid in full");
}

// ---------------------------------------------------------------------------------------------
// Rules on a player for the turn (rule 8-1-4-2): Life cards to the hand by your own effects, DON!! set active by Character effects
// (3-9-3), cards played from the hand (4-7-1).

fn rule_cards() -> Vec<String> {
    vec![
        // you cannot add Life cards to your hand using your own effects during this turn
        // (then add 1 card from the top of your Life cards to your hand: the rule already forbids it)
        act("TX-G40", r#"[{"block": "player-rule", "rule": "no-life-to-hand"}, {"block": "take-life", "count": 1, "to": "hand"}]"#),
        // add 1 card from the top of your Life cards to your hand (an effect, and a cost)
        act("TX-G41", r#"[{"block": "take-life", "count": 1, "to": "hand"}]"#),
        ch("TX-G42", r#"[{"trigger": "activate", "cost": {"life": {"count": 1, "to": "hand"}}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // set up to 1 of your DON!! cards as active; then you cannot set DON!! cards as active using Character effects this turn
        act("TX-G43", r#"[{"block": "ready-resources", "count": 1}, {"block": "player-rule", "rule": "no-ready-resources", "by_kind": "character"}]"#),
        // set all of your DON!! cards as active; then you cannot play cards from your hand this turn
        act("TX-G44", r#"[{"block": "ready-resources", "count": 1000}, {"block": "player-rule", "rule": "no-play", "filter": {}, "from": ["hand"]}]"#),
        // play up to 1 Character card from your trash
        act("TX-G45", r#"[{"block": "play", "cost": {"free": true}, "filter": {"side": "self", "zone": "trash", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]
}

#[test]
fn no_life_card_goes_to_the_hand_by_your_own_effect_or_cost_but_damage_still_takes_it() {
    let g = game(&rule_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G40");
    let b = unit(&mut st, 0, "TX-G41");
    let c = unit(&mut st, 0, "TX-G42");
    activate(&mut st, a);
    assert!(!st.legal_choices().contains(&Choice::Activate { card: c, effect: 0 }), "the Life cost cannot be paid (1-3-3)");
    activate(&mut st, b);
    assert_eq!(n(&st, 0, LIFE), 5, "the effect does nothing");
    assert_eq!(n(&st, 0, HAND), 0);
    // the opponent's effect may still add their own Life cards (the rule binds only you)
    let mut st2 = table_in(&g);
    let a2 = unit(&mut st2, 0, "TX-G40");
    activate(&mut st2, a2);
    assert!(st2.ctx().no_buffer_to_hand(0) && !st2.ctx().no_buffer_to_hand(1));
}

#[test]
fn don_cannot_be_set_active_by_character_effects_after_the_rule_and_the_rule_ends_with_the_turn() {
    let g = game(&rule_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 3);
    rest_dons(&mut st, 0, 3);
    let a = unit(&mut st, 0, "TX-G43");
    activate(&mut st, a);
    assert_eq!(ready_dons(&st, 0), 1, "the first activation sets one active");
    activate(&mut st, a);
    assert_eq!(ready_dons(&st, 0), 1, "the second one cannot (a Character's effect)");
    assert!(st.ctx().no_ready_resources(0, g.cards[g.card_index["TX-G43"]].kind));
}

#[test]
fn cards_cannot_be_played_from_the_hand_after_the_rule_but_still_from_the_trash() {
    // 4-7-1: playing a card from the hand (a Character, or an Event used from the hand) is forbidden; playing from the trash is not
    let g = game(&rule_cards());
    let mut st = table_in(&g);
    dons(&mut st, 0, 5);
    let a = unit(&mut st, 0, "TX-G44");
    let h = hand(&mut st, 0, "TC-R01");
    let t = put(&mut st, 0, TRASH, "TC-R01");
    let p = unit(&mut st, 0, "TX-G45");
    assert!(can_play(&st, h));
    activate(&mut st, a);
    assert!(!can_play(&st, h), "no card from the hand");
    activate(&mut st, p);
    assert_eq!(card_options(&st), vec![t], "a card in the trash may still be played");
}

#[test]
fn qa_op13_p2_r3_paid_plays_stop_but_free_effects_can_play_from_hand() {
    let restrict = act("TX-G46", r#"[{"block":"player-rule","rule":"no-play","from":["hand"],"allow_free_effects":true}]"#);
    let free = act("TX-G47", r#"[{"block":"play","cost":{"free":true},"filter":{"side":"self","zone":"hand","kind":"character"},"chooser":"self","pick":{"min":0,"max":1}}]"#);
    let paid = act("TX-G48", r#"[{"block":"play","cost":{"pay":1},"filter":{"side":"self","zone":"hand","kind":"character"},"chooser":"self","pick":{"min":0,"max":1}}]"#);
    let g = game(&[restrict, free, paid]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 10);
    let source = unit(&mut st, 0, "TX-G46");
    let free_source = unit(&mut st, 0, "TX-G47");
    let paid_source = unit(&mut st, 0, "TX-G48");
    let fighter = hand(&mut st, 0, "TC-R01");
    let event = hand(&mut st, 0, "TC-E02");
    assert!(can_play(&st, fighter) && can_play(&st, event));
    activate(&mut st, source);
    assert!(!can_play(&st, fighter) && !can_play(&st, event));
    let mut paid_attempt = st.clone();
    activate(&mut paid_attempt, paid_source);
    assert!(card_options(&paid_attempt).is_empty());
    activate(&mut st, free_source);
    assert_eq!(card_options(&st), vec![fighter]);
    choose(&mut st, fighter);
    assert_eq!(st.locate(fighter).map(|(owner, zone, _)| (owner, zone)), Some((0, CHAR)));
}

// ---------------------------------------------------------------------------------------------
// Base power copied from another card (rules 4-9-2, 8-1-4-1: the value the other card has when the effect resolves) and "select".

fn copy_cards() -> Vec<String> {
    vec![
        // [When Attacking] this Character's base power becomes the same as your opponent's Leader's power during this turn
        ch_stats("TX-G50", 3, 2000, r#"[{"trigger": "on-attack", "actions": [{"block": "set-base", "stat": "power", "copy": "opponent-leader", "target": "self"}]}]"#),
        // [When Attacking] select up to 1 of your opponent's Characters; this Character's base power becomes the same as its power
        ch_stats("TX-G51", 3, 2000, r#"[{"trigger": "on-attack", "actions": [{"block": "select", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "set-base", "stat": "power", "copy": "that-card", "target": "self"}]}]"#),
        // [On Your Opponent's Attack] this Character's base power becomes the same as the attacker's power during this turn
        ch_stats("TX-G52", 3, 1000, r#"[{"trigger": "on-opponent-attack", "actions": [{"block": "set-base", "stat": "power", "copy": "attacking-unit", "target": "self"}]}]"#),
        // [Trigger] DON!! -1: play this card
        ch("TX-G53", r#"[{"trigger": "on-taken", "cost": {"return_chosen": {"count": 1}}, "actions": [{"block": "play", "source": "self"}]}]"#),
    ]
}

#[test]
fn a_base_power_copied_from_the_opponents_leader_is_its_power_when_the_effect_resolves() {
    // 4-9-2: the base value is replaced; bonuses still add to it; the Leader's later changes do not follow (8-1-4-1)
    let g = game(&copy_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G50");
    let l1 = leader(&st, 1);
    let (o, z, i) = st.locate(l1).unwrap();
    st.players[o].zones[z][i].mods.push((POWER, 1000));
    let lp = power(&st, l1);
    attack_unit(&mut st, a, l1);
    settle(&mut st);
    assert_eq!(power(&st, a), lp, "the copied value is the Leader's power with its bonus");
    let (o, z, i) = st.locate(l1).unwrap();
    st.players[o].zones[z][i].mods.push((POWER, 3000));
    assert_eq!(power(&st, a), lp, "fixed when copied");
}

#[test]
fn a_selected_character_lends_its_power_and_selecting_none_changes_nothing() {
    let g = game(&copy_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G51");
    let big = unit(&mut st, 1, "TC-R01");
    let (o, z, i) = st.locate(big).unwrap();
    st.players[o].zones[z][i].mods.push((POWER, 4000));
    let bp = power(&st, big);
    let l1 = leader(&st, 1);
    attack_unit(&mut st, a, l1);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, big);
    assert_eq!(power(&st, a), bp);
    // again, selecting none: the printed base stays
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G51");
    let _ = unit(&mut st, 1, "TC-R01");
    let l1 = leader(&st, 1);
    attack_unit(&mut st, a, l1);
    say(&mut st, false);
    assert_eq!(power(&st, a), 2000);
}

#[test]
fn a_defender_copies_the_power_of_the_attacker() {
    let g = game(&copy_cards());
    let mut st = table_in(&g);
    let d = unit(&mut st, 1, "TX-G52");
    let x = unit(&mut st, 0, "TC-R01");
    let xp = power(&st, x);
    let l1 = leader(&st, 1);
    attack_unit(&mut st, x, l1);
    settle(&mut st);
    assert_eq!(power(&st, d), xp);
}

#[test]
fn a_copied_base_value_needs_a_self_target_and_one_source() {
    let e = load_err(&[act("TX-G59", r#"[{"block": "set-base", "stat": "power", "value": 5000, "copy": "opponent-leader", "target": "self"}]"#)]);
    assert!(e.contains("value"), "{e}");
    let e = load_err(&[act("TX-G59", r#"[{"block": "select", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 2}}]"#)]);
    assert!(e.contains("pick.max"), "{e}");
}

// ---------------------------------------------------------------------------------------------
// Several cards placed at the bottom of their owners' decks "in any order" (rules 3-1-7, 3-1-8).

fn order_cards() -> Vec<String> {
    vec![
        // place up to 2 Characters at the bottom of the owner's deck in any order
        act("TX-G60", r#"[{"block": "move", "filter": {"side": "any", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 2}, "to": "deck", "order": true}]"#),
        // your opponent places 2 cards from their trash at the bottom of their deck in any order
        act("TX-G61", r#"[{"block": "move", "filter": {"side": "opponent", "zone": "trash"}, "chooser": "opponent", "pick": {"min": 2, "max": 2}, "to": "deck", "order": true}]"#),
        // place all of your opponent's Characters with a base cost of 2 at the bottom of the owner's deck in any order
        act("TX-G62", r#"[{"block": "move", "filter": {"side": "opponent", "zone": "character", "base_stats": [{"stat": "cost", "op": "==", "value": 2}]}, "chooser": "all", "to": "deck", "order": true}]"#),
    ]
}

fn bottom(st: &State, p: usize, k: usize) -> Handle {
    let lib = &st.players[p].zones[DECK];
    lib[lib.len() - 1 - k].handle
}

#[test]
fn the_owner_orders_their_own_cards_placed_at_the_bottom_and_the_other_player_is_not_shown_the_order() {
    // 3-1-7: the owner decides the order; 3-1-8: from an open area to a secret one, the other player cannot confirm it
    let g = game(&order_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G60");
    let x = unit(&mut st, 1, "TC-R01");
    let y = unit(&mut st, 1, "TC-R02");
    activate(&mut st, a);
    choose(&mut st, x);
    choose(&mut st, y);
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1, "the owner orders");
    hidden_ok(&st);
    let obs = st.observe(0);
    assert!(obs.view.prompt.is_none() || obs.view.prompt.as_ref().unwrap().options.is_empty() || st.prompt.as_ref().unwrap().player != 0);
    // each answer is the next card placed under the ones already placed: x first, then y below it
    choose(&mut st, x);
    assert!(st.prompt.is_none(), "the last card needs no question");
    assert_eq!(bottom(&st, 1, 0), y);
    assert_eq!(bottom(&st, 1, 1), x);
    assert!(st.players[1].known_bottom.ends_with(&[x, y]), "the owner knows the order");
}

#[test]
fn one_card_of_each_player_needs_no_ordering_question() {
    let g = game(&order_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G60");
    let mine = unit(&mut st, 0, "TC-R01");
    let theirs = unit(&mut st, 1, "TC-R01");
    activate(&mut st, a);
    choose(&mut st, mine);
    choose(&mut st, theirs);
    assert!(st.prompt.is_none());
    assert_eq!(bottom(&st, 0, 0), mine);
    assert_eq!(bottom(&st, 1, 0), theirs);
}

#[test]
fn the_opponent_picks_cards_of_their_trash_then_orders_them_privately() {
    let g = game(&order_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G61");
    let t: Vec<Handle> = (0..3).map(|_| put(&mut st, 1, TRASH, "TC-R01")).collect();
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    choose(&mut st, t[2]);
    choose(&mut st, t[0]);
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder));
    hidden_ok(&st);
    choose(&mut st, t[2]);
    assert_eq!(bottom(&st, 1, 0), t[0]);
    assert_eq!(bottom(&st, 1, 1), t[2]);
    assert_eq!(where_is(&st, t[1]), Some((1, TRASH)));
}

#[test]
fn all_matching_cards_move_and_their_owner_orders_them() {
    let g = game(&order_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G62");
    // cost 2 Characters of the opponent
    let x = unit(&mut st, 1, "TX-G60");
    let y = unit(&mut st, 1, "TX-G61");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder));
    choose(&mut st, y);
    assert_eq!(bottom(&st, 1, 0), x);
    assert_eq!(bottom(&st, 1, 1), y);
    assert_eq!(n(&st, 1, CHAR), 0);
}

#[test]
fn an_ordered_move_comes_from_public_zones_to_the_end_of_the_library() {
    let e = load_err(&[act("TX-G69", r#"[{"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "self", "pick": {"min": 0, "max": 2}, "to": "deck", "order": true}]"#)]);
    assert!(e.contains("order"), "{e}");
    let e = load_err(&[act("TX-G69", r#"[{"block": "move", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 2}, "to": "trash", "order": true}]"#)]);
    assert!(e.contains("order"), "{e}");
}

// ---------------------------------------------------------------------------------------------
// Blockers limited by power or cost for a battle (rule 10-1-4: [Blocker] is activated at the Block Step, so the unit is read then;
// open question 37).

fn blocker_rule_cards() -> Vec<String> {
    vec![
        // [When Attacking] your opponent cannot activate a [Blocker] Character that has 4000 or less power during this battle
        ch_stats("TX-G70", 5, 6000, r#"[{"trigger": "on-attack", "actions": [{"block": "player-rule", "rule": "no-block", "who": "opponent", "duration": "until-end-of-battle", "filter": {"kind": "character", "stats": [{"stat": "power", "op": "<=", "value": 4000}]}}]}]"#),
        // [Main] the same rule outside a battle (it needs a battle in progress, like a battle-long bonus)
        act("TX-G71", r#"[{"block": "player-rule", "rule": "no-block", "who": "opponent", "duration": "until-end-of-battle", "filter": {"kind": "character"}}]"#),
    ]
}

#[test]
fn a_blocker_is_read_at_the_block_step_and_the_rule_ends_with_the_battle() {
    let g = game(&blocker_rule_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G70");
    let small = unit(&mut st, 1, "TC-R02"); // [Blocker] 4000
    let big = unit(&mut st, 1, "TC-R02");
    let (o, z, i) = st.locate(big).unwrap();
    st.players[o].zones[z][i].mods.push((POWER, 1000));
    let l1 = leader(&st, 1);
    attack_unit(&mut st, a, l1);
    settle(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert!(!options(&st).contains(&Opt::Redirect(small)), "4000 power at the Block Step: cannot block");
    assert!(options(&st).contains(&Opt::Redirect(big)), "5000 power: may block");
    hidden_ok(&st);
    pass_all(&mut st);
    // the hit takes a Life card: its [Trigger] question, then the battle ends
    while purpose(&st) == Some(Purpose::Taken) {
        say(&mut st, false);
    }
    assert!(st.stack.is_empty());
    assert!(st.players[1].rules.is_empty(), "the rule ends with the battle");
}

#[test]
fn a_battle_long_rule_outside_a_battle_does_nothing() {
    let g = game(&blocker_rule_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G71");
    activate(&mut st, a);
    assert!(st.players[1].rules.is_empty());
}

// ---------------------------------------------------------------------------------------------
// "Choose a cost and reveal 1 card from the top of your opponent's deck. If the revealed card has the chosen cost, ..." (rules 8-4-4,
// 11-2-2: the card is shown to both players until the effect is over; 4-10-1: a failed "if" stops the rest).

fn number_cards() -> Vec<String> {
    vec![act(
        "TX-G80",
        r#"[{"block": "choose-number", "min": 0, "max": 10}, {"block": "reveal-top", "count": 1, "remember": true, "whose": "opponent"}, {"block": "check", "conditions": [{"cond": "that-card-number", "stat": "cost"}]}, {"block": "draw", "count": 1}]"#,
    )]
}

#[test]
fn a_chosen_cost_that_matches_the_revealed_opponent_card_lets_the_effect_go_on() {
    let g = game(&number_cards());
    for (guess, draws) in [(2i64, 1usize), (3, 0)] {
        let mut st = table_in(&g);
        let top = put(&mut st, 1, DECK, "TX-G80"); // cost 2
        let last = st.players[1].zones[DECK].pop().unwrap();
        st.players[1].zones[DECK].insert(0, last);
        let a = unit(&mut st, 0, "TX-G80");
        activate(&mut st, a);
        assert_eq!(purpose(&st), Some(Purpose::ChooseNumber));
        assert_eq!(options(&st).len(), 11, "0 to 10");
        st.apply(Choice::Mode { index: guess as usize }).unwrap();
        assert_eq!(n(&st, 0, HAND), draws, "guess {guess}");
        assert!(!inst(&st, top).face_up, "face down again once the effect is over (11-2-2)");
        assert_eq!(where_is(&st, top), Some((1, DECK)), "the revealed card stays on top");
        hidden_ok(&st);
    }
}

#[test]
fn the_revealed_opponent_card_and_the_chosen_number_are_seen_by_both_players_while_the_effect_runs() {
    // a [Counter]-like wait: the draw is "up to", so the effect stops at a question after the reveal
    let card = act("TX-G81", r#"[{"block": "choose-number", "min": 0, "max": 10}, {"block": "reveal-top", "count": 1, "remember": true, "whose": "opponent"}, {"block": "draw", "count": 1, "up_to": true}]"#);
    let g = game(&[card]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-G81");
    let top = st.players[1].zones[DECK][0].handle;
    activate(&mut st, a);
    st.apply(Choice::Mode { index: 4 }).unwrap();
    assert!(inst(&st, top).face_up);
    for viewer in 0..2 {
        let obs = st.observe(viewer);
        let text = serde_json::to_string(&obs).unwrap();
        assert!(text.contains("\"number\":4"), "viewer {viewer} sees the number");
    }
    hidden_ok(&st);
}

#[test]
fn a_chosen_number_needs_a_range_from_zero() {
    let e = load_err(&[act("TX-G89", r#"[{"block": "choose-number", "min": -1, "max": 3}]"#)]);
    assert!(e.contains("max"), "{e}");
}

// ---------------------------------------------------------------------------------------------
// Looking at the top of a deck and nothing more (rules 11-3-1: only the effect's player looks; 11-3-3: the cards stay).

fn peek_cards() -> Vec<String> {
    vec![act("TX-G90", r#"[{"block": "peek", "count": 1, "whose": "opponent"}, {"block": "draw", "count": 1}]"#)]
}

#[test]
fn the_top_card_of_the_opponents_deck_is_shown_to_the_looker_only_and_stays() {
    let g = game(&peek_cards());
    let mut st = table_in(&g);
    let top = put(&mut st, 1, DECK, "TX-G90");
    let last = st.players[1].zones[DECK].pop().unwrap();
    st.players[1].zones[DECK].insert(0, last);
    let a = unit(&mut st, 0, "TX-G90");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::Peek));
    assert_eq!(card_options(&st), vec![top]);
    // the looker's view names the card; the opponent's view does not
    let v0 = serde_json::to_string(&st.view(0).prompt).unwrap();
    assert!(v0.contains("TX-G90"), "{v0}");
    assert!(st.view(1).prompt.is_none());
    hidden_ok(&st);
    choose(&mut st, top);
    assert_eq!(st.players[1].zones[DECK][0].handle, top, "it stays on top");
    assert!(!inst(&st, top).face_up);
    assert_eq!(n(&st, 0, HAND), 1, "the effect went on");
}

// ---------------------------------------------------------------------------------------------
// "Reveal 1 card from the top of your deck. If that card is ..., you may play that card. If you do, ..." (rules 3-7-3, 4-7, 11-2-2).

fn play_that_cards() -> Vec<String> {
    vec![act(
        "TX-G95",
        r#"[{"block": "reveal-top", "count": 1, "remember": true}, {"block": "check", "conditions": [{"cond": "that-card", "filter": {"kind": "character"}}]}, {"block": "may", "actions": [{"block": "play", "source": "that-card", "rested": true}, {"block": "check", "conditions": [{"cond": "that-card-in-play"}]}, {"block": "grant-flag", "flag": "rush", "target": "that-card"}]}, {"block": "move", "target": "that-card", "to": "deck", "from": "deck"}]"#,
    )]
}

fn deck_top_card(st: &mut State, p: usize, card: &str) -> Handle {
    let h = put(st, p, DECK, card);
    let last = st.players[p].zones[DECK].pop().unwrap();
    st.players[p].zones[DECK].insert(0, last);
    h
}

#[test]
fn the_revealed_card_is_played_rested_and_what_follows_if_you_do_applies_to_it() {
    let g = game(&play_that_cards());
    let mut st = table_in(&g);
    let top = deck_top_card(&mut st, 0, "TX-G95");
    let a = unit(&mut st, 0, "TX-G95");
    activate(&mut st, a);
    assert!(inst(&st, top).face_up, "revealed to both players");
    assert_eq!(purpose(&st), Some(Purpose::May));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, top), Some((0, CHAR)));
    assert!(inst(&st, top).rested, "played rested");
    assert!(has_flag(&st, top, "rush"), "if you do: that Character gains [Rush]");
}

#[test]
fn a_revealed_card_not_played_goes_to_the_bottom_and_a_card_that_fails_the_test_is_never_offered() {
    let g = game(&play_that_cards());
    // declined: the rest (the revealed card) goes to the bottom
    let mut st = table_in(&g);
    let top = deck_top_card(&mut st, 0, "TX-G95");
    let a = unit(&mut st, 0, "TX-G95");
    activate(&mut st, a);
    say(&mut st, false);
    let lib = &st.players[0].zones[DECK];
    assert_eq!(lib.last().unwrap().handle, top);
    assert!(!inst(&st, top).face_up);
    // not a Character: 4-10-2, the failed "if" stops the rest of the text, so it stays on top (face down again)
    let mut st = table_in(&g);
    let top = deck_top_card(&mut st, 0, "TC-E01");
    let a = unit(&mut st, 0, "TX-G95");
    activate(&mut st, a);
    assert!(st.prompt.is_none());
    assert_eq!(st.players[0].zones[DECK][0].handle, top);
    assert!(!inst(&st, top).face_up);
}

// ---------------------------------------------------------------------------------------------
// "Trash cards from the top of your Life cards until you have 1 Life card" (rule 3-10-2: from the top).

#[test]
fn life_cards_are_trashed_from_the_top_until_the_number_is_left() {
    let g = game(&[act("TX-GA0", r#"[{"block": "take-life", "count": 1000, "keep": 1, "to": "trash"}]"#)]);
    let mut st = table_in(&g);
    let bottom = st.players[0].zones[LIFE].last().unwrap().handle;
    let a = unit(&mut st, 0, "TX-GA0");
    activate(&mut st, a);
    assert_eq!(n(&st, 0, LIFE), 1);
    assert_eq!(st.players[0].zones[LIFE][0].handle, bottom, "the bottom card is the one left");
    assert_eq!(n(&st, 0, TRASH), 4);
    // with 1 or 0 Life cards nothing happens
    activate(&mut st, a);
    assert_eq!(n(&st, 0, LIFE), 1);
    assert!(load_err(&[act("TX-GA9", r#"[{"block": "take-life", "count": 2, "keep": 1, "up_to": true, "to": "trash"}]"#)]).contains("keep"));
}

// ---------------------------------------------------------------------------------------------
// New events: a card trashed from your hand by an effect, a [Trigger] activated (rule 10-1-5; 8-6-3: the reaction waits under the
// [Trigger]'s effect), a Character played from your trash ("that Character" is the played card).

fn event_cards() -> Vec<String> {
    vec![
        // when a card is trashed from your hand by an effect, this Character gains [Rush] during this turn
        ch("TX-GB0", r#"[{"trigger": "on-discarded", "by": "effect", "actions": [{"block": "grant-flag", "flag": "rush", "target": "self"}]}]"#),
        // [Main]-like: trash 1 card from your hand
        act("TX-GB1", r#"[{"block": "discard", "count": 1}]"#),
        // when a [Trigger] activates, draw 1 card
        ch("TX-GB2", r#"[{"trigger": "on-trigger-activated", "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Trigger] draw 2 cards
        ch("TX-GB3", r#"[{"trigger": "on-taken", "actions": [{"block": "draw", "count": 2}]}]"#),
        // when a Character card of yours is played from your trash, that Character gains [Rush] during this turn
        ch("TX-GB4", r#"[{"trigger": "on-card-played", "from": "trash", "when": {"side": "self", "kind": "character"}, "actions": [{"block": "grant-flag", "flag": "rush", "target": "that-card"}]}]"#),
        act("TX-GB5", r#"[{"block": "play", "cost": {"free": true}, "filter": {"side": "self", "zone": "trash", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        ch_stats("TX-GB6", 5, 9000, "[]"),
    ]
}

#[test]
fn a_card_trashed_from_the_hand_by_an_effect_sets_off_on_discarded() {
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TX-GB0");
    let a = unit(&mut st, 0, "TX-GB1");
    let h = hand(&mut st, 0, "TC-R01");
    assert!(!has_flag(&st, w, "rush"));
    activate(&mut st, a);
    settle(&mut st);
    assert_eq!(where_is(&st, h), Some((0, TRASH)), "the only hand card is trashed with no question");
    assert!(has_flag(&st, w, "rush"), "the reaction ran");
}

#[test]
fn a_trigger_activated_sets_off_reactions_after_its_own_effect() {
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 1, "TX-GB2");
    let _ = w;
    // the defender's top Life card is a [Trigger] card
    let t = put(&mut st, 1, LIFE, "TX-GB3");
    let last = st.players[1].zones[LIFE].pop().unwrap();
    st.players[1].zones[LIFE].insert(0, last);
    let x = unit(&mut st, 0, "TX-GB6");
    let l1 = leader(&st, 1);
    let hand0 = n(&st, 1, HAND);
    attack_unit(&mut st, x, l1);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    say(&mut st, true);
    settle(&mut st);
    while purpose(&st) == Some(Purpose::Respond) {
        st.apply(Choice::Pass).unwrap();
    }
    assert_eq!(n(&st, 1, HAND), hand0 + 3, "the [Trigger]'s 2 cards and the reaction's 1");
    assert_eq!(where_is(&st, t), Some((1, TRASH)));
}

#[test]
fn a_character_played_from_the_trash_is_that_character_for_the_reaction() {
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let _w = unit(&mut st, 0, "TX-GB4");
    let a = unit(&mut st, 0, "TX-GB5");
    let c = put(&mut st, 0, TRASH, "TC-R01");
    let h = hand(&mut st, 0, "TC-R01");
    activate(&mut st, a);
    choose(&mut st, c);
    settle(&mut st);
    assert!(has_flag(&st, c, "rush"), "the card played from the trash gains [Rush]");
    // a card played from the hand does not set it off
    dons(&mut st, 0, 5);
    play(&mut st, h);
    settle(&mut st);
    assert!(!has_flag(&st, h, "rush"));
}

// ---------------------------------------------------------------------------------------------
// "Set the power of ... to 0" (rule 4-12) and "Change the attack target to the selected card" (rule 1-3-1).

fn zero_and_retarget_cards() -> Vec<String> {
    vec![
        act("TX-GC0", r#"[{"block": "bonus", "stat": "power", "amount": 0, "to_zero": true, "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // [On Your Opponent's Attack] select your Leader or 1 of your Characters; change the attack target to the selected card
        ch("TX-GC1", r#"[{"trigger": "on-opponent-attack", "actions": [{"block": "select", "filter": {"side": "self", "either": [{"zone": "leader"}, {"zone": "character"}]}, "chooser": "self", "pick": {"min": 1, "max": 1}}, {"block": "retarget", "target": "that-card"}]}]"#),
    ]
}

#[test]
fn set_power_to_zero_takes_away_the_power_it_has_now_and_leaves_a_negative_power_alone() {
    // 4-12-1: reduced by its current power for the duration; 4-12-2: already negative, nothing happens
    let g = game(&zero_and_retarget_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-GC0");
    let x = unit(&mut st, 1, "TC-R01");
    let (o, z, i) = st.locate(x).unwrap();
    st.players[o].zones[z][i].mods.push((POWER, 1000));
    activate(&mut st, a);
    choose(&mut st, x);
    assert_eq!(power(&st, x), 0);
    // a later bonus still adds (the reduction is a fixed amount, 8-1-4-1)
    let (o, z, i) = st.locate(x).unwrap();
    st.players[o].zones[z][i].mods.push((POWER, 2000));
    assert_eq!(power(&st, x), 2000);
    assert!(load_err(&[act("TX-GC9", r#"[{"block": "bonus", "stat": "power", "amount": -1000, "to_zero": true, "target": "self"}]"#)]).contains("to_zero"));
}

#[test]
fn the_attack_target_is_changed_to_the_selected_card_without_a_block() {
    let g = game(&zero_and_retarget_cards());
    let mut st = table_in(&g);
    let d = unit(&mut st, 1, "TX-GC1");
    let attacker = unit(&mut st, 0, "TC-R01");
    let l1 = leader(&st, 1);
    attack_unit(&mut st, attacker, l1);
    settle(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert!(card_options(&st).contains(&l1) && card_options(&st).contains(&d));
    choose(&mut st, d);
    let target = st.stack.iter().find_map(|t| if let Task::Battle { target, .. } = t { Some(*target) } else { None });
    assert_eq!(target, Some(TargetRef::Unit(d)));
    assert!(!inst(&st, d).rested, "not a block: the card is not rested");
}

// ---------------------------------------------------------------------------------------------
// "When your {X} Character is removed from the field by your opponent's effect" (rule 4-11; open question 61).

fn leave_cards() -> Vec<String> {
    vec![
        ch("TX-GD0", r#"[{"trigger": "on-leave", "by": "opponent", "when": {"side": "self", "kind": "character"}, "actions": [{"block": "draw", "count": 1}]}]"#),
        act("TX-GD1", r#"[{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "hand"}]"#),
    ]
}

#[test]
fn another_character_removed_by_the_opponents_effect_sets_off_the_reaction_but_the_card_itself_does_not() {
    let g = game(&leave_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 1, "TX-GD0");
    let x = unit(&mut st, 1, "TC-R01");
    let a = unit(&mut st, 0, "TX-GD1");
    activate(&mut st, a);
    choose(&mut st, x);
    settle(&mut st);
    assert_eq!(where_is(&st, x), Some((1, HAND)));
    assert_eq!(n(&st, 1, HAND), 2, "the returned card and the reaction's draw");
    // the watching card itself leaving: it has left, so it does not react
    activate(&mut st, a);
    choose(&mut st, w);
    settle(&mut st);
    assert_eq!(n(&st, 1, HAND), 3, "only the returned card");
}

// ---------------------------------------------------------------------------------------------
// Random games with every feature of this group: they finish, replay, save and load, sample, and never show a hidden card.

/// The feature cards (added as the features are built).
fn feature_cards() -> Vec<String> {
    let mut v = Vec::new();
    v.extend(blind_cards());
    v.extend(may_cards());
    v.extend(give_cards());
    v.extend(return_cards());
    v.extend(return_cost_cards());
    v.extend(rule_cards());
    v.extend(copy_cards());
    v.extend(order_cards());
    v.extend(blocker_rule_cards());
    v.extend(number_cards());
    v.extend(peek_cards());
    v.extend(play_that_cards());
    v.extend(event_cards());
    v.extend(zero_and_retarget_cards());
    v
}

/// Coverage marks every feature must hit in the random games.
fn feature_marks() -> Vec<&'static str> {
    vec!["may-asked", "may-yes", "may-no", "block-reveal", "give-resource", "give-resource-to-opponent-unit", "return-chosen-asked", "return-chosen", "cost-return-chosen-asked", "cost-return-chosen-stopped", "player-rule-no-life-to-hand", "player-rule-no-ready-resources", "set-base-copied", "select", "move-order", "move-order-asked", "choose-number-asked", "reveal-top-opponent", "peek", "play-that-card", "event-discarded", "event-trigger-activated", "bonus-to-zero", "retarget"]
}

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let feats = feature_cards();
    // the feature cards are split over two decks, two copies each where they fit
    let half = feats.len().div_ceil(2);
    for (k, part) in feats.chunks(half).enumerate() {
        let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string(), r#"{"id": "TC-E02", "count": 4}"#.to_string()];
        let per = (46 / part.len().max(1) as u32).clamp(1, 4);
        assert!(part.len() <= 46, "too many feature cards for one deck");
        for c in part {
            let v: serde_json::Value = serde_json::from_str(c).unwrap_or_else(|e| panic!("{e}: {c}"));
            let id = v["id"].as_str().unwrap().to_string();
            entries.push(format!(r#"{{"id": "{id}", "count": {per}}}"#));
            if k == 0 || !files.iter().any(|(p, _)| p == &format!("cards/test/{id}.json")) {
                files.push((format!("cards/test/{id}.json"), c.clone()));
            }
        }
        let mut total: u32 = 4 + per * part.len() as u32;
        for id in ["TC-R04", "TC-R01", "TC-R03", "TC-R02", "TC-R05", "TC-E01", "TC-E03", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11", "TC-R12", "TC-S01"] {
            if total >= 50 {
                break;
            }
            let k = (50 - total).min(4);
            entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
            total += k;
        }
        assert_eq!(total, 50, "the feature deck needs 50 cards");
        files.push((format!("decks/w2g-{k}.json"), format!(r#"{{"id": "w2g-{k}", "name": "Wave 2 G {k}", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

/// A position worth a save and a sample at every step.
fn interesting(st: &State) -> bool {
    st.prompt.as_ref().is_some_and(|p| p.purpose == Purpose::May) || !st.picked.is_empty()
}

#[test]
fn random_games_with_the_new_features_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..40u64 {
        let decks = match seed % 3 {
            0 => ["w2g-0", "w2g-1"],
            1 => ["w2g-1", "w2g-0"],
            _ => ["w2g-0", "w2g-0"],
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
