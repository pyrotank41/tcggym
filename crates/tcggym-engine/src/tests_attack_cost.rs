//! Attack reactions with a discard cost. The duration of a stat change is independent
//! of whether the same effect can be activated again (rules 8-3-1, 10-2-13, 10-2-16).
use crate::state::*;
use crate::tests_m7::*;

const HAND: usize = 1;
const TRASH: usize = 2;

const SENTINEL: &str = r#"{"id":"TX-Sentinel","name":"Harbor Sentinel","kind":"character",
    "colors":["red"],"stats":{"cost":4,"power":4000},"text":"Test reaction.",
    "effects":[{"trigger":"on-opponent-attack","cost":{"discard":{"count":1}},
        "actions":[{"block":"set-base","target":"chosen","stat":"power","value":7000,
            "filter":{"side":"self","zone":"leader","trait_contains":["Navy"]},"chooser":"self"}]}]}"#;

fn attack(st: &mut State) {
    let a = unit(st, 0, "TC-R01");
    attack_unit(st, a, leader(st, 1));
}

fn pay(st: &mut State, card: Handle) {
    assert_eq!(purpose(st), Some(Purpose::PayCost));
    say(st, true);
    if purpose(st) == Some(Purpose::CostDiscard) {
        choose(st, card);
    }
    assert_eq!(where_is(st, card), Some((1, TRASH)));
    if purpose(st) == Some(Purpose::Pick) {
        choose(st, leader(st, 1));
    }
}

#[test]
fn a_turn_long_base_change_can_be_paid_again_but_does_not_stack() {
    let mut st = table_in(&with_cards(&[SENTINEL]));
    unit(&mut st, 1, "TX-Sentinel");
    let first = hand(&mut st, 1, "TC-R01");
    let second = hand(&mut st, 1, "TC-R01");
    for card in [first, second] {
        attack(&mut st);
        pay(&mut st, card);
        pass_all(&mut st);
        assert_eq!(power(&st, leader(&st, 1)), 7000);
    }
    attack(&mut st);
    // The referee keeps its recorded cost question. The desktop can safely
    // answer no from the public hand size, with the same result as yes.
    assert_eq!(purpose(&st), Some(Purpose::PayCost));
    let mut declined = st.clone();
    say(&mut declined, false);
    say(&mut st, true);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert_eq!(st.players, declined.players);
    assert_eq!(st.legal_choices(), declined.legal_choices());
}

#[test]
fn a_decline_saves_the_use_and_payment_spends_only_that_copy() {
    let mut limited: serde_json::Value = serde_json::from_str(SENTINEL).unwrap();
    limited["effects"][0]["once_per_turn"] = "card".into();
    let mut st = table_in(&with_cards(&[&limited.to_string()]));
    let a = unit(&mut st, 1, "TX-Sentinel");
    let b = unit(&mut st, 1, "TX-Sentinel");
    let first = hand(&mut st, 1, "TC-R01");
    let second = hand(&mut st, 1, "TC-R01");
    hand(&mut st, 1, "TC-R01");
    attack(&mut st);
    st.apply(Choice::Trigger { card: a, effect: 0 }).unwrap();
    say(&mut st, false);
    pay(&mut st, first);
    pass_all(&mut st);

    attack(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::PayCost), "no order menu for the spent copy");
    assert!(matches!(st.stack.last(), Some(Task::Effect(t)) if t.source == a));
    pay(&mut st, second);
    pass_all(&mut st);
    attack(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Respond), "both spent even with a card left");
    pass_all(&mut st);

    // Both base changes expire. Resolve their order, then pass the other turn.
    end_phase(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::EndPhaseOrder));
    st.apply(Choice::Mode { index: 0 }).unwrap();
    for _ in 0..60 {
        if st.active == 0 && st.phase_name() == "main" { break; }
        end_phase(&mut st);
    }
    assert_eq!(st.turn, 7);
    assert_eq!(power(&st, leader(&st, 1)), 5000);
    attack(&mut st);
    for card in [a, b] {
        assert!(options(&st).contains(&Opt::Trigger { card, effect: 0 }));
    }
}

#[test]
fn a_draw_ordered_first_can_fund_a_waiting_discard() {
    let draw = r#"{"id":"TX-Supply","name":"Supply Boat","kind":"character",
        "colors":["red"],"stats":{"cost":2,"power":2000},"text":"Test draw.",
        "effects":[{"trigger":"on-opponent-attack","actions":[{"block":"draw","count":1}]}]}"#;
    let mut st = table_in(&with_cards(&[SENTINEL, draw]));
    unit(&mut st, 1, "TX-Sentinel");
    let source = unit(&mut st, 1, "TX-Supply");
    attack(&mut st);
    st.apply(Choice::Trigger { card: source, effect: 0 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::PayCost));
    assert_eq!(n(&st, 1, HAND), 1);
    say(&mut st, false);
    assert_eq!(power(&st, leader(&st, 1)), 5000);
}

#[test]
fn a_filtered_discard_does_not_signal_whats_in_hand() {
    let mut filtered: serde_json::Value = serde_json::from_str(SENTINEL).unwrap();
    filtered["effects"][0]["cost"]["discard"]["filter"] = serde_json::json!({"kind":"event"});
    let mut st = table_in(&with_cards(&[&filtered.to_string()]));
    unit(&mut st, 1, "TX-Sentinel");
    let card = hand(&mut st, 1, "TC-R01");
    attack(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::PayCost));
    say(&mut st, true);
    assert_eq!(where_is(&st, card), Some((1, HAND)));
    assert_eq!(power(&st, leader(&st, 1)), 5000);
}

#[test]
fn the_discard_itself_is_a_choice_even_without_a_matching_leader() {
    let mut st = table_in(&with_cards(&[&SENTINEL.replace("Navy", "Crew")]));
    unit(&mut st, 1, "TX-Sentinel");
    let card = hand(&mut st, 1, "TC-R01");
    attack(&mut st);
    pay(&mut st, card);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert_eq!(power(&st, leader(&st, 1)), 5000);
}
