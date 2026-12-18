//! the engine pieces built last, proven on **original** test cards
//! (inline JSON, shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules text is
//! copied.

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

// ---------------------------------------------------------------------------------------------
// Rules 8-4-4, 2-3, 2-1 ("that card" in a later step): a card compared with the card the effect remembers (a different colour, the
// same card name), a card a cost picked as "that card", a card other than "that card", a card's cost against its given DON!! cards.

fn that_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Return 1 of your Characters to the owner's hand, and play up to 1 Character card with a cost of 5 or less from
        // your hand that is a different colour than the returned Character
        act("TJ-C01", r#"[{"block": "move", "chooser": "self", "filter": {"side": "self", "zone": "character"}, "pick": {"min": 1, "max": 1}, "to": "hand"},
                           {"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"side": "self", "zone": "hand", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 5}], "that_card": {"other_colors": true}}, "pick": {"min": 0, "max": 1}}]"#),
        card("TJ-C02", "Red Blue", "character", r#"["red", "blue"]"#, 2, 2000, "[]"),
        card("TJ-C03", "Blue", "character", r#"["blue"]"#, 2, 2000, "[]"),
        card("TJ-C04", "Green", "character", r#"["green"]"#, 2, 2000, "[]"),
        // [Activate: Main] You may trash 1 Character card with 2000 power or less from your hand: play up to 1 Character card with 5000
        // power or more and the same card name as the trashed card from your trash
        ch("TJ-C05", r#"[{"trigger": "activate", "cost": {"discard": {"count": 1, "filter": {"kind": "character", "stats": [{"stat": "power", "op": "<=", "value": 2000}]}}}, "remember_cost": true,
                          "actions": [{"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"side": "self", "zone": "trash", "kind": "character", "stats": [{"stat": "power", "op": ">=", "value": 5000}], "that_card": {"same_name": true}}, "pick": {"min": 0, "max": 1}}]}]"#),
        card("TJ-C06", "Twin", "character", r#"["red"]"#, 1, 1000, "[]"),
        card("TJ-C07", "Twin", "character", r#"["red"]"#, 6, 6000, "[]"),
        card("TJ-C08", "Other", "character", r#"["red"]"#, 6, 6000, "[]"),
        // [Activate: Main] You may reveal 1 Character card from your hand: draw 1 card and place the revealed card at the top of your deck
        ch("TJ-C09", r#"[{"trigger": "activate", "cost": {"choose": [{"block": "reveal", "count": 1, "filter": {"side": "self", "zone": "hand", "kind": "character"}}]}, "remember_cost": true,
                          "actions": [{"block": "draw", "count": 1}, {"block": "move", "target": "that-card", "from": "hand", "to": "deck", "top": true}]}]"#),
        // [Activate: Main] Choose 1 card from your opponent's hand; they reveal it. If it is an Event, place up to 1 card from their Life
        // area at the bottom of their deck
        act("TJ-C10", r#"[{"block": "reveal", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "random"},
                           {"block": "if", "conditions": [{"cond": "that-card", "filter": {"kind": "event"}}], "actions": [{"block": "take-life", "count": 1, "to": "deck", "up_to": true, "who": "opponent"}]}]"#),
        // [Activate: Main] Select up to 1 of your opponent's rested Characters. If its cost equals its given DON!! cards, K.O. it
        act("TJ-C11", r#"[{"block": "select", "chooser": "self", "filter": {"side": "opponent", "zone": "character", "rested": true}, "pick": {"min": 0, "max": 1}},
                           {"block": "if", "conditions": [{"cond": "that-card", "filter": {"attached_vs": [{"stat": "cost", "op": "=="}]}}], "actions": [{"block": "remove", "target": "that-card"}]}]"#),
        // [Activate: Main] Give up to 1 opposing Character -3000 power, and (if one was given it) up to 1 other -2000 power
        act("TJ-C12", r#"[{"block": "bonus", "stat": "power", "amount": -3000, "target": "chosen", "chooser": "self", "filter": {"side": "opponent", "zone": "character"}, "pick": {"min": 0, "max": 1}},
                           {"block": "if", "conditions": [{"cond": "that-card-in-play"}], "actions": [{"block": "bonus", "stat": "power", "amount": -2000, "target": "chosen", "chooser": "self", "filter": {"side": "opponent", "zone": "character", "that_card": {"not": true}}, "pick": {"min": 0, "max": 1}}]}]"#),
        card("TJ-C13", "Event", "event", r#"["red"]"#, 1, 0, "[]"),
    ]
}

#[test]
fn a_card_of_a_different_colour_than_the_returned_character_shares_no_colour_with_it() {
    // 2-3 (a card's colours), 8-4-4: "different colour than the returned Character" is tested against the card the effect returned
    let g = game(&that_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-C01");
    let red = unit(&mut st, 0, "TC-R01");
    let red_blue = hand(&mut st, 0, "TJ-C02");
    let blue = hand(&mut st, 0, "TJ-C03");
    let green = hand(&mut st, 0, "TJ-C04");
    activate(&mut st, a, 0);
    // the returned card: the red one (the other unit is the source, also red)
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, red);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    // the returned card is red and green: only the blue card shares no colour with it
    let offered = card_options(&st);
    assert_eq!(offered, vec![blue], "{offered:?}");
    let _ = (red_blue, green);
    choose(&mut st, blue);
    assert_eq!(where_is(&st, blue), Some((0, CHAR)));
    check(&st);
}

#[test]
fn the_card_a_cost_trashed_is_that_card_and_a_card_of_the_same_name_is_played_from_the_trash() {
    // 8-3 (paying a cost), 2-1 (card names): "the same card name as the trashed card"
    let g = game(&that_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-C05");
    let small = hand(&mut st, 0, "TJ-C06");
    let twin = put(&mut st, 0, TRASH, "TJ-C07");
    let other = put(&mut st, 0, TRASH, "TJ-C08");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::CostDiscard));
    choose(&mut st, small);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let offered = card_options(&st);
    assert!(offered.contains(&twin) && !offered.contains(&other) && !offered.contains(&small), "{offered:?}");
    choose(&mut st, twin);
    assert_eq!(where_is(&st, twin), Some((0, CHAR)));
}

#[test]
fn a_card_revealed_by_a_cost_is_that_card_and_goes_to_the_top_of_the_deck() {
    // 8-3, 11-2-2 (a card revealed by a cost), 3-1-6: the revealed hand card is placed on top of the deck after the draw
    let g = game(&that_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-C09");
    let shown = hand(&mut st, 0, "TJ-C04");
    let h0 = n(&st, 0, HAND);
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::CostPick));
    choose(&mut st, shown);
    yes_all(&mut st);
    assert_eq!(st.players[0].zones[DECK][0].handle, shown, "the revealed card is on top");
    assert_eq!(n(&st, 0, HAND), h0);
    check(&st);
}

#[test]
fn a_blind_pick_of_the_opponents_hand_is_that_card_and_an_event_sends_their_top_life_card_to_the_bottom() {
    // 3-4-3, 8-4-4-2 (a blind pick, open question 59), 3-10-2 (Life cards taken from the top), 3-1-7
    let g = game(&that_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-C10");
    hand(&mut st, 1, "TJ-C13");
    let top = st.players[1].zones[LIFE][0].handle;
    activate(&mut st, a, 0);
    // "up to 1": how many (0 or 1)
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    let one = options(&st).iter().copied().find(|o| *o == Opt::Mode(1)).unwrap();
    st.apply(one.choice()).unwrap();
    yes_all(&mut st);
    assert_eq!(n(&st, 1, LIFE), 4);
    assert_eq!(st.players[1].zones[DECK].last().map(|c| c.handle), Some(top), "the top Life card went to the bottom of the deck");
    // not an Event: nothing happens
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-C10");
    hand(&mut st, 1, "TC-R01");
    activate(&mut st, a, 0);
    yes_all(&mut st);
    assert_eq!(n(&st, 1, LIFE), 5);
    check(&st);
}

#[test]
fn a_cost_equal_to_the_given_don_cards_is_read_as_the_card_is_now() {
    // 6-5-5 (given DON!! cards), 8-1-3-1: the selected Character's cost against the number of DON!! cards given to it
    let g = game(&that_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-C11");
    let foe = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR].last_mut().unwrap().rested = true;
    let cost = st.game.0.cards[inst(&st, foe).def].stats[0];
    activate(&mut st, a, 0);
    choose(&mut st, foe);
    yes_all(&mut st);
    assert_eq!(where_is(&st, foe), Some((1, CHAR)), "no DON!! given: not equal");
    for _ in 0..cost {
        put(&mut st, 1, COST, "TC-DON");
        let d = st.players[1].zones[COST].pop().unwrap();
        let i = st.players[1].zones[CHAR].iter().position(|c| c.handle == foe).unwrap();
        st.players[1].zones[CHAR][i].attached.push(d);
    }
    st.used.clear();
    activate(&mut st, a, 0);
    choose(&mut st, foe);
    yes_all(&mut st);
    assert_eq!(where_is(&st, foe), Some((1, TRASH)));
}

#[test]
fn a_second_pick_other_than_that_card_never_takes_the_first_card() {
    // 8-4-4-1: "give 1 Character -3000 and the other -2000": two different cards, the second only after a first
    let g = game(&that_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-C12");
    let x = unit(&mut st, 1, "TC-R01");
    let y = unit(&mut st, 1, "TC-R01");
    let (px, py) = (power(&st, x), power(&st, y));
    activate(&mut st, a, 0);
    choose(&mut st, x);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert!(!card_options(&st).contains(&x));
    choose(&mut st, y);
    assert_eq!((power(&st, x), power(&st, y)), (px - 3000, py - 2000));
    // no first card: no second question
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-C12");
    unit(&mut st, 1, "TC-R01");
    activate(&mut st, a, 0);
    st.apply(Choice::Answer { yes: false }).unwrap();
    assert_eq!(purpose(&st), None);
}

// ---------------------------------------------------------------------------------------------
// Rules 6-5-5-1 (giving DON!! cards), 6-3-1 (the Draw Phase's draw), 4-6-2 (taking Life cards), 11-2-2 (a revealed card): new events
// and an amount read from the revealed card.

fn event_cards() -> Vec<String> {
    vec![
        // When this Leader or any of your Characters is given a DON!! card, your Leader gains +1000 power during this turn
        ch("TJ-E01", r#"[{"trigger": "on-given", "when": {"side": "self", "kinds": ["leader", "character"]}, "actions": [{"block": "bonus", "stat": "power", "amount": 1000, "target": "self"}]}]"#),
        // [Activate: Main] Give up to 2 rested DON!! cards to your Leader
        act("TJ-E02", r#"[{"block": "give-resource", "count": 2, "filter": {"side": "self", "zone": "leader"}}]"#),
        // When you draw a card outside of your Draw Phase, this Character gains +1000 power during this turn
        ch("TJ-E03", r#"[{"trigger": "on-draw", "actions": [{"block": "bonus", "stat": "power", "amount": 1000, "target": "self"}]}]"#),
        // [Activate: Main] Draw 2 cards
        act("TJ-E04", r#"[{"block": "draw", "count": 2}]"#),
        // [Once Per Turn] When your number of Life cards becomes 0, add 1 card from the top of your deck to the top of your Life cards
        ch("TJ-E05", r#"[{"trigger": "on-life-empty", "once_per_turn": "card", "actions": [{"block": "add-to-damage", "count": 1, "from": "deck"}]}]"#),
        // [Activate: Main] Deal 2 damage to yourself
        act("TJ-E06", r#"[{"block": "damage", "amount": 2, "who": "self"}]"#),
        // [Activate: Main] Reveal up to 1 card from the top of your Life cards; this Character gains +1000 power per 1 cost on it
        act("TJ-E07", r#"[{"block": "may", "actions": [{"block": "reveal-top", "count": 1, "remember": true, "from": "life"}]},
                           {"block": "bonus", "stat": "power", "amount": 1000, "target": "self", "scale": {"by": {"that_card": "cost"}, "every": 1}}]"#),
        card("TJ-E08", "Cost four", "character", r#"["red"]"#, 4, 4000, "[]"),
    ]
}

#[test]
fn each_don_card_given_by_the_action_or_an_effect_is_an_event() {
    // 6-5-5-1: giving places one DON!! card under a unit; an effect giving two gives twice
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-E01");
    let gv = unit(&mut st, 0, "TJ-E02");
    dons(&mut st, 0, 3);
    let p0 = power(&st, w);
    let don = st.players[0].zones[COST][0].handle;
    let attach = st.legal_choices().into_iter().find(|c| matches!(c, Choice::Attach { card, target, .. } if *card == don && *target == leader(&st, 0))).unwrap();
    st.apply(attach).unwrap();
    yes_all(&mut st);
    assert_eq!(power(&st, w), p0 + 1000);
    for c in st.players[0].zones[COST].iter_mut() {
        c.rested = true;
    }
    activate(&mut st, gv, 0);
    yes_all(&mut st);
    assert_eq!(power(&st, w), p0 + 3000, "two cards given by one effect: two events");
    check(&st);
}

#[test]
fn a_draw_by_an_effect_is_an_event_and_the_draw_phase_draw_is_not() {
    // 6-3-1: the Draw Phase's draw is not "outside of your Draw Phase"
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-E03");
    let d = unit(&mut st, 0, "TJ-E04");
    let p0 = power(&st, w);
    activate(&mut st, d, 0);
    yes_all(&mut st);
    assert_eq!(power(&st, w), p0 + 2000, "one event per card drawn");
    // the opponent's Draw Phase draw sets off nothing of theirs
    let w1 = unit(&mut st, 1, "TJ-E03");
    let q0 = power(&st, w1);
    let h1 = n(&st, 1, HAND);
    end_phase(&mut st);
    for _ in 0..10 {
        if st.active == 1 && st.phase_name() == "main" {
            break;
        }
        yes_all(&mut st);
        if st.prompt.is_none() && !(st.active == 1 && st.phase_name() == "main") {
            end_phase(&mut st);
        }
    }
    assert_eq!(n(&st, 1, HAND), h1 + 1);
    assert_eq!(power(&st, w1), q0);
}

#[test]
fn the_last_life_card_leaving_is_an_event_once() {
    // 4-6-2: damage takes Life cards; the event happens when none is left
    let g = game(&event_cards());
    let mut st = table_in(&g);
    unit(&mut st, 0, "TJ-E05");
    let hurt = unit(&mut st, 0, "TJ-E06");
    while n(&st, 0, LIFE) > 2 {
        st.players[0].zones[LIFE].pop();
    }
    activate(&mut st, hurt, 0);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, LIFE), 1, "the effect added a card once the zone was empty");
    check(&st);
}

#[test]
fn an_amount_read_from_the_revealed_life_card_scales_a_bonus() {
    // 11-2-2, 3-10-2: the top Life card revealed; its printed cost scales the bonus; declining reveals nothing and adds nothing
    let g = game(&event_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-E07");
    put(&mut st, 0, LIFE, "TJ-E08");
    let c = st.players[0].zones[LIFE].pop().unwrap();
    st.players[0].zones[LIFE].insert(0, c);
    let p0 = power(&st, a);
    activate(&mut st, a, 0);
    say(&mut st, true);
    yes_all(&mut st);
    assert_eq!(power(&st, a), p0 + 4000);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TJ-E07");
    activate(&mut st, a, 0);
    say(&mut st, false);
    assert_eq!(power(&st, a), p0);
}

// ---------------------------------------------------------------------------------------------
// Rules 6-1 (a turn), 8-5-2 (activating an Event), 10-2-1 (K.O.), 7-1-5 (the end of a battle), 1-3-1 (a rule on the player): conditions
// on what happened earlier in the turn, and a turn-long limit on what the Leader may attack.

fn history_cards() -> Vec<String> {
    vec![
        // [Activate: Main] If you have activated an Event with a base cost of 3 or more during this turn, draw 1 card
        ch("TJ-H01", r#"[{"trigger": "activate", "conditions": [{"cond": "this-turn", "event": "activated", "filter": {"side": "self", "kind": "event", "base_stats": [{"stat": "cost", "op": ">=", "value": 3}]}}], "actions": [{"block": "draw", "count": 1}]}]"#),
        card("TJ-H02", "Big event", "event", r#"["red"]"#, 3, 0, r#"[{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}]"#),
        card("TJ-H03", "Small event", "event", r#"["red"]"#, 2, 0, r#"[{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] If your opponent's Character has been K.O.'d during this turn, draw 1 card
        ch("TJ-H04", r#"[{"trigger": "activate", "conditions": [{"cond": "this-turn", "event": "ko", "filter": {"side": "opponent", "kind": "character"}}], "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] K.O. up to 1 of your opponent's Characters
        act("TJ-H05", r#"[{"block": "remove", "chooser": "self", "filter": {"side": "opponent", "zone": "character"}, "pick": {"min": 0, "max": 1}}]"#),
        // [Activate: Main] If this Character battled your opponent's Character during this turn, set it active; then it cannot attack
        // your opponent's Characters with a base cost of 7 or less during this turn
        ch("TJ-H06", r#"[{"trigger": "activate", "conditions": [{"cond": "this-turn", "event": "battled", "filter": {"side": "opponent", "kind": "character"}}],
                          "actions": [{"block": "ready", "target": "self"}, {"block": "player-rule", "rule": "no-attack", "filter": {"side": "self", "zone": "character", "names": {"any": ["Test TJ-H06"]}}, "target": {"side": "opponent", "zone": "character", "base_stats": [{"stat": "cost", "op": "<=", "value": 7}]}}]}]"#),
        card("TJ-H07", "Huge", "character", r#"["red"]"#, 8, 1000, "[]"),
        // [Activate: Main] place this Character and 1 card of the same name from your trash at the bottom of your deck in any order: draw 1
        ch("TJ-H09", r#"[{"trigger": "activate", "cost": {"move_self": {"to": "deck"}, "choose": [{"block": "move", "count": 1, "to": "deck", "order": true, "filter": {"side": "self", "zone": "trash", "names": {"any": ["Test TJ-H09"]}}}]}, "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] place 1 of your opponent's Characters at the top or bottom of their Life face up: they trash 1 card
        ch("TJ-H10", r#"[{"trigger": "activate", "cost": {"either": [{"choose": [{"block": "move", "count": 1, "to": "life", "face_up": true, "top": true, "filter": {"side": "opponent", "zone": "character"}}]}, {"choose": [{"block": "move", "count": 1, "to": "life", "face_up": true, "filter": {"side": "opponent", "zone": "character"}}]}]}, "actions": [{"block": "discard", "count": 1, "who": "opponent"}]}]"#),
        // [Activate: Main] [Once Per Turn] take an extra turn after this one
        ch("TJ-H08", r#"[{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "extra-turn"}]}]"#),
    ]
}

fn can_activate(st: &State, h: Handle) -> bool {
    st.legal_choices().iter().any(|c| matches!(c, Choice::Activate { card, .. } if *card == h))
}

#[test]
fn an_event_activated_this_turn_is_remembered_until_the_turn_ends() {
    // 8-5-2 (activating an Event), 6-1: the record lasts for the turn; the Event's printed (base) cost is tested
    let g = game(&history_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-H01");
    dons(&mut st, 0, 6);
    assert!(!can_activate(&st, w));
    let small = hand(&mut st, 0, "TJ-H03");
    play(&mut st, small);
    yes_all(&mut st);
    assert!(!can_activate(&st, w), "a cost 2 Event does not count");
    let big = hand(&mut st, 0, "TJ-H02");
    play(&mut st, big);
    yes_all(&mut st);
    assert!(can_activate(&st, w));
    assert_eq!(st.players[0].turn_log.len(), 2);
    check(&st);
    end_phase(&mut st);
    yes_all(&mut st);
    assert!(st.players[0].turn_log.is_empty(), "a new turn has begun");
}

#[test]
fn a_character_kod_this_turn_is_remembered() {
    // 10-2-1: a K.O. by an effect (or in battle) is a K.O.
    let g = game(&history_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-H04");
    let k = unit(&mut st, 0, "TJ-H05");
    let foe = unit(&mut st, 1, "TC-R01");
    assert!(!can_activate(&st, w));
    activate(&mut st, k, 0);
    choose(&mut st, foe);
    yes_all(&mut st);
    assert!(can_activate(&st, w));
}

#[test]
fn a_battle_of_this_card_is_remembered_and_a_rule_limits_its_next_attacks() {
    // 7-1-5 (a battle has ended), 1-3-1: "cannot attack ... with a base cost of 7 or less during this turn"
    let g = game(&history_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-H06");
    let a = unit(&mut st, 1, "TC-R01");
    let b = unit(&mut st, 1, "TC-R01");
    for c in st.players[1].zones[CHAR].iter_mut() {
        c.rested = true;
    }
    st.players[1].zones[CHAR][0].def = st.game.0.card_index["TJ-H07"];
    assert!(!can_activate(&st, w));
    attack_unit(&mut st, w, b);
    yes_all(&mut st);
    assert!(can_activate(&st, w), "it battled an opposing Character");
    activate(&mut st, w, 0);
    yes_all(&mut st);
    assert!(!inst(&st, w).rested);
    let targets: Vec<Choice> = st.legal_choices().into_iter().filter(|c| matches!(c, Choice::Attack { attacker, .. } if *attacker == w)).collect();
    assert!(targets.iter().any(|c| matches!(c, Choice::Attack { target: AttackTarget::Unit { card }, .. } if *card == a)), "a base cost of 8 may be attacked: {targets:?}");
    let small = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR].last_mut().unwrap().rested = true;
    let targets: Vec<Choice> = st.legal_choices().into_iter().filter(|c| matches!(c, Choice::Attack { attacker, .. } if *attacker == w)).collect();
    assert!(targets.iter().all(|c| !matches!(c, Choice::Attack { target: AttackTarget::Unit { card }, .. } if *card == small || *card == b)), "{targets:?}");
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Random games over the history cards: every game finishes, replays, saves and loads (the record of the turn included), samples, and
// hides what it must (the record is public: it happened in the open).

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let feats = history_cards();
    let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string()];
    let mut total: u32 = 0;
    for c in &feats {
        let v: serde_json::Value = serde_json::from_str(c).unwrap_or_else(|e| panic!("{e}: {c}"));
        let id = v["id"].as_str().unwrap().to_string();
        entries.push(format!(r#"{{"id": "{id}", "count": 4}}"#));
        files.push((format!("cards/test/{id}.json"), c.clone()));
        total += 4;
    }
    for id in ["TC-R04", "TC-R01", "TC-R03", "TC-R02", "TC-R05", "TC-E01", "TC-E03", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11", "TC-R12", "TC-S01"] {
        if total >= 50 {
            break;
        }
        let n = (50 - total).min(4);
        entries.push(format!(r#"{{"id": "{id}", "count": {n}}}"#));
        total += n;
    }
    assert_eq!(total, 50, "the deck needs 50 cards");
    files.push(("decks/w2j-0.json".to_string(), format!(r#"{{"id": "w2j-0", "name": "Wave 2 J", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_the_history_cards_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut with_record = 0;
    for seed in 0..30u64 {
        let mut st = State::new(g.clone(), seed, &["w2j-0", "w2j-0"]).unwrap_or_else(|e| panic!("{e}"));
        let mut rng = crate::Rng::new(seed * 37 + 11);
        for step in 0..20000 {
            if st.is_over() {
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            if st.players.iter().any(|p| !p.turn_log.is_empty()) {
                with_record += 1;
            }
            if step % 3 == 0 {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}"));
                assert_eq!(loaded.state_hash(), st.state_hash(), "seed {seed} step {step}: a save keeps the record of the turn");
                assert_eq!(loaded.legal_choices(), st.legal_choices());
                for viewer in 0..2 {
                    assert_eq!(loaded.observe(viewer).view.players.iter().map(|p| p.turn_log.clone()).collect::<Vec<_>>(), st.observe(viewer).view.players.iter().map(|p| p.turn_log.clone()).collect::<Vec<_>>());
                    match st.observe(viewer).sample(g.clone(), step as u64) {
                        Ok(s) => assert_eq!(s.observe(viewer).view, st.observe(viewer).view, "seed {seed} step {step}: a sample shows the viewer what it saw"),
                        Err(crate::SampleError::Unsupported(_)) => {}
                        Err(e) => panic!("seed {seed} step {step} viewer {viewer}: {e}"),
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
    assert!(with_record > 0, "the record of the turn was never filled");
    let hits = crate::cov::take();
    for m in ["turn-log", "cond-this-turn", "block-extra-turn", "extra-turn-taken"] {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "never ran: {m}\n{hits:?}");
    }
}

#[test]
fn a_card_that_left_the_field_is_a_new_card_and_the_battle_it_fought_is_forgotten() {
    // 3-1-6 (a card in another area is a new card), 7-1-5
    let g = game(&history_cards());
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-H06");
    let b = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR][0].rested = true;
    attack_unit(&mut st, w, b);
    yes_all(&mut st);
    assert!(can_activate(&st, w));
    let at = st.players[0].zones[CHAR].iter().position(|c| c.handle == w).unwrap();
    let inst = st.players[0].zones[CHAR].remove(at);
    st.put_in(0, HAND, inst);
    let inst = st.players[0].zones[HAND].pop().unwrap();
    st.put_in(0, CHAR, inst);
    assert!(st.players[0].turn_log.iter().all(|m| m.unit != Some(w)), "the record of it is gone");
    assert!(!can_activate(&st, w));
    check(&st);
}

#[test]
fn a_cost_of_twelve_cards_from_the_trash_goes_to_the_deck_which_is_then_shuffled() {
    // 8-3-1 (a cost), 3-1-7, 3-9: cards of the trash returned to the deck, then the deck shuffled (the shuffle is the effect's first step)
    let g = game(&[ch("TJ-S01", r#"[{"trigger": "activate", "once_per_turn": "card", "cost": {"choose": [{"block": "move", "count": 12, "to": "deck", "filter": {"side": "self", "zone": "trash"}}]}, "actions": [{"block": "shuffle"}, {"block": "draw", "count": 1}]}]"#)]);
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-S01");
    for _ in 0..11 {
        put(&mut st, 0, TRASH, "TC-R01");
    }
    assert!(!can_activate(&st, w), "only 11 cards in the trash");
    put(&mut st, 0, TRASH, "TC-R01");
    assert!(can_activate(&st, w));
    let (d0, t0, h0) = (n(&st, 0, DECK), n(&st, 0, TRASH), n(&st, 0, HAND));
    activate(&mut st, w, 0);
    yes_all(&mut st);
    assert_eq!((n(&st, 0, TRASH), n(&st, 0, DECK), n(&st, 0, HAND)), (t0 - 12, d0 + 12 - 1, h0 + 1));
    check(&st);
}

#[test]
fn a_nonempty_all_buffer_cost_takes_every_card_and_cannot_be_paid_with_none() {
    // 8-3-1-3 and the OP18 Card Q&A: at least one card is required for this cost.
    let g = game(&[ch("TJ-L01", r#"[{"trigger": "activate", "cost": {"life": {"all": true, "nonempty": true, "to": "hand"}}, "actions": [{"block": "draw", "count": 1}]}]"#)]);
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-L01");
    let (l0, h0) = (n(&st, 0, LIFE), n(&st, 0, HAND));
    assert!(l0 >= 2);
    activate(&mut st, w, 0);
    yes_all(&mut st);
    assert_eq!((n(&st, 0, LIFE), n(&st, 0, HAND)), (0, h0 + l0 + 1));
    check(&st);
    assert!(!can_activate(&st, w));
}

#[test]
fn a_replacement_may_be_paid_by_resting_a_character_of_the_opponent() {
    // 8-1-3-4 (replacement), 8-1-3-4-5 (the replacing action must be carried out in full), 4-6 (rest only an active card)
    let g = game(&[
        ch("TJ-P01", r#"[{"trigger": "instead-of-leave", "once_per_turn": "card", "by": "opponent", "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "opponent", "zone": "character"}}]}, "actions": []}]"#),
        act("TJ-P02", r#"[{"block": "remove", "chooser": "self", "filter": {"side": "opponent", "zone": "character", "names": {"any": ["Test TJ-P01"]}}, "pick": {"min": 0, "max": 1}}]"#),
    ]);
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TJ-P02");
    let victim = unit(&mut st, 1, "TJ-P01");
    let other = unit(&mut st, 0, "TC-R01");
    // only active Characters can be rested: with the activating Character and the other one both rested there is no replacement
    st.players[0].zones[CHAR].iter_mut().filter(|c| c.handle == other).for_each(|c| c.rested = true);
    activate(&mut st, k, 0);
    choose(&mut st, victim);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    assert!(!inst(&st, k).rested);
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, victim), Some((1, CHAR)), "replaced: it stays");
    assert!(inst(&st, k).rested, "the opponent's active Character was rested as the replacing action");
    assert!(inst(&st, other).rested);
    check(&st);
    // the once-per-turn replacement is used up; with nothing active to rest it could not be used anyway
    let victim2 = unit(&mut st, 1, "TJ-P01");
    let k2 = unit(&mut st, 0, "TJ-P02");
    st.players[0].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    activate(&mut st, k2, 0);
    choose(&mut st, victim2);
    assert_eq!(where_is(&st, victim2), Some((1, TRASH)), "no replacement: it left the field");
}

#[test]
fn an_extra_turn_is_taken_right_after_this_one_and_the_turn_then_passes_on() {
    // 6-1 (turns pass in order; an effect may add one), 6-2 (a full turn: refresh, draw, DON!!, main, end)
    let g = game(&[act("TJ-X01", r#"[{"block": "extra-turn"}]"#)]);
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-X01");
    let turn0 = st.turn;
    assert_eq!(st.active, 0);
    activate(&mut st, w, 0);
    yes_all(&mut st);
    assert_eq!(st.players[0].extra_turns, 1);
    // the pending extra turn is part of what both players see (saves and replays: the random games below)
    for viewer in 0..2 {
        assert_eq!(st.observe(viewer).view.players[0].extra_turns, 1);
    }
    let h0 = n(&st, 0, HAND);
    end_phase(&mut st);
    yes_all(&mut st);
    assert_eq!(st.active, 0, "the same player goes again");
    assert_eq!(st.turn, turn0 + 1, "a new turn");
    assert_eq!(st.players[0].extra_turns, 0);
    assert_eq!(n(&st, 0, HAND), h0 + 1, "a full turn: the draw happens again");
    end_phase(&mut st);
    yes_all(&mut st);
    assert_eq!(st.active, 1, "then it passes on");
    check(&st);
}

#[test]
fn at_the_end_of_the_turn_don_cards_are_returned_until_the_players_have_as_many_as_the_opponent() {
    // 6-6-1-2 (effects kept for the end of the turn), 8-3-1-6 (the player selects which DON!! cards go back), 3-5 (the DON!! deck)
    let down = r#"{"sum": [{"cards": {"side": "opponent", "zone": "cost-area"}}, {"attached": {"side": "opponent", "zones": ["leader", "character"]}}]}"#;
    let g = game(&[act("TJ-D01", &format!(r#"[{{"block": "add-resources", "count": 5, "rested": true}}, {{"block": "delayed", "actions": [{{"block": "return-resources", "from": "field", "down_to": {down}}}]}}]"#))]);
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-D01");
    dons(&mut st, 0, 3);
    dons(&mut st, 1, 2);
    for _ in 0..5 {
        put(&mut st, 0, 7, "TC-DON");
    }
    activate(&mut st, w, 0);
    yes_all(&mut st);
    let mine = |st: &State| ready_dons(st, 0) + rested_dons(st, 0);
    assert_eq!(mine(&st), 8);
    end_phase(&mut st);
    yes_all(&mut st);
    assert_eq!(st.active, 1, "the turn passed");
    assert_eq!(mine(&st), 2, "returned down to the opponent's number");
    check(&st);
}

#[test]
fn a_rule_of_a_card_makes_the_characters_the_player_plays_enter_rested() {
    // 3-7-5 (a Character enters active unless the text says otherwise), 1-3-1 (the text of a card takes precedence)
    let g = game(&[
        card("TJ-Y01", "Slow stage", "stage", r#"["red"]"#, 1, 0, "[]").replace(r#""effects": []"#, r#""effects": [], "continuous": [{"play_rested": {"kind": "character"}}]"#),
        card("TJ-Y02", "Walker", "character", r#"["red"]"#, 1, 2000, "[]"),
        act("TJ-Y03", r#"[{"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"kind": "character", "side": "self", "zone": "hand"}, "pick": {"min": 0, "max": 1}}]"#),
    ]);
    let mut st = table_in(&g);
    dons(&mut st, 0, 5);
    let a = hand(&mut st, 0, "TJ-Y02");
    play(&mut st, a);
    yes_all(&mut st);
    assert!(!inst(&st, a).rested, "no rule yet: it enters active");
    let stage = put(&mut st, 0, STAGE, "TJ-Y01");
    let b = hand(&mut st, 0, "TJ-Y02");
    play(&mut st, b);
    yes_all(&mut st);
    assert!(inst(&st, b).rested, "played rested by the rule");
    // played by an effect: the same
    let k = unit(&mut st, 0, "TJ-Y03");
    let c = hand(&mut st, 0, "TJ-Y02");
    activate(&mut st, k, 0);
    choose(&mut st, c);
    yes_all(&mut st);
    assert_eq!(where_is(&st, c), Some((0, CHAR)));
    assert!(inst(&st, c).rested, "played rested by an effect too");
    // the rule is the controller's: the other player's Characters enter active
    st.active = 1;
    dons(&mut st, 1, 3);
    let d = hand(&mut st, 1, "TJ-Y02");
    play(&mut st, d);
    yes_all(&mut st);
    assert!(!inst(&st, d).rested);
    let _ = stage;
    check(&st);
}

#[test]
fn two_active_don_cards_given_as_a_cost_make_that_card_unblockable_this_turn() {
    // 6-5-5 (giving DON!!), 8-3-1 (the whole cost or nothing), 10-1-3 ([Blocker]): the card that was given the DON!! cannot be blocked
    let g = game(&[card("TJ-G01", "Event", "event", r#"["red"]"#, 0, 0, r#"[{"trigger": "on-play", "remember_cost": true, "cost": {"choose": [{"block": "give-resource", "count": 1, "each": 2, "active_only": true, "filter": {"side": "self", "zones": ["character", "leader"], "names": {"any": ["Test TJ-H07"]}}}]}, "actions": [{"block": "grant-flag", "flag": "unblockable", "target": "that-card"}]}]"#), card("TJ-H07", "Test TJ-H07", "character", r#"["red"]"#, 2, 3000, "[]")]);
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-H07");
    // one active DON!! card is not enough: the cost is paid in full or the effect does nothing (rule 8-3-1-3)
    dons(&mut st, 0, 1);
    let ev0 = hand(&mut st, 0, "TJ-G01");
    play(&mut st, ev0);
    yes_all(&mut st);
    assert_eq!(inst(&st, w).attached.len(), 0);
    assert!(!has_flag(&st, w, "unblockable"));
    dons(&mut st, 0, 2);
    let ev = hand(&mut st, 0, "TJ-G01");
    play(&mut st, ev);
    yes_all(&mut st);
    assert_eq!(inst(&st, w).attached.len(), 2, "both DON!! cards were given to it");
    assert!(has_flag(&st, w, "unblockable"));
    check(&st);
}

#[test]
fn all_life_cards_trashed_as_a_cost_then_characters_with_different_names_are_played_from_the_deck_or_trash() {
    // 8-3-1, 10-2-1-3 (trashing is not a K.O.), 4-8-1 (up to), 3-1-4 (the deck is searched and then shuffled), 3-7 (playing a Character)
    let g = game(&[
        card("TJ-V01", "Va", "character", r#"["red"]"#, 1, 1000, "[]"),
        card("TJ-V02", "Vb", "character", r#"["red"]"#, 1, 1000, "[]"),
        card("TJ-V03", "Vc", "character", r#"["red"]"#, 1, 1000, "[]"),
        card("TJ-V04", "Event", "event", r#"["red"]"#, 0, 0, r#"[{"trigger": "on-play", "cost": {"life": {"all": true, "nonempty": true, "to": "trash"}}, "actions": [{"block": "move", "chooser": "all", "filter": {"side": "any", "zone": "character"}, "to": "trash"}, {"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"kind": "character", "side": "self", "traits": {"any": ["Crew"]}, "zones": ["deck", "trash"]}, "pick": {"min": 0, "max": 5, "distinct_names": true}}, {"block": "shuffle"}]}]"#),
    ]);
    let mut st = table_in(&g);
    let (mine, theirs) = (unit(&mut st, 0, "TJ-V03"), unit(&mut st, 1, "TJ-V03"));
    let (a1, a2) = (put(&mut st, 0, TRASH, "TJ-V01"), put(&mut st, 0, TRASH, "TJ-V01"));
    let b = put(&mut st, 0, DECK, "TJ-V02");
    let ev = hand(&mut st, 0, "TJ-V04");
    play(&mut st, ev);
    // the first pick offers the cards of the deck and trash; after one "Va" the other "Va" is not offered (different names)
    for _ in 0..30 {
        if purpose(&st) == Some(Purpose::PayCost) {
            say(&mut st, true);
            continue;
        }
        if purpose(&st) != Some(Purpose::Pick) {
            break;
        }
        let opts = card_options(&st);
        let pick = opts.iter().copied().find(|h| [a1, a2, b].contains(h));
        match pick {
            Some(h) => {
                choose(&mut st, h);
                if h == a1 || h == a2 {
                    let other = if h == a1 { a2 } else { a1 };
                    assert!(!card_options(&st).contains(&other), "the same name is not offered twice");
                }
            }
            None => {
                // stop picking
                say(&mut st, false);
                break;
            }
        }
    }
    yes_all(&mut st);
    assert_eq!(n(&st, 0, LIFE), 0, "all Life cards were the cost");
    assert_eq!(where_is(&st, theirs), Some((1, TRASH)));
    assert_ne!(where_is(&st, mine), Some((0, DECK)));
    let on_field = [a1, a2, b].iter().filter(|h| where_is(&st, **h) == Some((0, CHAR))).count();
    assert_eq!(on_field, 2, "one Va and the Vb: two different names");
    let next = hand(&mut st, 0, "TJ-V04");
    play(&mut st, next);
    yes_all(&mut st);
    assert_eq!(where_is(&st, next), Some((0, TRASH)));
    assert_eq!([a1, a2, b].iter().filter(|h| where_is(&st, **h) == Some((0, CHAR))).count(), on_field);
    check(&st);
}

#[test]
fn an_opponents_character_is_placed_face_up_on_either_end_of_their_life_as_a_cost() {
    // 8-3-1 (a cost; a choice among alternatives), 3-10-2-1 (a Life card placed face up is open), 3-1-6 (a card in another area is new)
    let mv = |top: &str| format!(r#"{{"choose": [{{"block": "move", "count": 1, "to": "life", "face_up": true{top}, "filter": {{"side": "opponent", "zone": "character"}}}}]}}"#);
    let g = game(&[ch("TJ-O01", &format!(r#"[{{"trigger": "activate", "cost": {{"either": [{}, {}]}}, "actions": [{{"block": "discard", "count": 1, "who": "opponent"}}]}}]"#, mv(r#", "top": true"#), mv("")))]);
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-O01");
    let foe = unit(&mut st, 1, "TC-R01");
    hand(&mut st, 1, "TC-R01");
    hand(&mut st, 1, "TC-R01");
    assert!(can_activate(&st, w));
    let (l1, h1) = (n(&st, 1, LIFE), n(&st, 1, HAND));
    activate(&mut st, w, 0);
    yes_all(&mut st);
    assert_eq!(where_is(&st, foe), Some((1, LIFE)), "the Character went to its owner's Life");
    assert_eq!(n(&st, 1, LIFE), l1 + 1);
    assert_eq!(n(&st, 1, HAND), h1 - 1, "the opponent trashed a card");
    assert!(inst(&st, foe).face_up, "it lies face up");
    check(&st);
    // with no opposing Character the cost cannot be paid
    let w2 = unit(&mut st, 0, "TJ-O01");
    assert!(!can_activate(&st, w2));
}

#[test]
fn a_card_played_as_the_first_step_must_enter_the_field_for_the_rest_to_happen() {
    // 8-3-1-4 (nothing happens unless the whole cost is done), 3-7 (playing a Character), 4-8-1
    let g = game(&[
        ch("TJ-K01", r#"[{"trigger": "on-play", "actions": [{"block": "may", "actions": [{"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"kinds": ["character", "stage"], "names": {"any": ["Test TJ-K02"]}, "side": "self", "zone": "hand"}, "pick": {"min": 0, "max": 1}}, {"block": "check", "conditions": [{"cond": "that-card-in-play"}]}, {"block": "draw", "count": 1}]}]}]"#),
        ch("TJ-K02", "[]"),
    ]);
    // no such card in the hand: nothing more happens
    let mut st = table_in(&g);
    dons(&mut st, 0, 5);
    let a = hand(&mut st, 0, "TJ-K01");
    let h0 = n(&st, 0, HAND);
    play(&mut st, a);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0 - 1, "no draw");
    // with the card in the hand it is played and the draw follows
    let mut st = table_in(&g);
    dons(&mut st, 0, 5);
    let a = hand(&mut st, 0, "TJ-K01");
    let b = hand(&mut st, 0, "TJ-K02");
    let h0 = n(&st, 0, HAND);
    play(&mut st, a);
    yes_all(&mut st);
    assert_eq!(where_is(&st, b), Some((0, CHAR)));
    assert_eq!(n(&st, 0, HAND), h0 - 2 + 1, "both cards left the hand, one was drawn");
    check(&st);
}

#[test]
fn this_card_and_a_card_of_the_trash_are_placed_at_the_bottom_of_the_deck_and_ordered_together() {
    // 8-3-1, 3-1-7 (the owner orders cards placed together), 3-1-8 (the order is hidden from the other player)
    let g = game(&[ch("TJ-M01", r#"[{"trigger": "activate", "cost": {"move_self": {"to": "deck"}, "choose": [{"block": "move", "count": 1, "to": "deck", "order": true, "filter": {"side": "self", "zone": "trash", "names": {"any": ["Test TJ-M01"]}}}]}, "actions": [{"block": "draw", "count": 1}]}]"#)]);
    let mut st = table_in(&g);
    let w = unit(&mut st, 0, "TJ-M01");
    assert!(!can_activate(&st, w), "no such card in the trash");
    let t = put(&mut st, 0, TRASH, "TJ-M01");
    assert!(can_activate(&st, w));
    let d0 = n(&st, 0, DECK);
    activate(&mut st, w, 0);
    // the two cards are ordered by their owner: one question (the last card needs none)
    let mut asked = 0;
    for _ in 0..6 {
        match purpose(&st) {
            Some(Purpose::BottomOrder) => {
                asked += 1;
                let first = card_options(&st)[0];
                choose(&mut st, first);
            }
            Some(_) => say(&mut st, true),
            None => break,
        }
    }
    assert_eq!(asked, 1);
    // both cards lie at the very bottom of the deck, then one card was drawn from the top
    let deck = &st.players[0].zones[DECK];
    let tail: Vec<Handle> = deck[deck.len() - 2..].iter().map(|c| c.handle).collect();
    assert!(tail.contains(&t) && tail.contains(&w), "both are at the bottom: {tail:?}");
    assert_eq!(n(&st, 0, DECK), d0 + 2 - 1);
    check(&st);
}
