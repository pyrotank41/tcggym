//! the final sweep. Each test translates a card made up for the test (no real card text) and loads the result
//! into the engine with the One Piece ruleset, which must accept it and mark nothing `needs-block`.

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

fn actions(effect: &str) -> Vec<Value> {
    let e = effects(effect, "CHARACTER");
    assert_eq!(e.len(), 1, "{e:?}");
    e[0]["actions"].as_array().unwrap().clone()
}

#[test]
fn any_number_of_cards_and_amounts_for_every_card() {
    // rule 4-8-1 (any number: 0 up to as many as there are), 8-1-4-1 (the amount is fixed when given)
    let a = actions("[When Attacking] You may trash any number of {Zork} type cards from your hand. This Character gains +3000 power during this battle for every card trashed.");
    assert_eq!(a[0]["pick"], json!({"min": 0, "max": 60, "count": true}));
    assert_eq!(a[1]["scale"], json!({"by": {"number": true}, "every": 1}));
    let a = actions("[Main] You may K.O. any number of your {Zork} type Characters with a cost of 3 or less. Your Leader gains an additional +2000 power during this turn for every Character K.O.'d.");
    assert_eq!((a[0]["block"].as_str(), a[1]["scale"]["by"].clone()), (Some("remove"), json!({"number": true})));
    let a = actions("[On Your Opponent's Attack] You may trash any number of Event or Stage cards from your hand. Your Leader or 1 of your Characters gains +3000 power during this battle for every card trashed.");
    assert_eq!(a[1]["pick"], json!({"min": 1, "max": 1}));
    let a = actions("[On Your Opponent's Attack] You may rest any number of your DON!! cards. For every DON!! card rested this way, this Leader or up to 1 of your {Zork} type Characters gains +2000 power during this battle.");
    assert_eq!(a[0]["filter"], json!({"side": "self", "zone": "cost-area", "rested": false}));
    assert_eq!(a[1]["filter"]["either"][0], json!({"zone": "leader"}));
    // "for every card trashed" with nothing counted before stays blocked
    let t = engine_checked("[On Play] This Character gains +1000 power during this turn for every card trashed.", "", "CHARACTER");
    assert!(!t.playable());
}

#[test]
fn the_same_number_and_the_whole_hand_returned() {
    let a = actions("[When Attacking] Trash up to 4 cards from your hand. Trash the same number of cards from the top of your deck as you did from your hand.");
    assert_eq!((a[0]["pick"]["count"].clone(), a[1].clone()), (json!(true), json!({"block": "mill", "amount": {"number": true}})));
    let a = actions("[When Attacking] Draw a card for each of your {Zork} type Characters. Then, trash the same number of cards from your hand.");
    assert_eq!(a[0]["block"], "set-number");
    assert_eq!(a[2], json!({"block": "discard", "amount": {"number": true}}));
    let a = actions("[When Attacking] Return all cards in your hand to your deck and shuffle your deck. Then, draw cards equal to the number you returned to your deck.");
    assert_eq!(a.iter().map(|b| b["block"].as_str().unwrap()).collect::<Vec<_>>(), vec!["set-number", "move", "shuffle", "draw"]);
    let a = actions("[When Attacking] Your opponent returns all cards in their hand to their deck and shuffles their deck. Then, your opponent draws 4 cards.");
    assert_eq!(a[0]["filter"], json!({"side": "opponent", "zone": "hand"}));
}

#[test]
fn when_this_leader_attacks_or_is_attacked_is_two_events() {
    let e = effects("When this Leader attacks or is attacked, you may trash any number of Event cards from your hand. This Leader gains +3000 power during this battle for every card trashed.", "LEADER");
    assert_eq!(e.iter().map(|x| x["trigger"].as_str().unwrap()).collect::<Vec<_>>(), vec!["on-attack", "on-attacked"]);
    let e = effects("When this Leader attacks or is attacked, you may trash any number of Event or Stage cards from your hand. This Leader gains +4000 power during this battle for every card trashed.", "LEADER");
    assert_eq!(e[1]["trigger"], "on-attacked-after-redirect");
}

fn continuous(effect: &str, kind: &str) -> Vec<Value> {
    let t = engine_checked(effect, "", kind);
    assert!(t.playable(), "{t:?}");
    t.continuous
}

#[test]
fn base_values_set_by_continuous_effects() {
    // rules 4-9-2, 4-9-2-1
    let c = continuous("[Opponent's Turn] Your {Zork} type Leader's base power becomes 7000.", "CHARACTER");
    assert_eq!(c[0]["set_base"], json!({"stat": "power", "value": 7000}));
    assert_eq!(c[0]["filter"], json!({"side": "self", "zone": "leader", "traits": {"any": ["Zork"]}}));
    let c = continuous("[Your Turn] If you have 10 or more cards in your trash, set the base power of all of your {Zork} type Characters to 7000.", "CHARACTER");
    assert_eq!(c[0]["conditions"].as_array().unwrap().len(), 2);
    let c = continuous("[Opponent's Turn] If you have 6 or less cards in your hand, this Character's base power becomes the same as your Leader's base power.", "CHARACTER");
    assert_eq!(c[0]["set_base"]["copy"], "own-leader");
    let c = continuous("[Opponent's Turn] All of your [Zork Lord] cards' base power and this Character's base power become 6000.", "CHARACTER");
    assert_eq!(c.len(), 2);
    let c = continuous("[Opponent's Turn] The base power of your active [Zork Lord] Leader with 3 or more DON!! cards given becomes 7000.", "CHARACTER");
    assert_eq!(c[0]["filter"]["attached_count"], json!({"op": ">=", "value": 3}));
    let c = continuous("apply each of the following effects based on the number of cards in your trash:\n• If there are 12 or more cards, this Character's base power becomes 8000 and it gains +4 cost.\n• If you have 18 or more cards, during your opponent's turn, your Leader's base power becomes 6000.\n• If you have 25 or more cards, this Character gains +2000 power.", "CHARACTER");
    assert_eq!(c.len(), 4);
    let c = continuous("apply each of the following effects based on this Character's power:\n• If it has 7000 power or more, this Character gains [Rush].\n• If it has 9000 power or more, this Character gains [Banish].", "CHARACTER");
    assert_eq!(c.len(), 2);
    let e = effects("[On Play] Your monocolored Leader's base power becomes 6000 until the end of your opponent's next End Phase.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["multicolored"], false);
}

#[test]
fn counters_and_costs_of_cards_in_the_hand() {
    // rule 2-8-2: the text says it works on cards in the hand
    let c = continuous("[Your Turn] All Character cards in your hand without a Counter have a +3000 Counter.", "CHARACTER");
    assert_eq!(c[0]["filter"]["base_stats"], json!([{"stat": "counter", "op": "==", "value": 0}]));
    assert_eq!((c[0]["stat"].as_str(), c[0]["amount"].as_i64()), (Some("counter"), Some(3000)));
    let c = continuous("[Your Turn] All Stage cards in your hand have a +4000 Counter.", "CHARACTER");
    assert_eq!(c[0]["filter"], json!({"side": "self", "zone": "hand", "kind": "stage"}));
    let c = continuous("The counter of all of your Character cards with 7000 power in your hand becomes +3000.", "CHARACTER");
    assert_eq!(c[0]["set_base"], json!({"stat": "counter", "value": 3000}));
    let c = continuous("[DON!! x1] Give blue Events in your hand -1 cost.", "CHARACTER");
    assert_eq!(c[0]["cost"], -1);
    let c = continuous("[Your Turn] The cost of playing {Zork} type Character cards with a cost of 2 or more from your hand will be reduced by 1.", "CHARACTER");
    assert_eq!(c[0]["filter"]["stats"], json!([{"stat": "cost", "op": ">=", "value": 2}]));
}

#[test]
fn different_card_names_totals_and_two_named_cards() {
    let a = actions("[On Play] Play up to 3 {Zork} type Character cards with different card names from your hand.");
    assert_eq!(a[0]["pick"], json!({"min": 0, "max": 3, "distinct_names": true}));
    let a = actions("[Main] You may rest 6 of your DON!! cards: If you have 5 {Zork} type Characters with different card names, set your Leader and all of your Characters as active.");
    assert_eq!(a[0]["conditions"][0]["left"]["names"]["traits"], json!({"any": ["Zork"]}));
    let a = actions("[Counter] Up to 1 of your {Zork} type Leader or Character cards gains +5000 power during this battle. Then, if you have [Zork A] and [Zork B] Characters with 6000 base power, draw 1 card.");
    assert_eq!(a[1]["conditions"].as_array().unwrap().len(), 2);
    let a = actions("[Activate: Main] Trash all of your Characters and play up to 5 {Zork} type Character cards with 5000 power and different card names from your trash.");
    assert_eq!(a[0]["chooser"], "all");
}

#[test]
fn the_opponent_may_and_totals_over_picks() {
    let a = actions("[On Play] Your opponent may trash 1 card from the top of their Life cards. If they do not, give up to 1 of your opponent's Leader or Character cards -2000 power during this turn.");
    assert_eq!((a[0]["block"].as_str(), a[0]["chooser"].as_str()), (Some("may"), Some("opponent")));
    assert_eq!(a[0]["else"][0]["block"], "bonus");
    let a = actions("[When Attacking] K.O. up to 3 of your opponent's Characters with a total power of 7000 or less.");
    assert_eq!(a[0]["pick"]["total"], json!({"stat": "power", "max": 7000}));
    let a = actions("[When Attacking] K.O. your opponent's Characters with a total cost of 7 or less.");
    assert_eq!(a[0]["pick"], json!({"min": 0, "max": 60, "total": {"stat": "cost", "max": 7}}));
}

#[test]
fn qa_op15_p4_r5_and_qa_op17_p10_r1_allow_partial_hand_discard() {
    let blocks = actions("[On Play] Your opponent may trash 3 cards from their hand. If they do not, draw 2 cards.");
    let gate = &blocks[0];
    assert_eq!(gate["conditions"][0]["value"], 3);
    assert_eq!(gate["actions"][0]["actions"][0]["block"], "discard");
    assert_eq!(gate["actions"][0]["else"][0]["block"], "draw");
    assert_eq!(gate["else"][0]["chooser"], "opponent");
    assert_eq!(gate["else"][0]["conditions"][0]["value"], 0);
    assert_eq!(gate["else"][0]["actions"][0]["block"], "discard");
    assert_eq!(gate["else"][1]["block"], "draw");
}

#[test]
fn official_qa_searches_use_the_right_alternatives_and_shared_tests() {
    let stage = actions("[On Play] Look at 6 cards from the top of your deck; reveal up to a total of 3 Stage cards or {Clockmakers} type cards and add them to your hand. Then, trash the rest.");
    assert_eq!(stage[0]["filter"], json!({"either": [{"kind": "stage"}, {"traits": {"any": ["Clockmakers"]}}]}));
    let colored = actions("[On Play] Look at 3 cards from the top of your deck; reveal up to 1 purple Event or up to 1 Character card with a cost of 2 or more and add it to your hand. Then, trash the rest.");
    assert_eq!(colored[0]["filter"], json!({"colors": {"any": ["purple"]}, "either": [{"kind": "event"}, {"kind": "character", "stats": [{"op": ">=", "stat": "cost", "value": 2}]}]}));
}

#[test]
fn qa_op02_p3_r5_shared_continuous_bonus_is_not_two_stacking_bonuses() {
    let translated = engine_checked("[Your Turn] Your [Clockwright] and all your Characters with a type including \"Tinker\" gain +3000 power.", "", "STAGE");
    assert!(translated.playable(), "{translated:?}");
    assert_eq!(translated.continuous.len(), 1);
    assert_eq!(translated.continuous[0]["amount"], 3000);
    assert_eq!(translated.continuous[0]["filter"]["either"].as_array().unwrap().len(), 2);
}

#[test]
fn qa_op05_p4_r6_whole_group_bottom_placement_is_ordered() {
    let blocks = actions("[On Play] Place all Characters with a cost of 4 or less at the bottom of the owner's deck. Then, draw 1 card.");
    assert_eq!((blocks[0]["chooser"].as_str(), blocks[0]["order"].as_bool()), (Some("all"), Some(true)));
    assert_eq!(blocks[1]["block"], "draw");
}


#[test]
fn smaller_shapes_of_the_final_sweep() {
    // two clauses joined by "and then"; "draw card(s) so that"
    let a = actions("[On Play] Draw card(s) so that you have 3 cards in your hand and then play up to 1 blue {Zork} type Character card with a cost of 6 or less from your hand.");
    assert_eq!((a[0]["block"].as_str(), a[1]["block"].as_str()), (Some("draw-to"), Some("play")));
    // the place written before the tests of a played card; a cost compared with a DON!! count
    let a = actions("[On Play] Play up to 1 [Zork Lord] from your hand with a cost of 3 or more that is equal to or less than the number of DON!! cards on your opponent's field.");
    assert_eq!(a[0]["filter"]["stats"].as_array().unwrap().len(), 2);
    // a wider K.O. limit under a condition (an `if` with an `else`), and a choice instead of a draw under a condition
    let a = actions("[Main] K.O. up to 1 of your opponent's Characters with a cost of 3 or less. If you have a Character with a cost of 7 or more, you may select your opponent's Character with a cost of 5 or less instead.");
    assert_eq!((a[0]["block"].as_str(), a[0]["actions"][0]["filter"]["stats"][0]["value"].as_i64()), (Some("if"), Some(5)));
    let a = actions("[When Attacking] If you have a total of 5 or less cards in your Life area and hand, draw 1 card. If you have a Character with a cost of 7 or more, you may add up to 1 card from the top of your deck to the top of your Life cards instead of drawing 1 card.");
    assert_eq!(a[0]["actions"][0]["block"], "choose");
    // two extra names
    let t = engine_checked("Under the rules of this game, also treat this card's name as [Zork A] and [Zork B].", "", "CHARACTER");
    assert_eq!(t.also_names, vec!["Zork A".to_string(), "Zork B".to_string()]);
    // you may rest ... If you do, ...; the opponent must place; a status for the selected card; one pick among a Leader and Characters
    let a = actions("[Main] Draw 1 card. Then, you may rest 1 of your Characters with a cost of 2 or more. If you do, rest up to 1 of your opponent's Characters with a cost of 4 or less.");
    assert_eq!(a[1]["block"], "may");
    let e = effects("[Once Per Turn] When your opponent activates an Event, your opponent must place 1 card from their hand at the bottom of their deck.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["chooser"], "opponent");
    let a = actions("[Main] Up to 1 of your {Zork} type Characters gains +5000 power during this turn. Then, the selected Character will not become active in your next Refresh Phase.");
    assert_eq!(a[1], json!({"block": "grant-flag", "flag": "stays-rested", "duration": "owner-next-refresh", "target": "that-card"}));
    let a = actions("[On Play] Your opponent's rested Leader or up to 1 of your opponent's Characters other than [Zork Lord] cannot attack until the end of your opponent's next End Phase.");
    assert_eq!(a[0]["filter"]["either"][0], json!({"zone": "leader", "rested": true}));
    let a = actions("[Main] Select up to 1 of your {Zork} type Leader or Character cards and that card gains +3000 power during this turn. Then, if the selected card attacks during this turn, your opponent cannot activate [Blocker].");
    assert_eq!(a[2]["flag"], "unblockable");
    // a keyword and a scaled cost; Characters of both players with either cost
    let c = continuous("If your Leader has the {Zork} type, this Character gains [Blocker] and +1 cost for every 4 cards in your trash.", "CHARACTER");
    assert_eq!(c[1]["scale"]["every"], 4);
    let c = continuous("If your Leader is [Zork Lord], all Characters with a cost of 3 or 4 cannot attack.", "CHARACTER");
    assert_eq!(c[0]["filter"]["side"], "any");
    // a played Character with no base effect, or with a [Trigger]
    let e = effects("[Once Per Turn] When you play a Character with no base effect from your hand, if you have 2 or less Characters, set up to 1 of your DON!! cards as active.", "CHARACTER");
    assert_eq!((e[0]["when"]["no_text"].as_bool(), e[0]["from"].as_str()), (Some(true), Some("hand")));
    // a choice whose option is a top-or-bottom choice of the same player: the options are flattened
    let a = actions("[Main] Choose one:\n• K.O. up to 1 of your opponent's Characters with a cost of 2 or less.\n• Place up to 1 of your opponent's Characters with a cost of 3 or less at the top or bottom of their Life cards face-up.\nThen, if you have a {Zork} type Character, draw 1 card.");
    assert_eq!(a[0]["options"].as_array().unwrap().len(), 3);
    // "haven't drawn a card using this Leader's effect during this turn" after a draw: once per turn
    let e = effects("[DON!! x2] When you activate an Event, you may draw 1 card if you have 5 or less cards in your hand and haven't drawn a card using this Leader's effect during this turn.", "LEADER");
    assert_eq!(e[0]["once_per_turn"], "card");
}

#[test]
fn cards_leaving_a_life_area() {
    let e = effects("[DON!! x2] [Your Turn] [Once Per Turn] When a card is removed from your opponent's Life cards, draw 2 cards and trash 2 cards from your hand.", "CHARACTER");
    assert_eq!((e[0]["trigger"].as_str(), e[0]["when"]["side"].as_str()), (Some("on-life-left"), Some("opponent")));
    let e = effects("[Your Turn] [Once Per Turn] When a card is added to your hand from your Life, this Character gains +1000 power during this turn.", "CHARACTER");
    assert_eq!(e[0]["to"], "hand");
    let e = effects("[Your Turn] When a card is removed from your or your opponent's Life cards, draw 2 cards. Then, you cannot draw cards using your own effects during this turn.", "LEADER");
    assert_eq!(e[0]["actions"][1], json!({"block": "player-rule", "rule": "no-draw"}));
}

#[test]
fn battles_and_their_ends() {
    let e = effects("[DON!! x2] When this Character battles and K.O.'s your opponent's Character, draw 1 card and trash 1 card from your hand.", "CHARACTER");
    assert_eq!(e[0]["trigger"], "on-battle-ko");
    let e = effects("[Your Turn] At the end of a battle in which this Character battles your opponent's Character with a cost of 3 or less, place the opponent's Character you battled with at the bottom of the owner's deck.", "CHARACTER");
    assert_eq!((e[0]["trigger"].as_str(), e[0]["actions"][1]["target"].as_str()), (Some("on-battle-end"), Some("that-card")));
    let e = effects("[DON!! x3] At the end of a battle in which this Character battles your opponent's Character, you may K.O. the opponent's Character you battled with. If you do, K.O. this Character.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["block"], "may");
}

#[test]
fn the_top_life_card_revealed_and_played() {
    let a = actions("[Activate: Main] You may trash this Character: Reveal 1 card from the top of your Life cards. If that card is a [Zork Lord] with a cost of 6, you may play that card. If you do, up to 1 of your Leader gains +1000 power until the end of your opponent's next turn.");
    assert_eq!(a[0], json!({"block": "reveal-top", "count": 1, "remember": true, "from": "life"}));
    assert_eq!(a[2]["block"], "may");
}

#[test]
fn protections_and_refresh_locks() {
    let c = continuous("[DON!! x1] This Character cannot be rested by your opponent's Leader and Character effects and gains [Blocker].", "CHARACTER");
    assert_eq!(c[0]["vs"], json!({"side": "opponent", "kinds": ["leader", "character"]}));
    let c = continuous("If your Leader has the {Zork} type, all of your opponent's Characters cannot be removed from the field by your effects.", "CHARACTER");
    assert_eq!(c[0]["filter"]["side"], "opponent");
    let c = continuous("If your Leader is [Zork Lord], all Characters with a cost of 5 or less do not become active in your and your opponent's Refresh Phases.", "STAGE");
    assert_eq!(c[0]["flag"], "stays-rested");
}

#[test]
fn a_look_that_adds_a_card_face_up_to_life() {
    let a = actions("[Activate: Main] Look at 5 cards from the top of your deck and add up to 1 Character card with a cost of 5 to the top of your Life cards face-up. Then, place the rest at the bottom of your deck in any order.");
    assert_eq!((a[0]["to"].as_str(), a[0]["face_up"].as_bool()), (Some("life"), Some(true)));
}

#[test]
fn swapping_base_power() {
    let a = actions("[Main] Select 2 of your opponent's Characters with 7000 base power or less. Swap the base power of the selected Characters with each other during this turn.");
    assert_eq!((a[0]["copy"].as_str(), a[0]["pick"].clone()), (Some("each-other"), json!({"min": 2, "max": 2})));
}

#[test]
fn a_revealed_deck_card_placed_at_the_bottom_only_when_the_if_holds() {
    // rules 4-10-1, 4-10-2: a failed "if" also stops the "then" part
    let a = actions("[When Attacking] Reveal 1 card from the top of your deck. If the revealed card is a Character card with 5000 power or more, this Character gains +2000 power during this turn. Then, place the revealed card at the bottom of your deck.");
    assert_eq!(a.iter().map(|b| b["block"].as_str().unwrap()).collect::<Vec<_>>(), vec!["reveal-top", "check", "move", "bonus"]);
}
