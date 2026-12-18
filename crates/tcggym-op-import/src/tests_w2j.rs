//! the very last missing features. Each test translates a card made up for the test (no real card text) and loads
//! the result into the engine with the One Piece ruleset, which must accept it and mark nothing `needs-block`.

use crate::ability::translate;
use crate::pack::card_json;
use crate::{CardFacts, Translated};
use serde_json::{json, Value};
use std::path::Path;
use tcggym_engine::Game;

fn card(effect: &str, trigger: &str, kind: &str) -> CardFacts {
    serde_json::from_value(json!({"card_id": "X-001", "name": "Synthetic", "card_type": kind, "cost": 3, "life": null, "power": 4000, "counter": 1000,
        "effect_text": effect, "trigger_text": trigger, "attribute": null, "colors": ["Red"], "traits": ["Zork"]})).unwrap()
}

/// Translate and load into the engine; returns the translation (the engine must agree it is playable when the translator does).
fn engine_checked(effect: &str, trigger: &str, kind: &str) -> Translated {
    let c = card(effect, trigger, kind);
    let t = translate(&c);
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |p: &str| std::fs::read_to_string(repo.join(p)).unwrap();
    let files = vec![
        ("ruleset/ruleset.json".to_string(), read("tests/fixtures/onepiece/ruleset/ruleset.json")),
        ("formats/cr-1.2.1.json".to_string(), read("tests/fixtures/onepiece/formats/cr-1.2.1.json")),
        ("manifest.json".to_string(), read("tests/fixtures/onepiece/manifest.json")),
        ("cards/st/DON.json".to_string(), json!({"id": "DON", "name": "DON!!", "kind": "don", "stats": {}, "colors": [], "traits": [], "text": "A resource card.", "verified": null}).to_string()),
        ("cards/x/X-001.json".to_string(), card_json(&c, &t).to_string()),
    ];
    let g = Game::load(&files).unwrap_or_else(|e| panic!("the engine refused the translation: {e}\n{t:?}"));
    let d = g.cards.iter().find(|d| d.id == "X-001").unwrap();
    assert_eq!(t.playable(), d.needs.is_empty(), "the translator and the engine disagree: engine needs {:?}\n{t:?}", d.needs);
    t
}

fn effects(effect: &str, kind: &str) -> Vec<Value> {
    let t = engine_checked(effect, "", kind);
    assert!(t.playable(), "{t:?}");
    t.effects
}

#[test]
fn mixed_word_alternatives_and_an_explicit_trash_source_are_preserved() {
    let phrases = effects("[On Play] Look at 4 cards from the top of your deck; reveal up to 1 <Strike> attribute card or blue Event and add it to your hand. Then, place the rest at the bottom of your deck in any order.", "CHARACTER");
    let takes = &phrases[0]["actions"][0]["filter"];
    assert_eq!(takes["either"], json!([{"attributes": {"any": ["strike"]}}, {"colors": {"any": ["blue"]}, "kind": "event"}]));
    let phrases = effects("[On K.O.] Draw 1 card. Then, add this Character card from your trash to your hand.", "CHARACTER");
    assert_eq!(phrases[0]["actions"][1], json!({"block": "move", "target": "self", "from": "trash", "to": "hand"}));
}

#[test]
fn a_condition_introduced_by_can_activate_stays_optional() {
    let phrases = effects("[On Your Opponent's Attack] [Once Per Turn] This effect can be activated when you have 2 or less Life cards. Draw 2 cards. Then, trash 1 card from the top of your deck.", "CHARACTER");
    assert_eq!(phrases[0]["optional"], true);
    assert_eq!(phrases[0]["once_per_turn"], "card");
    assert_eq!(phrases[0]["actions"].as_array().unwrap().len(), 2);
    assert_eq!(phrases[0]["conditions"].as_array().unwrap().len(), 1);
}

#[test]
fn that_card_tests_read_the_returned_trashed_revealed_and_selected_cards() {
    // rules 2-3, 2-1, 8-4-4: a card compared with the card an earlier step (or the cost) acted on
    let e = effects("[Main] Return 1 of your Characters to the owner's hand, and play up to 1 Character card with a cost of 2 or less from your hand that is a different color than the returned Character.", "EVENT");
    assert_eq!(e[0]["actions"][1]["filter"]["that_card"], json!({"other_colors": true}));
    let e = effects("[Activate: Main] [Once Per Turn] ➁: If you have 5 Characters, return 1 of your Characters to the owner's hand. Then, play up to 1 Character with a cost of 4 or less from your hand that is a different color than the returned Character.", "LEADER");
    assert_eq!(e[0]["actions"][0]["conditions"][0], json!({"cond": "count", "filter": {"side": "self", "zone": "character"}, "op": "==", "value": 5}));
    let e = effects("[Main] You may trash 1 {Zork} type Character card with 4000 power or less from your hand: Play up to 1 Character card with 5000 to 7000 power and the same card name as the trashed card from your trash.", "EVENT");
    assert_eq!((e[0]["remember_cost"].as_bool(), e[0]["actions"][0]["filter"]["that_card"].clone()), (Some(true), json!({"same_name": true})));
    let e = effects("[Activate: Main] [Once Per Turn] You may reveal 1 card with a type including \"Zork\" from your hand: Draw 1 card and place the revealed card at the top of your deck.", "LEADER");
    assert_eq!(e[0]["remember_cost"], json!(true));
    assert_eq!(e[0]["actions"][1], json!({"block": "move", "target": "that-card", "from": "hand", "to": "deck", "top": true}));
    let e = effects("[Activate: Main] [Once Per Turn] You may rest this Character: Choose 1 card from your opponent's hand; your opponent reveals that card. If the revealed card is an Event, place up to 1 card from your opponent's Life area at the bottom of the owner's deck.", "CHARACTER");
    assert_eq!(e[0]["actions"][1]["conditions"][0], json!({"cond": "that-card", "filter": {"kind": "event"}}));
    assert_eq!(e[0]["actions"][1]["actions"][0], json!({"block": "take-life", "count": 1, "to": "deck", "who": "opponent", "up_to": true}));
    let e = effects("[When Attacking] Select up to 1 of your opponent's Characters. If the chosen Character has a cost equal to the number of DON!! cards given to it, K.O. it.", "CHARACTER");
    assert_eq!(e[0]["actions"][1]["conditions"][0]["filter"], json!({"attached_vs": [{"stat": "cost", "op": "=="}]}));
    let e = effects("[On Play] Select up to 2 of your opponent's Characters, and give 1 Character −4000 power and the other −1000 power until the end of your opponent's next turn. Then, K.O. up to 1 of your opponent's Characters with 2000 power or less.", "CHARACTER");
    assert_eq!(e[0]["actions"][1]["actions"][0]["filter"]["that_card"], json!({"not": true}));
    assert_eq!(e[0]["actions"][1]["actions"][0]["duration"], e[0]["actions"][0]["duration"]);
}

#[test]
fn new_events_and_the_revealed_life_cards_cost() {
    // rules 6-5-5-1, 6-3-1, 4-6-2, 11-2-2
    let e = effects("[Your Turn] When this Leader or any of your Characters is given a DON!! card, give up to 1 of your opponent's Characters with a cost of 6 or less −2 cost during this turn.", "LEADER");
    assert_eq!((e[0]["trigger"].as_str(), e[0]["when"].clone()), (Some("on-given"), json!({"side": "self", "kinds": ["leader", "character"]})));
    let e = effects("[Your Turn] [Once Per Turn] When you draw a card outside of your Draw Phase, this Character gains +3000 power during this turn.", "CHARACTER");
    assert_eq!(e[0]["trigger"], "on-draw");
    let e = effects("[Opponent's Turn] [Once Per Turn] When your number of Life cards becomes 0, add 2 cards from the top of your deck to the top of your Life cards. Then, trash 2 cards from your hand.", "CHARACTER");
    assert_eq!(e[0]["trigger"], "on-life-empty");
    let e = effects("When your opponent activates an Event or [Blocker], reveal up to 1 card from the top of your Life cards. This Character gains +2000 power during this turn per 1 cost on the revealed card.", "CHARACTER");
    assert_eq!(e.len(), 2);
    assert_eq!(e[0]["actions"][1]["scale"], json!({"by": {"that_card": "cost"}, "every": 1}));
}

#[test]
fn conditions_on_what_happened_earlier_this_turn() {
    // rules 6-1, 8-5-2, 10-2-1, 7-1-5, 1-3-1
    let e = effects("[Activate: Main] [Once Per Turn] If you have activated an Event with a base cost of 2 or more during this turn, draw 2 cards.", "LEADER");
    assert_eq!(e[0]["conditions"][0]["event"], "activated");
    let e = effects("[Main] You may rest 2 of your DON!! cards: If your opponent's Character has been K.O.'d during this turn, set your Leader [Synthetic] as active.", "EVENT");
    assert_eq!(e[0]["actions"][0]["conditions"][0]["event"], "ko");
    let e = effects("[DON!! x2] [Activate: Main] [Once Per Turn] If this Leader battles your opponent's Character during this turn, set this Leader as active. Then, this Leader cannot attack your opponent's Characters with a base cost of 6 or less during this turn.", "LEADER");
    assert_eq!(e[0]["conditions"][1]["event"], "battled");
    assert_eq!(e[0]["actions"][1]["rule"], "no-attack");
}

#[test]
fn a_cost_returning_cards_from_the_trash_to_the_deck_shuffles_first() {
    // rules 8-3-1, 3-1-7
    let e = effects("[When Attacking] [Once Per Turn] You may return 20 cards from your trash to your deck and shuffle it: This Character gains +10000 power during this battle.", "CHARACTER");
    assert_eq!(e[0]["cost"]["choose"][0]["count"], 20);
    assert_eq!(e[0]["actions"][0], json!({"block": "shuffle"}));
}

#[test]
fn a_union_of_a_kind_and_a_type_in_a_reveal_cost_and_all_life_cards_as_a_cost() {
    // rules 8-3-1, 3-10
    let e = effects("[On Play] You may reveal a total of 3 Event or {Zork} type cards from your hand: Draw 1 card.", "CHARACTER");
    assert_eq!(e[0]["cost"]["choose"][0]["filter"]["either"], json!([{"kind": "event"}, {"traits": {"any": ["Zork"]}}]));
    assert_eq!(e[0]["cost"]["choose"][0]["count"], 3);
    let e = effects("[Counter] You may add all of your Life cards to your hand: Your Leader gains +2000 power during this battle.", "EVENT");
    assert_eq!(e[0]["cost"], json!({"life": {"all": true, "nonempty": true, "to": "hand"}}));
}

#[test]
fn a_named_card_with_enough_power_and_no_other_card_of_a_name() {
    // rule 3-1-2-1
    let t = engine_checked("If you have [Alpha] with 10000 power or more on your field and there are no other [Beta] cards, this Character gains +7000 power.", "", "CHARACTER");
    assert!(t.playable(), "{t:?}");
    assert_eq!(t.continuous[0]["conditions"][1]["filter"]["side"], "any");
    assert_eq!(t.continuous[0]["conditions"][1]["value"], 0);
}

#[test]
fn cr_8_1_3_4_distinguishes_replacement_rest_actions_from_costs() {
    let t = engine_checked("{Zork} type Characters other than your [Alpha] cannot be K.O.'d in battle.", "", "CHARACTER");
    assert!(t.playable(), "{t:?}");
    assert_eq!(t.continuous[0]["filter"]["names"], json!({"not": ["Alpha"]}));
    let e = effects("[Once Per Turn] If this Character would be K.O.'d, you may rest up to 1 of your Characters with a cost of 3 or more other than [Alpha] instead.", "CHARACTER");
    assert_eq!(e[0]["cost"]["choose"][0]["count"], 1);
    let e = effects("[Once Per Turn] If this Character would be K.O.'d in battle, you may rest 1 of your opponent's Characters instead.", "CHARACTER");
    assert!(e[0]["cost"].is_null());
    assert_eq!(e[0]["actions"][0], json!({"block": "rest", "filter": {"side": "opponent", "zone": "character", "rested": false},
        "pick": {"min": 1, "max": 1}}));
}

#[test]
fn cr_10_2_1_translates_a_conditional_battle_end_destruction() {
    let e = effects("At the end of a battle in which this Character battles your opponent's Character with a cost of 2 or less, you may K.O. the opponent's Character you battled with. If you do, K.O. this Character.", "CHARACTER");
    assert_eq!(e[0]["trigger"], "on-battle-end");
    assert_eq!(e[0]["actions"][1]["actions"][0], json!({"block": "remove", "target": "that-card", "require_success": true}));
}

#[test]
fn an_extra_turn_after_placing_all_other_characters_at_the_bottom_of_the_deck() {
    // rules 6-1, 3-1-7
    let e = effects("[On Play] DON!! -10: Place all of your Characters except this Character at the bottom of your deck in any order. Then, take an extra turn after this one.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["other_than_source"], true);
    assert_eq!(e[0]["actions"][1], json!({"block": "extra-turn"}));
}

#[test]
fn don_cards_returned_at_the_end_of_the_turn_until_the_players_have_the_opponents_number() {
    // rules 6-6-1-2, 8-3-1-6
    let e = effects("[Activate: Main] [Once Per Turn] Add up to 4 DON!! cards from your DON!! deck and rest them. Then, at the end of this turn, return DON!! cards from your field to your DON!! deck until you have the same number of DON!! cards on your field as your opponent.", "CHARACTER");
    assert_eq!(e[0]["actions"][1]["actions"][0]["block"], "return-resources");
    assert!(e[0]["actions"][1]["actions"][0]["down_to"].is_object());
}

#[test]
fn characters_played_rested_and_a_don_card_added_with_a_play() {
    // rules 3-7-5, 1-3-1, 3-5
    let t = engine_checked("your character cards are played rested.", "", "STAGE");
    assert!(t.playable(), "{t:?}");
    assert_eq!(t.continuous[0]["play_rested"], json!({"kind": "character"}));
    let e = effects("[Activate: Main] [Once Per Turn] You may rest 3 of your DON!! cards: Add up to 1 DON!! card from your DON!! deck and rest it, and play up to 1 {Zork} type Character card with a cost of 5 or less from your hand.", "STAGE");
    assert_eq!(e[0]["actions"][1]["block"], "play");
}

#[test]
fn giving_several_active_don_cards_to_one_card_as_a_cost_and_that_card_cannot_be_blocked() {
    // rules 6-5-5, 8-3-1
    let e = effects("[Main] You may give 2 active DON!! cards to 1 of your [Alpha]: Your opponent cannot activate [Blocker] when the card given these DON!! cards attacks during this turn.", "EVENT");
    assert_eq!(e[0]["cost"]["choose"][0]["each"], 2);
    assert_eq!(e[0]["remember_cost"], true);
    assert_eq!(e[0]["actions"][0]["flag"], "unblockable");
}

#[test]
fn all_life_cards_trashed_then_characters_trashed_and_played_from_the_deck_or_trash() {
    // rules 8-3-1, 10-2-1-3, 4-8-1
    let e = effects("[Main] You may trash all of your Life cards: If your Leader is [Alpha], trash all Characters and play up to a total of 5 {Zork} type Character cards with different card names from your deck or trash. Then, shuffle your deck.", "EVENT");
    assert_eq!(e[0]["cost"], json!({"life": {"all": true, "nonempty": true, "to": "trash"}}));
    assert_eq!(e[0]["actions"][2]["filter"]["zones"], json!(["deck", "trash"]));
    assert_eq!(e[0]["actions"][2]["pick"]["distinct_names"], true);
}

#[test]
fn a_cost_of_playing_a_named_card_from_the_hand_and_placing_the_opponents_character_in_their_life() {
    // rules 8-3-1-4, 3-10-2-1
    let e = effects("[On Play] You may play 1 [Alpha] from your hand: Draw 1 card.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["block"], "may");
    assert_eq!(e[0]["actions"][0]["actions"][1], json!({"block": "check", "conditions": [{"cond": "that-card-in-play"}]}));
    let e = effects("[On Play] Place 1 of your opponent's Characters with a cost of 2 or less at the top or bottom of your opponent's Life cards face-up: Your opponent trashes 2 cards from their hand.", "CHARACTER");
    assert_eq!(e[0]["cost"]["either"][0]["choose"][0]["top"], true);
}

#[test]
fn this_character_and_a_card_of_the_trash_placed_at_the_bottom_of_the_deck_in_any_order() {
    // rules 8-3-1, 3-1-7
    let e = effects("[Activate: Main] You may place this Character and 1 [Alpha] with 0 power from your trash at the bottom of your deck in any order: Draw 1 card.", "CHARACTER");
    assert_eq!(e[0]["cost"]["move_self"], json!({"to": "deck"}));
    assert_eq!(e[0]["cost"]["choose"][0]["order"], true);
}
