//! action blocks (DON!!, deck, Life, hand, look and play), proven on **original** test cards (inline
//! JSON, shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules text is copied.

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

/// A character with an `activate` ability running the given actions (JSON list text).
fn act(id: &str, actions: &str) -> String {
    ch(id, &format!(r#"[{{"trigger": "activate", "actions": {actions}}}]"#))
}

fn activate(st: &mut State, card: Handle) {
    st.apply(Choice::Activate { card, effect: 0 }).unwrap_or_else(|e| panic!("activate {card:?}: {e}"));
}

fn mode(st: &mut State, index: usize) {
    st.apply(Choice::Mode { index }).unwrap_or_else(|e| panic!("mode {index}: {e}"));
}

fn modes(st: &State) -> Vec<usize> {
    options(st).iter().map(|o| if let Opt::Mode(k) = o { *k } else { panic!("not a mode option: {o:?}") }).collect()
}

fn don_deck(st: &mut State, p: usize, k: usize) {
    for _ in 0..k {
        put(st, p, DON_DECK, "TC-DON");
    }
}

// ---------------------------------------------------------------------------------------------
// add-don-from-deck: rules 3-3 (the DON!! deck is open), 3-9-3 (placed active unless specified), 4-8-1 ("up to")

#[test]
fn adding_up_to_one_don_asks_how_many_and_places_it_rested_or_active() {
    let rest = act("TX-C01", r#"[{"block": "add-resources", "count": 1, "rested": true, "up_to": true}]"#);
    let active = act("TX-C02", r#"[{"block": "add-resources", "count": 2}]"#);
    let g = game(&[rest, active]);
    let mut st = table_in(&g);
    don_deck(&mut st, 0, 3);
    let a = unit(&mut st, 0, "TX-C01");
    activate(&mut st, a);
    // rule 4-8-1: the player chooses 0 or 1 just before the effect is carried out
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    assert_eq!(modes(&st), vec![0, 1]);
    let mut none = st.clone();
    mode(&mut none, 0);
    assert_eq!((n(&none, 0, COST), n(&none, 0, DON_DECK)), (0, 3), "choosing 0 adds nothing");
    mode(&mut st, 1);
    assert_eq!((n(&st, 0, COST), n(&st, 0, DON_DECK)), (1, 2));
    assert_eq!(rested_dons(&st, 0), 1, "added and rested as the text says");
    // "add 2 DON!! cards" with no "up to" and no state named: both, active (rule 3-9-3), no question
    let b = unit(&mut st, 0, "TX-C02");
    activate(&mut st, b);
    assert_eq!(purpose(&st), None);
    assert_eq!((ready_dons(&st, 0), rested_dons(&st, 0), n(&st, 0, DON_DECK)), (2, 1, 0));
    // an empty DON!! deck: nothing to add and nothing to ask (its size is open information, rule 3-1-4)
    let c = unit(&mut st, 0, "TX-C01");
    activate(&mut st, c);
    assert_eq!(purpose(&st), None);
    assert_eq!(n(&st, 0, COST), 3);
}

#[test]
fn up_to_two_don_with_one_left_offers_zero_or_one_and_the_opponent_may_be_the_one_who_adds() {
    // Rule 4-8-1 with fewer cards than X: as many as there are. "Your opponent may add 1 DON!! card": the opponent decides.
    let two = act("TX-C03", r#"[{"block": "add-resources", "count": 2, "rested": true, "up_to": true}]"#);
    let theirs = act("TX-C04", r#"[{"block": "add-resources", "count": 1, "who": "opponent", "up_to": true}]"#);
    let g = game(&[two, theirs]);
    let mut st = table_in(&g);
    don_deck(&mut st, 0, 1);
    don_deck(&mut st, 1, 2);
    let a = unit(&mut st, 0, "TX-C03");
    activate(&mut st, a);
    assert_eq!(modes(&st), vec![0, 1]);
    mode(&mut st, 1);
    assert_eq!(n(&st, 0, COST), 1);
    let b = unit(&mut st, 0, "TX-C04");
    activate(&mut st, b);
    assert_eq!(st.prompt.as_ref().map(|p| (p.player, p.purpose)), Some((1, Purpose::HowMany)), "asked of the opponent");
    mode(&mut st, 1);
    assert_eq!((n(&st, 1, COST), ready_dons(&st, 1)), (1, 1), "the opponent's DON!! is added active");
}

// ---------------------------------------------------------------------------------------------
// add-to-life-optional: rule 4-8-1

#[test]
fn adding_up_to_one_deck_card_to_life_may_add_none() {
    let c = act("TX-C05", r#"[{"block": "add-to-damage", "from": "deck", "count": 1, "up_to": true}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C05");
    let top = st.players[0].zones[DECK][0].handle;
    let mut none = st.clone();
    activate(&mut none, a);
    assert_eq!(modes(&none), vec![0, 1]);
    mode(&mut none, 0);
    assert_eq!(n(&none, 0, LIFE), 5);
    activate(&mut st, a);
    mode(&mut st, 1);
    assert_eq!(n(&st, 0, LIFE), 6);
    assert_eq!(st.players[0].zones[LIFE][0].handle, top, "the top deck card is now the top Life card");
    // an empty deck: nothing to ask
    st.players[0].zones[DECK].clear();
    st.used.clear();
    activate(&mut st, a);
    assert_eq!(purpose(&st), None);
}

// ---------------------------------------------------------------------------------------------
// trash-from-deck-top: rules 3-2-3 (one by one), 3-5-2 (the trash is open)

#[test]
fn trashing_cards_from_the_top_of_the_deck_takes_them_in_order_and_stops_when_the_deck_runs_out() {
    let c = act("TX-C06", r#"[{"block": "mill", "count": 3}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C06");
    let top3: Vec<Handle> = st.players[0].zones[DECK][..3].iter().map(|c| c.handle).collect();
    activate(&mut st, a);
    assert_eq!(n(&st, 0, DECK), 9);
    let trash: Vec<Handle> = st.players[0].zones[TRASH].iter().map(|c| c.handle).collect();
    assert_eq!(trash, top3);
    // two cards left: both go, and running out by trashing is not a draw (no loss here; rule 9-2-1-2 is rule processing)
    st.players[0].zones[DECK].truncate(2);
    st.used.clear();
    activate(&mut st, a);
    assert_eq!(n(&st, 0, DECK), 0);
    assert_eq!(n(&st, 0, TRASH), 5);
}

#[test]
fn trashing_up_to_two_from_the_deck_asks_how_many() {
    let c = act("TX-C07", r#"[{"block": "mill", "count": 2, "up_to": true}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C07");
    activate(&mut st, a);
    assert_eq!(modes(&st), vec![0, 1, 2]);
    mode(&mut st, 1);
    assert_eq!((n(&st, 0, DECK), n(&st, 0, TRASH)), (11, 1));
}

// ---------------------------------------------------------------------------------------------
// draw-up-to: rule 4-5-4 (the player may end the action before each card)

#[test]
fn drawing_up_to_two_cards_asks_before_each_card() {
    let c = act("TX-C08", r#"[{"block": "draw", "count": 2, "up_to": true}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C08");
    activate(&mut st, a);
    assert_eq!(modes(&st), vec![0, 1], "draw one, or end the action");
    mode(&mut st, 1);
    assert_eq!(n(&st, 0, HAND), 1);
    assert_eq!(modes(&st), vec![0, 1], "asked again before the second card");
    mode(&mut st, 0);
    assert_eq!((n(&st, 0, HAND), purpose(&st)), (1, None), "ended after one card");
    // a deck with one card: one draw, then nothing more to ask
    st.players[0].zones[DECK].truncate(1);
    activate(&mut st, a);
    mode(&mut st, 1);
    assert_eq!((n(&st, 0, HAND), purpose(&st)), (2, None));
}

// ---------------------------------------------------------------------------------------------
// shuffle-deck: rule 3-2-4

#[test]
fn shuffling_the_deck_forgets_what_the_player_knew_about_its_bottom() {
    let c = act("TX-C09", r#"[{"block": "shuffle"}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C09");
    let last = st.players[0].zones[DECK].last().unwrap().handle;
    st.players[0].known_bottom = vec![last];
    activate(&mut st, a);
    assert!(st.players[0].known_bottom.is_empty());
    assert_eq!(n(&st, 0, DECK), 12);
}

// ---------------------------------------------------------------------------------------------
// play-rested: rules 3-7-5 and 3-8-4 (active unless specified), 3-7-6-1 (a full area)

#[test]
fn a_card_played_rested_by_an_effect_enters_rested_also_after_replacing_a_character() {
    let c = act("TX-C10", r#"[{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 3}]}, "chooser": "self", "pick": {"min": 0, "max": 1}, "rested": true}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C10");
    let h = hand(&mut st, 0, "TC-R01");
    activate(&mut st, a);
    choose(&mut st, h);
    settle(&mut st);
    assert_eq!(where_is(&st, h), Some((0, CHAR)));
    assert!(inst(&st, h).rested, "played rested");
    // a full Character area: the replace question comes first (3-7-6-1), and the card still enters rested
    for _ in 0..3 {
        unit(&mut st, 0, "TC-R01");
    }
    assert_eq!(n(&st, 0, CHAR), 5);
    let h2 = hand(&mut st, 0, "TC-R01");
    st.used.clear();
    activate(&mut st, a);
    choose(&mut st, h2);
    assert_eq!(purpose(&st), Some(Purpose::Replace));
    let victim = card_options(&st)[1];
    choose(&mut st, victim);
    settle(&mut st);
    assert_eq!(where_is(&st, h2), Some((0, CHAR)));
    assert!(inst(&st, h2).rested);
    assert_eq!(where_is(&st, victim), Some((0, TRASH)));
}

// ---------------------------------------------------------------------------------------------
// look-top-variant, look-top-rest-to-trash, look-top-then-extra, look-top-rest-top-or-bottom, reveal-card (look shapes):
// rules 3-1-7 (the owner orders cards placed together), 3-1-8, 4-8-1, 8-6-3, 11-2-1 (a card moved deck to hand is revealed),
// 11-3-1 (only the player looks)

/// Clear seat 0's deck and stack it with these cards, top first; returns their handles.
fn stack(st: &mut State, ids: &[&str]) -> Vec<Handle> {
    st.players[0].zones[DECK].clear();
    st.players[0].known_bottom.clear();
    ids.iter().map(|id| put(st, 0, DECK, id)).collect()
}

fn deck(st: &State) -> Vec<Handle> {
    st.players[0].zones[DECK].iter().map(|c| c.handle).collect()
}

fn crew(id: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Crew {id}", "kind": "character", "stats": {{"cost": 1, "power": 1000}}, "colors": ["red"], "traits": ["Crew"], "text": "test"}}"#)
}

fn other(id: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Other {id}", "kind": "character", "stats": {{"cost": 5, "power": 6000}}, "colors": ["red"], "traits": ["Navy"], "text": "test"}}"#)
}

#[test]
fn taking_up_to_two_matching_cards_then_trashing_the_rest() {
    // "Look at 5; reveal up to 2 {Crew} type cards and add them to your hand. Then, trash the rest."
    let c = act("TX-C20", r#"[{"block": "look-top", "count": 5, "take": 2, "filter": {"traits": {"any": ["Crew"]}}, "rest": "trash"}]"#);
    let g = game(&[c, crew("TX-C21"), other("TX-C22")]);
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TX-C22", "TX-C21", "TX-C21", "TX-C21", "TX-C22", "TX-C21"]);
    let a = unit(&mut st, 0, "TX-C20");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::TakeTop));
    assert_eq!(options(&st), vec![Opt::Card(h[1]), Opt::Card(h[2]), Opt::Card(h[3]), Opt::No], "only matching cards, and none");
    choose(&mut st, h[2]);
    // One chosen, one more may be chosen before either is revealed or moved (CR 4-8-1).
    assert_eq!(options(&st), vec![Opt::Card(h[1]), Opt::Card(h[3]), Opt::No]);
    assert_eq!(where_is(&st, h[2]), Some((0, DECK)));
    assert!(!inst(&st, h[2]).face_up);
    assert_no_hidden_card_stated(&st, 1);
    choose(&mut st, h[3]);
    assert_eq!(where_is(&st, h[2]), Some((0, HAND)));
    assert_eq!(purpose(&st), None);
    assert_eq!(deck(&st), vec![h[5]], "the three others were trashed; the sixth card was never looked at");
    let trash: Vec<Handle> = st.players[0].zones[TRASH].iter().map(|c| c.handle).collect();
    assert_eq!(trash, vec![h[0], h[1], h[4]]);
}

#[test]
fn an_up_to_take_without_a_filter_may_take_nothing() {
    // "Look at 3 and add up to 1 card to your hand": with `take` given, stopping is always offered (rule 4-8-1)
    let c = act("TX-C23", r#"[{"block": "look-top", "count": 3, "take": 1, "order_rest": true}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TC-R01", "TC-R01", "TC-R01", "TC-R01"]);
    let a = unit(&mut st, 0, "TX-C23");
    activate(&mut st, a);
    assert_eq!(options(&st), vec![Opt::Card(h[0]), Opt::Card(h[1]), Opt::Card(h[2]), Opt::No]);
    say(&mut st, false);
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder), "all three are ordered for the bottom");
}

#[test]
fn a_card_looked_at_and_played_enters_after_the_rest_is_placed() {
    // "Look at 4; play up to 1 {Crew} type Character card with a cost of 1 or less rested. Then, place the rest at the bottom of
    // your deck in any order." Rule 8-6-3: the played card's [On Play] waits for this effect, so the card is played once the
    // rest is at the bottom (nothing it does can meet the cards looked at).
    let c = act("TX-C24", r#"[{"block": "look-top", "count": 4, "filter": {"traits": {"any": ["Crew"]}, "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 1}]}, "play": true, "rested": true, "order_rest": true}]"#);
    let drawer = ch("TX-C25", r#"[{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}]"#);
    let drawer = drawer.replace(r#""cost": 2"#, r#""cost": 1"#);
    let g = game(&[c, drawer, other("TX-C22")]);
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TX-C22", "TX-C25", "TX-C22", "TX-C22", "TC-R01"]);
    let a = unit(&mut st, 0, "TX-C24");
    activate(&mut st, a);
    assert_eq!(options(&st), vec![Opt::Card(h[1]), Opt::No]);
    choose(&mut st, h[1]);
    // the other three are ordered first
    assert_eq!(purpose(&st), Some(Purpose::BottomOrder));
    assert_eq!(card_options(&st), vec![h[0], h[2], h[3]]);
    assert_no_hidden_card_stated(&st, 1);
    choose(&mut st, h[3]);
    choose(&mut st, h[0]);
    settle(&mut st);
    assert_eq!(where_is(&st, h[1]), Some((0, CHAR)));
    assert!(inst(&st, h[1]).rested, "played rested");
    // its [On Play] drew the card that was below the four looked at, not one of them
    assert_eq!(where_is(&st, h[4]), Some((0, HAND)));
    assert_eq!(deck(&st), vec![h[3], h[0], h[2]]);
    assert_eq!(st.players[0].known_bottom, vec![h[3], h[0], h[2]], "the owner knows the order they chose");
}

#[test]
fn placing_the_cards_looked_at_on_top_or_at_the_bottom_in_any_order() {
    // "Look at 3 cards and place them at the top or bottom of the deck in any order": the player sees and orders them (top
    // down), then chooses the end; all three go together.
    let c = act("TX-C26", r#"[{"block": "look-top", "count": 3, "take": 0, "rest": "top-or-bottom"}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TC-R01", "TC-R01", "TC-R01", "TC-R01"]);
    let a = unit(&mut st, 0, "TX-C26");
    let mut st_top = st.clone();
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::TopOrder));
    assert_eq!(card_options(&st), vec![h[0], h[1], h[2]]);
    assert_no_hidden_card_stated(&st, 1);
    choose(&mut st, h[2]);
    assert_eq!(card_options(&st), vec![h[0], h[1]]);
    choose(&mut st, h[0]);
    // two placed, the last one goes below them without a question; then top or bottom
    assert_eq!(purpose(&st), Some(Purpose::PlaceEnd));
    say(&mut st, false);
    assert_eq!(deck(&st), vec![h[3], h[2], h[0], h[1]]);
    assert_eq!(st.players[0].known_bottom, vec![h[2], h[0], h[1]]);
    activate(&mut st_top, a);
    choose(&mut st_top, h[1]);
    choose(&mut st_top, h[2]);
    say(&mut st_top, true);
    assert_eq!(deck(&st_top), vec![h[1], h[2], h[0], h[3]], "on top in the chosen order");
    assert_eq!(purpose(&st_top), None);
}

#[test]
fn revealed_cards_are_shown_to_both_players_and_the_one_left_goes_to_the_chosen_end() {
    // "Reveal 1 card from the top of your deck and play up to 1 Character card with a cost of 1. Then, place the rest at the top
    // or bottom of your deck." Rule 11-2-2: revealed to both players until the effect is over or the card moves.
    let c = act("TX-C29", r#"[{"block": "look-top", "count": 1, "reveal": true, "filter": {"kind": "character", "stats": [{"stat": "cost", "op": "==", "value": 1}]}, "play": true, "rest": "top-or-bottom"}]"#);
    let g = game(&[c, other("TX-C22")]);
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TX-C22", "TC-R01"]);
    let a = unit(&mut st, 0, "TX-C29");
    activate(&mut st, a);
    // nothing playable: the take question offers only "none", and the opponent sees the revealed card
    assert_eq!(options(&st), vec![Opt::No]);
    let seen = st.observe(1);
    let deck_view = &seen.view.players[0].zones[DECK];
    assert_eq!(deck_view.face_up.first().map(|f| f.card.handle), Some(h[0]), "revealed to the opponent");
    say(&mut st, false);
    assert_eq!(purpose(&st), Some(Purpose::PlaceEnd));
    say(&mut st, false);
    assert_eq!(deck(&st), vec![h[1], h[0]]);
    assert!(!inst(&st, h[0]).face_up, "face down again at the bottom");
}

#[test]
fn placing_cards_on_top_in_any_order_and_the_rest_of_a_take_at_the_top_or_bottom() {
    let top = act("TX-C27", r#"[{"block": "look-top", "count": 2, "take": 0, "rest": "top"}]"#);
    let take = act("TX-C28", r#"[{"block": "look-top", "count": 3, "filter": {"traits": {"any": ["Crew"]}}, "rest": "top-or-bottom"}]"#);
    let g = game(&[top, take, crew("TX-C21")]);
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TC-R01", "TC-R01", "TX-C21", "TC-R01"]);
    let a = unit(&mut st, 0, "TX-C27");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::TopOrder));
    choose(&mut st, h[1]);
    assert_eq!((purpose(&st), deck(&st)), (None, vec![h[1], h[0], h[2], h[3]]));
    let b = unit(&mut st, 0, "TX-C28");
    activate(&mut st, b);
    choose(&mut st, h[2]);
    // two left: arranged, then top or bottom
    assert_eq!(purpose(&st), Some(Purpose::TopOrder));
    choose(&mut st, h[0]);
    say(&mut st, true);
    assert_eq!(deck(&st), vec![h[0], h[1], h[3]]);
    assert_eq!(where_is(&st, h[2]), Some((0, HAND)));
}

// ---------------------------------------------------------------------------------------------
// rush-character (rule 10-1-6-1) and attack-active-characters (rule 1-3-1: a card's text takes precedence over 7-1-1-2)

fn attacks_of(st: &State, attacker: Handle) -> Vec<AttackTarget> {
    st.legal_choices().into_iter().filter_map(|c| if let Choice::Attack { attacker: a, target, .. } = c { (a == attacker).then_some(target) } else { None }).collect()
}

#[test]
fn rush_character_attacks_only_characters_on_the_turn_it_is_played() {
    let rc = r#"{"id": "TX-C30", "name": "Test TX-C30", "kind": "character", "stats": {"cost": 1, "power": 3000}, "colors": ["red"], "traits": [], "flags": ["rush-character"], "text": "test"}"#.to_string();
    let g = game(&[rc]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 2);
    let h = hand(&mut st, 0, "TX-C30");
    play(&mut st, h);
    settle(&mut st);
    let rested = unit(&mut st, 1, "TC-R01");
    let active = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR].iter_mut().find(|c| c.handle == rested).unwrap().rested = true;
    // the turn it was played: the opponent's rested Character, never the Leader (7-1-1-2 still limits it to rested ones)
    assert_eq!(attacks_of(&st, h), vec![AttackTarget::Unit { card: rested }]);
    let _ = active;
    // a plain Character played this turn cannot attack at all (3-7-4)
    let p2 = hand(&mut st, 0, "TC-R01");
    play(&mut st, p2);
    settle(&mut st);
    assert!(attacks_of(&st, p2).is_empty());
    // a later turn: anything a Character may attack
    st.players[0].zones[CHAR].iter_mut().for_each(|c| c.entered = 0);
    assert_eq!(attacks_of(&st, h).len(), 2, "the Leader and the rested Character");
}

#[test]
fn a_character_that_can_also_attack_active_characters_may_attack_untired_ones() {
    let ca = r#"{"id": "TX-C31", "name": "Test TX-C31", "kind": "character", "stats": {"cost": 1, "power": 3000}, "colors": ["red"], "traits": [], "text": "test",
        "continuous": [{"flag": "can-attack-active", "conditions": [{"cond": "attached", "op": ">=", "value": 1}]}]}"#.to_string();
    let g = game(&[ca]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C31");
    st.players[0].zones[CHAR][0].entered = 0;
    let active = unit(&mut st, 1, "TC-R01");
    let lead = leader(&st, 1);
    assert_eq!(attacks_of(&st, a), vec![AttackTarget::Unit { card: lead }], "no DON!! given: the Leader only");
    dons(&mut st, 0, 1);
    give(&mut st, 0, a, 1);
    let t = attacks_of(&st, a);
    assert!(t.contains(&AttackTarget::Unit { card: active }), "with the DON!! given it may attack the active Character too: {t:?}");
    assert!(t.contains(&AttackTarget::Unit { card: lead }));
}

// ---------------------------------------------------------------------------------------------
// life-to-hand, life-to-trash, hand-to-life, life-manipulation: rules 3-10-2 (the top card unless specified), 4-6-3 (only
// damage asks the [Trigger] question), 4-8-1, 11-2-1 (a card moved between secret areas is revealed; open question 41)

#[test]
fn life_cards_move_from_the_top_by_effect_with_no_trigger_question() {
    let mine = act("TX-C40", r#"[{"block": "take-life", "count": 1, "to": "hand"}, {"block": "draw", "count": 1, "up_to": true}]"#);
    let theirs = act("TX-C41", r#"[{"block": "take-life", "count": 1, "to": "trash", "who": "opponent", "up_to": true}]"#);
    let to_owner = act("TX-C42", r#"[{"block": "take-life", "count": 1, "to": "hand", "who": "opponent", "up_to": true}]"#);
    let g = game(&[mine, theirs, to_owner]);
    let mut st = table_in(&g);
    let top = st.players[0].zones[LIFE][0].handle;
    let a = unit(&mut st, 0, "TX-C40");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::HowMany), "no [Trigger] question (only damage asks one): on to the next step");
    assert_eq!(where_is(&st, top), Some((0, HAND)));
    assert!(inst(&st, top).face_up, "moved by an effect from one secret area to another: revealed while the effect lasts (11-2-1)");
    mode(&mut st, 0);
    assert!(!inst(&st, top).face_up, "set as unrevealed when the effect is over (11-2-2)");
    // the opponent's top Life card to the trash: the controller decides how many (0 or 1)
    let their_top = st.players[1].zones[LIFE][0].handle;
    let b = unit(&mut st, 0, "TX-C41");
    activate(&mut st, b);
    assert_eq!(st.prompt.as_ref().map(|p| (p.player, p.purpose)), Some((0, Purpose::HowMany)));
    mode(&mut st, 1);
    assert_eq!(where_is(&st, their_top), Some((1, TRASH)));
    // to the owner's hand
    let next = st.players[1].zones[LIFE][0].handle;
    let c = unit(&mut st, 0, "TX-C42");
    activate(&mut st, c);
    mode(&mut st, 1);
    assert_eq!(where_is(&st, next), Some((1, HAND)));
    assert_eq!(n(&st, 1, LIFE), 3);
}

#[test]
fn a_card_from_the_hand_goes_to_the_top_of_life() {
    let c = act("TX-C43", r#"[{"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "life", "top": true}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C43");
    let h = hand(&mut st, 0, "TC-R01");
    activate(&mut st, a);
    choose(&mut st, h);
    assert_eq!(st.players[0].zones[LIFE][0].handle, h);
    assert!(!inst(&st, h).face_up, "added face down");
    assert_no_hidden_card_stated(&st, 1);
}

#[test]
fn qa_op12_p8_r6_and_qa_op16_p9_r3_keep_the_taken_card_private() {
    let to_hand = act("TX-C44", r#"[{"block":"look-top","count":3,"take":1,"order_rest":true,"private_take":true}]"#);
    let to_buffer = act("TX-C45", r#"[{"block":"look-top","count":3,"take":1,"order_rest":true,"private_take":true,"to":"life","top":true}]"#);
    let g = game(&[to_hand, to_buffer]);
    for (id, destination) in [("TX-C44", HAND), ("TX-C45", LIFE)] {
        let mut st = table_in(&g);
        let source = unit(&mut st, 0, id);
        let selected = st.players[0].zones[DECK][0].handle;
        activate(&mut st, source);
        choose(&mut st, selected);
        assert_eq!(purpose(&st), Some(Purpose::BottomOrder));
        assert_eq!(where_is(&st, selected), Some((0, destination)));
        assert!(!inst(&st, selected).face_up);
        assert_no_hidden_card_stated(&st, 1);
        let chosen_view = st.observe(0);
        assert!(chosen_view.view.players[0].zones[destination].face_up.is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// opponent-hand-manipulation: the opponent chooses from their own hand or field (rules 3-4-3, 11-2-1)

#[test]
fn the_opponent_places_a_card_of_their_hand_at_the_bottom_of_their_deck_and_cannot_decline() {
    let c = act("TX-C44", r#"[{"block": "move", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "opponent", "pick": {"min": 1, "max": 1}, "to": "deck"}, {"block": "draw", "count": 1, "up_to": true}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C44");
    let h1 = hand(&mut st, 1, "TC-R01");
    let h2 = hand(&mut st, 1, "TC-R01");
    activate(&mut st, a);
    assert_eq!(st.prompt.as_ref().map(|p| (p.player, p.purpose)), Some((1, Purpose::Pick)));
    // every card of the hand may be chosen, so declining would hide nothing: it is not offered
    assert_eq!(options(&st), vec![Opt::Card(h1), Opt::Card(h2)]);
    assert_no_hidden_card_stated(&st, 0);
    choose(&mut st, h2);
    assert_eq!(st.players[1].zones[DECK].last().map(|c| (c.handle, c.face_up)), Some((h2, true)), "at the bottom, revealed by the move");
    mode(&mut st, 0);
    // with an empty hand nothing happens
    st.used.clear();
    st.players[1].zones[HAND].clear();
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::Pick), "a hidden zone is always asked");
    assert_eq!(options(&st), vec![Opt::No]);
}

#[test]
fn the_opponent_returns_one_of_their_characters_of_their_choice() {
    let c = act("TX-C45", r#"[{"block": "move", "filter": {"side": "opponent", "zone": "character", "rested": false}, "chooser": "opponent", "pick": {"min": 1, "max": 1}, "to": "hand"}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-C45");
    let x = unit(&mut st, 1, "TC-R01");
    let y = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR].iter_mut().find(|c| c.handle == y).unwrap().rested = true;
    activate(&mut st, a);
    // one active Character in an open area: nothing to decide
    assert_eq!(where_is(&st, x), Some((1, HAND)));
    assert_eq!(where_is(&st, y), Some((1, CHAR)));
}

// ---------------------------------------------------------------------------------------------
// reveal-card: "Reveal 1 card from the top of your deck. If that card ..., ... Then, place the revealed card at the bottom."
// Rules 4-10-1, 4-10-2 (a failed "if" stops the following text), 11-2-2 (revealed until the effect is over)

#[test]
fn the_revealed_top_card_is_remembered_tested_and_placed_at_the_bottom() {
    let c = act("TX-C50", r#"[{"block": "reveal-top", "count": 1, "remember": true},
        {"block": "check", "conditions": [{"cond": "that-card", "filter": {"traits": {"any": ["Crew"]}}}]},
        {"block": "draw", "count": 1}, {"block": "move", "target": "that-card", "to": "deck"}]"#);
    let g = game(&[c, crew("TX-C21"), other("TX-C22")]);
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TX-C21", "TX-C22", "TC-R01"]);
    let a = unit(&mut st, 0, "TX-C50");
    let mut miss = st.clone();
    activate(&mut st, a);
    // a {Crew} card: draw 1 (the revealed card itself, which was on top), then the revealed card is no longer in the deck to move
    assert_eq!(where_is(&st, h[0]), Some((0, HAND)));
    assert_eq!(deck(&st), vec![h[1], h[2]]);
    // a card that fails the test: nothing more happens, and it stays on top (4-10-2), face down again once the effect is over
    let hm = stack(&mut miss, &["TX-C22", "TX-C21", "TC-R01"]);
    activate(&mut miss, a);
    assert_eq!(deck(&miss), hm);
    assert!(!inst(&miss, hm[0]).face_up);
    assert_eq!(n(&miss, 0, HAND), 0);
}

#[test]
fn the_revealed_card_goes_to_the_chosen_end_and_then_its_test_still_reads_it() {
    let c = act("TX-C51", r#"[{"block": "reveal-top", "count": 1, "remember": true},
        {"block": "choose", "options": [[{"block": "move", "target": "that-card", "to": "deck", "top": true}], [{"block": "move", "target": "that-card", "to": "deck"}]]},
        {"block": "check", "conditions": [{"cond": "that-card", "filter": {"traits": {"any": ["Crew"]}}}]},
        {"block": "grant-flag", "flag": "rush", "target": "self"}]"#);
    let g = game(&[c, crew("TX-C21")]);
    let mut st = table_in(&g);
    let h = stack(&mut st, &["TX-C21", "TC-R01"]);
    let a = unit(&mut st, 0, "TX-C51");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::ChooseOne));
    assert_no_hidden_card_stated(&st, 1);
    mode(&mut st, 1);
    assert_eq!(deck(&st), vec![h[1], h[0]]);
    assert_eq!(st.players[0].known_bottom, vec![h[0]], "its owner knows it is at the bottom");
    assert!(has_flag(&st, a, "rush"), "the test reads the remembered card where it now lies");
}

#[test]
fn that_card_conditions_are_only_allowed_in_a_check() {
    let bad = ch("TX-C52", r#"[{"trigger": "activate", "conditions": [{"cond": "that-card", "filter": {"kind": "character"}}], "actions": [{"block": "draw", "count": 1}]}]"#);
    let mut files = op_files();
    files.push(("cards/test/TX-C52.json".to_string(), bad));
    let err = Game::load(&files).err().expect("refused").to_string();
    assert!(err.contains("only allowed in a `check` block"), "{err}");
}

#[test]
fn stage_constants_match_the_ruleset() {
    let g = game(&[]);
    assert_eq!(g.ruleset.zones[DON_DECK].name, "don-deck");
    assert_eq!(g.ruleset.zones[COST].name, "cost-area");
    assert_eq!(g.ruleset.zones[LEADER].name, "leader");
}

// ---------------------------------------------------------------------------------------------
// every new block in random games: they finish, replay, save and load, sample, and never show a hidden card

fn feature_cards() -> Vec<String> {
    vec![
        ch("TX-CW1", r#"[{"trigger": "on-play", "actions": [{"block": "add-resources", "count": 1, "rested": true, "up_to": true}, {"block": "draw", "count": 2, "up_to": true}]},
                       {"trigger": "on-taken", "actions": [{"block": "add-resources", "count": 1, "who": "opponent", "up_to": true}]}]"#),
        ch("TX-CW2", r#"[{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "mill", "count": 2, "up_to": true}, {"block": "add-to-damage", "from": "deck", "count": 1, "up_to": true}]}]"#),
        ch("TX-CW3", r#"[{"trigger": "on-play", "actions": [{"block": "look-top", "count": 5, "take": 2, "filter": {"traits": {"any": ["Crew"]}}, "rest": "trash"}]}]"#),
        ch("TX-CW4", r#"[{"trigger": "on-play", "actions": [{"block": "look-top", "count": 4, "filter": {"kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 2}]}, "play": true, "rested": true, "order_rest": true}]},
                       {"trigger": "on-attack", "actions": [{"block": "look-top", "count": 1, "reveal": true, "filter": {"kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 2}]}, "play": true, "rest": "top-or-bottom"}]}]"#),
        ch("TX-CW5", r#"[{"trigger": "on-attack", "actions": [{"block": "look-top", "count": 3, "take": 0, "rest": "top-or-bottom"}]},
                       {"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "reveal-top", "count": 1, "remember": true}, {"block": "check", "conditions": [{"cond": "that-card", "filter": {"kind": "character"}}]}, {"block": "draw", "count": 1}, {"block": "move", "target": "that-card", "to": "deck"}]},
                       {"trigger": "on-destroyed", "actions": [{"block": "play", "filter": {"side": "self", "zone": "deck", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 2}]}, "chooser": "self", "pick": {"min": 0, "max": 1}, "rested": true}, {"block": "shuffle"}]}]"#),
        ch("TX-CW6", r#"[{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "look-top", "count": 3, "take": 1, "rest": "top"}, {"block": "mill", "count": 1}]},
                       {"trigger": "on-destroyed", "actions": [{"block": "take-life", "count": 1, "to": "trash", "who": "opponent", "up_to": true}, {"block": "move", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "opponent", "pick": {"min": 1, "max": 1}, "to": "deck"}]},
                       {"trigger": "on-attack", "actions": [{"block": "take-life", "count": 1, "to": "hand"}, {"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "life", "top": true}]}]"#),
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
    for (id, k) in [("TC-R03", 4), ("TC-R15", 4), ("TC-R22", 2), ("TC-R02", 4), ("TC-R04", 4)] {
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
    }
    files.push(("decks/w1c-red.json".to_string(), format!(r#"{{"id": "w1c-red", "name": "Wave 1 C", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_the_new_action_blocks_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    let watched = [Purpose::HowMany, Purpose::TakeTop, Purpose::TopOrder, Purpose::PlaceEnd, Purpose::BottomOrder, Purpose::Replace];
    for seed in 0..12u64 {
        let decks = if seed % 2 == 0 { ["w1c-red", "w1c-red"] } else { ["test-green", "w1c-red"] };
        let mut st = State::new(g.clone(), seed, &decks).unwrap();
        let mut rng = crate::Rng::new(seed * 41 + 7);
        for step in 0..20000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            if step % 5 == 0 || st.prompt.as_ref().is_some_and(|p| watched.contains(&p.purpose)) {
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
    assert_eq!(finished, 12);
    let hits = crate::cov::take();
    for m in ["how-many-asked", "draw-up-to-asked", "add-resources-rested", "block-mill", "block-shuffle", "play-rested", "look-take-several", "look-rest-trash", "look-play", "look-arrange", "look-rest-top", "look-rest-bottom", "block-take-life", "look-revealed", "reveal-top-remembered"] {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "{m} never ran: {hits:?}");
    }
}
