//! Six starter-deck cards the importer had never seen (wordings of ST31 to ST34), on invented cards: each wording must translate
//! into blocks the engine loads, with nothing blocked. The invented names and types stand in for the real ones.

use crate::tests_w3m::playable;
use serde_json::json;

#[test]
fn a_rush_with_two_don_and_a_draw_then_play_from_hand_other_than_itself() {
    let (card, _) = playable("[DON!! x3] This Character gains [Rush].\n(Reminder.)\n[On Play] Draw 1 card and play up to 1 {Zork} type Character card with a cost of 4 or less other than [Alpha] from your hand.", "", "CHARACTER");
    assert_eq!(card.continuous[0]["flag"], "rush");
    assert_eq!(card.continuous[0]["conditions"][0], json!({"cond": "attached", "op": ">=", "value": 3}));
    let play = &card.effects[0]["actions"][1];
    assert_eq!(card.effects[0]["actions"][0], json!({"block": "draw", "count": 1}));
    assert_eq!(play["block"], "play");
    assert_eq!(play["filter"]["zone"], "hand");
    assert_eq!(play["filter"]["names"], json!({"not": ["Alpha"]}));
    assert_eq!(play["filter"]["stats"][0], json!({"stat": "cost", "op": "<=", "value": 4}));
    assert_eq!(play["pick"], json!({"min": 0, "max": 1}));
}

#[test]
fn a_stage_that_searches_and_gives_a_rested_don_to_a_named_card() {
    let (card, _) = playable("[On Play] Look at 5 cards from the top of your deck; reveal up to 1 {Zork} type card and add it to your hand. Then, place the rest at the bottom of your deck in any order.\n[Activate: Main] You may rest this Stage: Give up to 1 rested DON!! card to 1 of your [Alpha] cards.", "", "STAGE");
    assert_eq!(card.effects[0]["actions"][0]["block"], "look-top");
    assert_eq!(card.effects[0]["actions"][0]["order_rest"], true);
    assert_eq!(card.effects[1]["trigger"], "activate");
    assert_eq!(card.effects[1]["cost"], json!({"tire_self": true}));
    assert_eq!(card.effects[1]["actions"][0]["block"], "give-resource");
    assert_eq!(card.effects[1]["actions"][0]["filter"]["names"], json!({"any": ["Alpha"]}));
}

#[test]
fn a_cost_of_resting_a_leader_of_an_attribute_or_one_don() {
    let (card, _) = playable("[On Play] You may rest your <Slash> attribute Leader or 1 of your DON!! cards: Draw 3 cards and trash 2 cards from your hand.", "", "CHARACTER");
    let cost = &card.effects[0]["cost"]["either"];
    assert_eq!(cost[0]["choose"][0]["filter"], json!({"attributes": {"any": ["slash"]}, "side": "self", "zone": "leader"}));
    assert_eq!(cost[1], json!({"amount": 1, "rest": "cost-area"}));
    assert_eq!(card.effects[0]["actions"][0], json!({"block": "draw", "count": 3}));
    assert_eq!(card.effects[0]["actions"][1], json!({"block": "discard", "count": 2}));
}

#[test]
fn a_draw_and_a_cannot_be_rested_status_by_base_cost() {
    let (card, _) = playable("[On Play] Draw 1 card and up to 1 of your opponent's Characters with a base cost of 5 or less cannot be rested until the end of your opponent's next End Phase.", "", "CHARACTER");
    let flag = &card.effects[0]["actions"][1];
    assert_eq!(flag["flag"], "cannot-be-rested");
    assert_eq!(flag["duration"], "end-phase-of-opponent-turn");
    assert_eq!(flag["filter"]["base_stats"][0], json!({"stat": "cost", "op": "<=", "value": 5}));
    assert_eq!(flag["filter"]["side"], "opponent");
}

#[test]
fn a_hand_cost_that_depends_on_a_hand_card_trashed_by_an_effect_this_turn() {
    let (card, _) = playable("During the turn in which a card in your hand is trashed by an effect, give this card in your hand \u{2212}2 cost.\n[Blocker] (Reminder.)", "", "CHARACTER");
    assert_eq!(card.continuous.len(), 1);
    assert_eq!(card.continuous[0], json!({"conditions": [{"cond": "this-turn", "event": "hand-trashed", "filter": {"side": "self"}}], "cost": -2, "in_hand": true}));
    assert_eq!(card.flags, vec!["blocker".to_string()]);
}

#[test]
fn a_don_minus_and_a_hand_trash_are_one_cost_for_a_life_gain_and_a_base_power_of_zero() {
    let (card, _) = playable("[On Play] DON!! \u{2212}4, you may trash 1 card from your hand: Add up to 1 card from the top of your deck to the top of your Life cards. Then, up to 1 of your opponent's Characters' base power becomes 0 during this turn.", "", "CHARACTER");
    let e = &card.effects[0];
    assert_eq!(e["cost"], json!({"discard": {"count": 1}, "return_chosen": {"count": 4}}));
    assert_eq!(e["actions"][0], json!({"block": "add-to-damage", "count": 1, "from": "deck", "up_to": true}));
    assert_eq!(e["actions"][1]["block"], "set-base");
    assert_eq!(e["actions"][1]["value"], 0);
    assert_eq!(e["actions"][1]["filter"], json!({"side": "opponent", "zone": "character"}));
}
