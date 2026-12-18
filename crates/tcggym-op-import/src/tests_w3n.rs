//! The final provisional readings on invented cards, as accepted by the pack loader.

use crate::tests_w3m::playable;
use serde_json::json;

#[test]
fn question_23_preserves_both_the_condition_and_the_grouped_play() {
    // 2-10-3, 3-1-2-1, 8-4-4, 8-4-6.
    let (card, _) = playable("If you only have Characters without a Counter, this card in your hand has a +1000 Counter.\n[On Play] Draw 2 cards and play up to 2 {Workshop} type cards with different card names and a total cost of 7 or less from your hand.", "", "CHARACTER");
    let counter = &card.continuous[0];
    assert_eq!(counter["after_continuous"], true);
    assert_eq!(counter["conditions"][0]["right"]["cards"]["zone"], "character");
    assert_eq!(counter["conditions"][0]["left"]["cards"]["stats"][0]["stat"], "counter");
    assert_eq!(counter["conditions"][1], json!({"cond": "compare", "left": {"cards":{"side":"self","zone":"character"}}, "op": ">", "right": {"value": 0}}));
    let play = &card.effects[0]["actions"][1];
    assert_eq!(play["together"], true);
    assert_eq!(play["pick"], json!({"min": 0, "max": 2, "distinct_names": true, "total": {"stat": "cost", "max": 7}}));
}

#[test]
fn questions_38_and_47_keep_distinct_invocation_and_reveal_steps() {
    // 8-4-2, 10-2-3-1-1, 10-1-5-3, 11-2-1.
    let (card, _) = playable("[Activate: Main] Activate up to 1 {Workshop} type Event with a base cost of 4 or less from your hand.", "[Trigger] Reveal up to 1 {Workshop} type card other than [Tinkerer] from your hand. Activate the [Trigger] effect of the revealed card.", "CHARACTER");
    assert_eq!(card.effects[0]["actions"][0]["block"], "invoke");
    assert_eq!(card.effects[0]["actions"][0]["filter"]["base_stats"][0]["value"], 4);
    assert_eq!(card.effects[1]["actions"][0]["block"], "reveal");
    assert_eq!(card.effects[1]["actions"][1], json!({"block": "invoke", "taken": true}));
    let (card, _) = playable("[On Play] Reveal up to 1 {Workshop} type Character card from your hand and add it to the top of your Life cards face-down.", "", "CHARACTER");
    assert_eq!(card.effects[0]["actions"][0]["reveal"], true);
    assert_ne!(card.effects[0]["actions"][0]["face_up"], true);
}

#[test]
fn question_39_preserves_private_order_in_costs_and_whole_hand_effects() {
    // 3-1-7, 3-1-8, 8-3-1.
    let (card, _) = playable("[Activate: Main] You may place this Stage and 1 card from your hand at the bottom of your deck in any order: Draw 1 card.", "", "STAGE");
    let cost = &card.effects[0]["cost"];
    assert_eq!(cost["move_self"]["to"], "deck");
    assert_eq!(cost["choose"][0]["private"], true);
    assert_eq!(cost["choose"][0]["order"], true);
    let (card, _) = playable("[When Attacking] You may place all cards in your hand at the bottom of your deck in any order. If you do, draw cards equal to the number you placed at the bottom of your deck.", "", "CHARACTER");
    let actions = &card.effects[0]["actions"][0]["actions"];
    assert_eq!(actions[0]["chooser"], "all");
    assert_eq!(actions[0]["remember_count"], true);
    assert_eq!(actions[1]["amount"], json!({"number": true}));
}
