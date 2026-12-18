//! A card in your hand trashed by an effect or a cost is remembered for the turn (`this-turn` event `hand-trashed`), so that a
//! card in hand can get cheaper "during the turn in which" it happens. Original test cards only; rule numbers are from the
//! Comprehensive Rules 1.2.1.

use crate::state::*;
use crate::tests_m7::*;

fn cards() -> Vec<String> {
    vec![
        // During the turn in which a card in your hand is trashed by an effect, give this card in your hand -3 cost.
        r#"{"id": "TG-B01", "name": "Haggler", "kind": "character", "stats": {"cost": 6, "power": 6000}, "colors": ["blue"], "traits": [],
            "continuous": [{"in_hand": true, "cost": -3, "conditions": [{"cond": "this-turn", "event": "hand-trashed", "filter": {"side": "self"}}]}], "text": "test"}"#.to_string(),
        // when played, its owner discards one card
        r#"{"id": "TG-B02", "name": "Sweeper", "kind": "character", "stats": {"cost": 0, "power": 1000}, "colors": ["red"], "traits": [],
            "effects": [{"trigger": "on-play", "actions": [{"block": "discard", "count": 1}]}], "text": "test"}"#.to_string(),
        // [On Play] Your opponent trashes 1 card from their hand.
        r#"{"id": "TG-B03", "name": "Thief", "kind": "character", "stats": {"cost": 0, "power": 1000}, "colors": ["red"], "traits": [],
            "effects": [{"trigger": "on-play", "actions": [{"block": "discard", "count": 1, "who": "opponent"}]}], "text": "test"}"#.to_string(),
        // [On Play] You may trash 1 card from your hand: Draw 1 card.
        r#"{"id": "TG-B04", "name": "Payer", "kind": "character", "stats": {"cost": 0, "power": 1000}, "colors": ["red"], "traits": [],
            "effects": [{"trigger": "on-play", "cost": {"discard": {"count": 1}}, "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#.to_string(),
    ]
}

fn game() -> std::sync::Arc<crate::Game> {
    with_cards(&cards().iter().map(String::as_str).collect::<Vec<_>>())
}

/// Answer every open question: the first card offered, or yes.
fn answer(st: &mut State) {
    for _ in 0..30 {
        let Some(p) = st.prompt.clone() else { return };
        let c = if p.options.contains(&Opt::Yes) { Opt::Yes.choice() } else { p.options[0].choice() };
        st.apply(c).unwrap();
    }
}

/// Answer yes to a "may" and trash `junk` when asked which card.
fn answer_with(st: &mut State, junk: Handle) {
    for _ in 0..30 {
        let Some(p) = st.prompt.clone() else { return };
        if p.options.contains(&Opt::Yes) {
            st.apply(Opt::Yes.choice()).unwrap();
        } else if card_options(st).contains(&junk) {
            choose(st, junk);
        } else {
            st.apply(p.options[0].choice()).unwrap();
        }
    }
}

fn cost_in_hand(st: &State, h: Handle) -> i64 {
    let (o, z, i) = st.locate(h).unwrap();
    st.ctx().stat_as_seen_by(Some(o), o, z, &st.players[o].zones[z][i], 0)
}

#[test]
fn a_card_in_hand_gets_cheaper_and_playable_after_its_owner_trashes_a_hand_card_by_their_own_effect() {
    let mut st = table_in(&game());
    dons(&mut st, 0, 3);
    let haggler = hand(&mut st, 0, "TG-B01");
    assert_eq!(cost_in_hand(&st, haggler), 6);
    assert!(!can_play(&st, haggler));
    let sweeper = hand(&mut st, 0, "TG-B02");
    let junk = hand(&mut st, 0, "TG-B02");
    play(&mut st, sweeper);
    // choose the junk card to trash
    assert_eq!(purpose(&st), Some(Purpose::Discard));
    choose(&mut st, junk);
    answer(&mut st);
    assert_eq!(where_is(&st, junk), Some((0, 2)), "the junk card is in the trash");
    assert_eq!(cost_in_hand(&st, haggler), 3, "6 - 3 during this turn");
    assert!(can_play(&st, haggler));
}

#[test]
fn a_card_trashed_from_your_hand_by_your_opponents_effect_counts_too() {
    let mut st = table_in(&game());
    dons(&mut st, 1, 3);
    let haggler = hand(&mut st, 0, "TG-B01");
    let junk = hand(&mut st, 0, "TG-B02");
    st.active = 1;
    let thief = hand(&mut st, 1, "TG-B03");
    play(&mut st, thief);
    answer_with(&mut st, junk);
    assert_eq!(where_is(&st, junk), Some((0, 2)));
    assert_eq!(cost_in_hand(&st, haggler), 3);
}

#[test]
fn a_trash_paid_as_a_cost_counts_and_the_other_players_hand_does_not() {
    let mut st = table_in(&game());
    let mine = hand(&mut st, 0, "TG-B01");
    let theirs = hand(&mut st, 1, "TG-B01");
    let payer = hand(&mut st, 0, "TG-B04");
    let junk = hand(&mut st, 0, "TG-B02");
    play(&mut st, payer);
    answer_with(&mut st, junk);
    assert_eq!(where_is(&st, junk), Some((0, 2)));
    assert_eq!(cost_in_hand(&st, mine), 3, "a cost is part of an effect");
    assert_eq!(cost_in_hand(&st, theirs), 6, "only the hand of the player who trashed it counts");
}

#[test]
fn nothing_trashed_nothing_cheaper_and_the_record_ends_with_the_turn() {
    let mut st = table_in(&game());
    let haggler = hand(&mut st, 0, "TG-B01");
    assert_eq!(cost_in_hand(&st, haggler), 6);
    let sweeper = hand(&mut st, 0, "TG-B02");
    let junk = hand(&mut st, 0, "TG-B02");
    play(&mut st, sweeper);
    choose(&mut st, junk);
    answer(&mut st);
    assert_eq!(cost_in_hand(&st, haggler), 3);
    // pass the turn: the record is cleared at the turn's end
    for _ in 0..80 {
        if st.active == 1 && st.phase_name() == "main" && st.prompt.is_none() {
            break;
        }
        if st.prompt.is_some() {
            answer(&mut st);
        } else {
            end_phase(&mut st);
        }
    }
    assert_eq!(st.active, 1);
    assert_eq!(cost_in_hand(&st, haggler), 6, "a new turn: the cost is back");
}
