//! Five more starter-deck wordings the importer had never seen (ST31 to ST38), on invented cards: each wording must translate into
//! blocks the engine loads, with nothing blocked. The invented names and types stand in for the real ones.

use crate::tests_w3m::playable;
use serde_json::json;

#[test]
fn a_power_change_for_every_typed_card_on_your_field_is_one_choice_with_a_scaled_amount() {
    let (card, _) = playable("[On Play] For every {Zork} type card on your field, give up to 1 of your opponent's Characters \u{2212}2000 power during this turn.", "", "CHARACTER");
    let b = &card.effects[0]["actions"][0];
    assert_eq!(b["block"], "bonus");
    assert_eq!(b["amount"], -2000);
    assert_eq!(b["pick"], json!({"min": 0, "max": 1}));
    assert_eq!(b["filter"], json!({"side": "opponent", "zone": "character"}));
    // rule 3-1-2: the field; a DON!! card has no type, so the Leader, Character and Stage areas hold every card that can count
    assert_eq!(b["scale"], json!({"by": {"cards": {"side": "self", "zones": ["character", "leader", "stage"], "traits": {"any": ["Zork"]}}}, "every": 1}));
    assert!(b.get("duration").is_none(), "during this turn");
}

#[test]
fn a_play_from_hand_of_a_card_that_has_a_name_or_an_attribute() {
    let (card, _) = playable("[On Play] If your Leader has the <Slash> attribute, play up to 1 Character card with a cost of 4 or less that is either [Alpha] or has the <Slash> attribute from your hand.", "", "CHARACTER");
    let e = &card.effects[0];
    assert_eq!(e["conditions"][0], json!({"cond": "count", "filter": {"attributes": {"any": ["slash"]}, "side": "self", "zone": "leader"}, "op": ">=", "value": 1}));
    let play = &e["actions"][0];
    assert_eq!(play["block"], "play");
    assert_eq!(play["filter"]["kind"], "character");
    assert_eq!(play["filter"]["zone"], "hand");
    assert_eq!(play["filter"]["stats"], json!([{"stat": "cost", "op": "<=", "value": 4}]));
    assert_eq!(play["filter"]["either"], json!([{"names": {"any": ["Alpha"]}}, {"attributes": {"any": ["slash"]}}]), "one of the two, never both");
    assert_eq!(play["pick"], json!({"min": 0, "max": 1}));
}

#[test]
fn a_rush_against_characters_under_a_leader_condition() {
    let (card, _) = playable("If your Leader has the <Strike> attribute, this Character gains [Rush: Character].\n(Reminder.)\n[On Play] Draw 1 card.", "", "CHARACTER");
    assert_eq!(card.continuous, vec![json!({"conditions": [{"cond": "count", "filter": {"attributes": {"any": ["strike"]}, "side": "self", "zone": "leader"}, "op": ">=", "value": 1}], "flag": "rush-character"})]);
    assert!(card.flags.is_empty(), "not printed: only while the condition holds");
}

#[test]
fn life_cards_turned_at_the_top_or_the_bottom_pay_for_a_new_attack_target_and_a_given_don() {
    let (card, _) = playable("[On Your Opponent's Attack] [Once Per Turn] You may turn 1 card from the top or bottom of your Life cards face-down: Change the target of the attack to your [Alpha] with 6000 base power or more.\n[Activate: Main] [Once Per Turn] You may turn 1 card from the top or bottom of your Life cards face-up: Give up to 1 rested DON!! card to your Leader.", "", "CHARACTER");
    let (a, b) = (&card.effects[0], &card.effects[1]);
    assert_eq!(a["trigger"], "on-opponent-attack");
    assert_eq!(a["once_per_turn"], "card");
    assert_eq!(a["cost"], json!({"turn_life": {"count": 1, "face_up": false, "from": "top-or-bottom"}}));
    assert_eq!(a["actions"][0], json!({"block": "select", "chooser": "self", "pick": {"min": 1, "max": 1},
        "filter": {"side": "self", "zones": ["character", "leader"], "names": {"any": ["Alpha"]}, "base_stats": [{"stat": "power", "op": ">=", "value": 6000}]}}));
    assert_eq!(a["actions"][1], json!({"block": "retarget", "target": "that-card"}));
    assert_eq!(b["trigger"], "activate");
    assert_eq!(b["cost"], json!({"turn_life": {"count": 1, "face_up": true, "from": "top-or-bottom"}}));
    assert_eq!(b["actions"][0]["block"], "give-resource");
    assert_eq!(b["actions"][0]["filter"], json!({"side": "self", "zone": "leader"}));
}

#[test]
fn the_top_only_turn_cost_is_unchanged() {
    let (card, _) = playable("[Activate: Main] You may turn 1 card from the top of your Life cards face-up: Draw 1 card.", "", "CHARACTER");
    assert_eq!(card.effects[0]["cost"], json!({"turn_life": {"count": 1, "face_up": true}}));
}

#[test]
fn a_hand_cost_then_a_leader_type_check_makes_this_character_the_new_target() {
    let (card, _) = playable("[Rush] (Reminder.)\n[On Your Opponent's Attack] [Once Per Turn] You may trash 1 card from your hand: If your Leader has the {Zork} type, make this Character the new target of the attack.", "", "CHARACTER");
    let e = &card.effects[0];
    assert_eq!(e["cost"], json!({"discard": {"count": 1}}));
    assert_eq!(e["actions"][0], json!({"block": "check", "conditions": [{"cond": "count", "filter": {"side": "self", "traits": {"any": ["Zork"]}, "zone": "leader"}, "op": ">=", "value": 1}]}));
    assert_eq!(e["actions"][1], json!({"block": "select", "chooser": "self", "pick": {"min": 1, "max": 1}, "filter": {"side": "self", "zone": "character", "only_source": true}}));
    assert_eq!(e["actions"][2], json!({"block": "retarget", "target": "that-card"}));
    assert_eq!(card.flags, vec!["rush".to_string()]);
}
