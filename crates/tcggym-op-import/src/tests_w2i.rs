//! the last missing features. Each test translates a card made up for the test (no real card text) and loads the
//! result into the engine with the One Piece ruleset, which must accept it and mark nothing `needs-block`.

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
fn two_events_share_one_once_per_turn_limit() {
    // rule 10-2-13 ([Once Per Turn]): one effect with two events is used once per turn whichever event starts it
    let e = effects("[Your Turn] [Once Per Turn] This effect can be activated when your opponent activates an Event or [Trigger]. If your opponent has 3 or more Life cards, draw 2 cards.", "LEADER");
    assert_eq!(e.len(), 2);
    assert_eq!((e[0]["trigger"].as_str(), e[1]["trigger"].as_str()), (Some("on-card-activated"), Some("on-trigger-activated")));
    assert_eq!(e[1]["when"], json!({"side": "opponent"}));
    assert!(e.iter().all(|x| x["once_group"] == "events" && x["once_per_turn"] == "card" && x["optional"] == true));
    let e = effects("[Opponent's Turn] [Once Per Turn] This effect can be activated when your {Zork} type Character is removed from the field by your opponent's effect or K.O.'d. If you have 4 or less cards in your hand, draw 1 card.", "CHARACTER");
    assert_eq!((e[0]["trigger"].as_str(), e[0]["by"].as_str(), e[1]["trigger"].as_str()), (Some("on-leave"), Some("opponent"), Some("on-ko")));
    let e = effects("[DON!! x2] [Once Per Turn] When you take damage or your Character with 7000 base power or more is K.O.'d, draw 2 cards.", "LEADER");
    assert_eq!((e[0]["trigger"].as_str(), e[1]["trigger"].as_str()), (Some("on-damaged"), Some("on-ko")));
    assert_eq!(e[1]["when"]["base_stats"], json!([{"stat": "power", "op": ">=", "value": 7000}]));
    let e = effects("[On Play] Draw 1 card.\n[Once Per Turn] When your Leader with a type including \"Zork Crew\" attacks or is attacked, you may trash 1 card from your hand to activate this effect. Your Leader gains +2000 power during this battle.", "CHARACTER");
    assert_eq!((e[1]["trigger"].as_str(), e[2]["trigger"].as_str()), (Some("on-own-attack"), Some("on-attacked")));
    assert_eq!(e[1]["when"], json!({"side": "self", "kind": "leader", "trait_contains": ["Zork Crew"]}));
    assert!(e[1]["cost"].is_object() && e[2]["cost"].is_object());
    let e = effects("When this Leader attacks your opponent's Leader, if you have 3 or more Characters with a cost of 7 or more, draw 1 card.\n[Once Per Turn] This effect can be activated when your opponent plays a Character with a base cost of 6 or more, or when your opponent plays a Character using a Character's effect. Your opponent adds 1 card from the top of their Life cards to their hand.", "LEADER");
    assert_eq!(e.len(), 3);
    assert_eq!(e[0]["conditions"][0], json!({"cond": "attack-target", "filter": {"side": "opponent", "zone": "leader"}}));
    assert_eq!(e[2]["by_card"], json!({"side": "any", "kind": "character"}));
}

#[test]
fn events_with_a_destination_or_a_causing_card() {
    // rules 4-11, 8-1-3-1
    let e = effects("[Your Turn] [Once Per Turn] When your opponent's Character is returned to the owner's hand by your effect, look at 4 cards from the top of your deck and place them at the top or bottom of the deck in any order.", "CHARACTER");
    assert_eq!((e[0]["trigger"].as_str(), e[0]["to"].as_str(), e[0]["by"].as_str()), (Some("on-leave"), Some("hand"), Some("self")));
    let e = effects("When this Character becomes rested by your opponent's Character's effect, you may return 2 DON!! cards from your field to your DON!! deck. If you do, set this Character as active.", "CHARACTER");
    assert_eq!(e[0]["by_card"], json!({"side": "opponent", "kind": "character"}));
    assert!(e[0]["cost"].is_object());
    let e = effects("[Your Turn] [Once Per Turn] When a card is trashed from your hand by your [Zork King] Leader's effect, draw 1 card.", "CHARACTER");
    assert_eq!(e[0]["by_card"], json!({"side": "self", "kind": "leader", "names": {"any": ["Zork King"]}}));
    let e = effects("When a card is trashed from your hand by your {Zork} type card's effect, draw cards equal to the number of cards trashed.", "CHARACTER");
    assert_eq!(e[0]["by_card"], json!({"side": "self", "traits": {"any": ["Zork"]}}));
    assert_eq!(e[0]["actions"], json!([{"block": "draw", "count": 1}]));
}

#[test]
fn a_cost_of_two_alternatives() {
    // rule 8-3-1: "trash X or Y" / "trash X or rest Y": the player pays one of them
    let e = effects("[Activate: Main] [Once Per Turn] You may trash 2 cards from your hand or rest 2 of your DON!! cards: Up to 1 of your opponent's rested Characters will not become active in your opponent's next Refresh Phase.", "CHARACTER");
    assert_eq!(e[0]["cost"], json!({"either": [{"discard": {"count": 2}}, {"rest": "cost-area", "amount": 2}]}));
    let e = effects("[When Attacking] You may trash 1 {Zork} type card from your hand or 1 [Zork Ship] from your hand or field: K.O. up to 1 of your opponent's rested Characters.", "CHARACTER");
    assert_eq!(e[0]["cost"]["either"][1]["choose"][0]["filter"]["zones"], json!(["hand", "character", "stage"]));
    let e = effects("[Activate: Main] [Once Per Turn] You may trash 1 of your {Zork} type Characters or 1 card from your hand: Draw 1 card.", "CHARACTER");
    assert_eq!(e[0]["cost"]["either"][1], json!({"discard": {"count": 1}}));
}

#[test]
fn refresh_locks_on_don_cards_and_stages() {
    // rule 6-2-4
    let e = effects("[When Attacking] Up to 2 of your opponent's rested Character or DON!! cards will not become active in your opponent's next Refresh Phase.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["zones"], json!(["character", "cost-area"]));
    let e = effects("[On Play] Up to 1 of your opponent's rested DON!! cards will not become active in your opponent's next Refresh Phase.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["zones"], json!(["cost-area"]));
    let e = effects("[On Play] Up to 1 of your opponent's rested Characters or Stages will not become active in your opponent's next Refresh Phase.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["zones"], json!(["character", "stage"]));
}

#[test]
fn given_don_cards_moved_or_returned() {
    // rules 4-4-2, 6-5-5
    let e = effects("[Activate: Main] [Once Per Turn] Give up to 3 total of your currently given DON!! cards to 1 of your Characters.", "LEADER");
    assert_eq!(e[0]["actions"][0], json!({"block": "move-given", "count": 3, "filter": {"side": "self", "zone": "character"}}));
    let e = effects("[Activate: Main] You may rest this Stage: Give up to 1 of your currently given DON!! cards to 1 of your {Zork} type Characters.", "STAGE");
    assert_eq!(e[0]["actions"][0]["filter"]["traits"], json!({"any": ["Zork"]}));
    let e = effects("[Activate: Main] [Once Per Turn] You may return 3 total of your currently given DON!! cards to your cost area rested: This Character gains [Rush] and +2000 power during this turn.", "CHARACTER");
    assert_eq!(e[0]["cost"], json!({"detach_chosen": 3}));
}

#[test]
fn win_a_tested_self_cost_no_play_by_effects_and_cost_set_to_zero() {
    // rules 1-2-5, 8-3-1, 1-3-1, 4-12
    let e = effects("[Rush]\nWhen your opponent activates an Event, if either you or your opponent has 0 Life cards, you win the game.", "CHARACTER");
    assert_eq!(e[0]["actions"], json!([{"block": "win"}]));
    assert_eq!(e[0]["conditions"][0]["cond"], "any");
    let e = effects("[Activate: Main] You may trash this Character with a cost of 20 or more: Draw 1 card.", "CHARACTER");
    assert_eq!(e[0]["cost"]["move_self"]["test"], json!({"stats": [{"stat": "cost", "op": ">=", "value": 20}]}));
    let t = engine_checked("this card in your hand cannot be played by effects.", "", "CHARACTER");
    assert_eq!(t.flags, vec!["cannot-be-played-by-effects".to_string()]);
    let e = effects("[When Attacking] Set the cost of up to 2 of your opponent's Characters with no base effect to 0 during this turn.", "CHARACTER");
    assert_eq!((e[0]["actions"][0]["stat"].as_str(), e[0]["actions"][0]["to_zero"].as_bool()), (Some("cost"), Some(true)));
}

#[test]
fn attack_limits_and_two_conditions_after_a_leader_type() {
    // rule 1-3-1
    let t = engine_checked("[DON!! x1] [Opponent's Turn] If this Character is rested, your opponent cannot attack any card other than the Character [Zork King].", "", "CHARACTER");
    assert_eq!(t.continuous[0]["attack_only"], json!({"side": "self", "zone": "character", "names": {"any": ["Zork King"]}}));
    let t = engine_checked("this character cannot attack a leader on the turn in which it is played.\n[DON!! x2] This Character gains [Rush].", "", "CHARACTER");
    assert_eq!(t.continuous[0]["attack_not"], json!({"side": "opponent", "zone": "leader"}));
    // a condition on the Leader's type followed by "and ...": both are read (the type test once matched a prefix and dropped the rest)
    let t = engine_checked("If your Leader's type includes \"Zork Crew\" and this Character is rested, your opponent cannot attack any card other than the Character [Zork King].", "", "CHARACTER");
    assert_eq!(t.continuous[0]["conditions"].as_array().unwrap().len(), 2);
    let e = effects("[On Play] If your Leader's type includes \"Zork Crew\" and your opponent has a Character with a cost of 0, give your opponent's Leader -1000 power during this turn.", "CHARACTER");
    assert_eq!(e[0]["conditions"].as_array().unwrap().len(), 2);
}

#[test]
fn a_leaders_rules_of_the_game() {
    // rules 5-1-2, 1-2-1-1-2, 1-3-1
    let t = engine_checked("Under the rules of this game, you cannot include cards with a cost of 6 or more in your deck.\n[Activate: Main] [Once Per Turn] Draw 1 card.", "", "LEADER");
    assert!(t.playable());
    assert_eq!(t.rules, Some(json!({"deck_not": [{"stats": [{"stat": "cost", "op": ">=", "value": 6}]}]})));
    let t = engine_checked("Under the rules of this game, you can only include {Zork} type cards in your deck and when your deck is reduced to 0, you win the game instead of losing.", "", "LEADER");
    assert_eq!(t.rules, Some(json!({"deck_only": {"traits": {"any": ["Zork"]}}, "deck_out": "win"})));
    let t = engine_checked("when your deck is reduced to 0, you win the game instead of losing, according to the rules.", "", "LEADER");
    assert_eq!(t.rules, Some(json!({"deck_out": "win"})));
    let t = engine_checked("under the rules of this game, you do not lose when your deck has 0 cards. you lose at the end of the turn in which your deck becomes 0 cards.\n[Activate: Main] [Once Per Turn] Trash 3 cards from the top of your deck. Then, if your deck has 0 cards, set up to 2 of your Characters as active.", "", "LEADER");
    assert!(t.playable(), "{t:?}");
    assert_eq!(t.rules, Some(json!({"deck_out": "end-of-turn"})));
    let t = engine_checked("Under the rules of this game, your DON!! deck consists of 8 cards.\n[Activate: Main] [Once Per Turn] If it is your second turn or later, draw 1 card.", "", "LEADER");
    assert!(t.playable(), "{t:?}");
    assert_eq!(t.effects[0]["conditions"][0], json!({"cond": "own-turn-number", "op": ">=", "value": 2}));
}

#[test]
fn a_selected_card_played_or_added_to_life_face_up() {
    // rules 4-7, 3-10-2-1, 8-4-4
    let e = effects("[On Play] Select up to 1 {Zork} type Character with a cost of 4 or less from your trash and play it or add it to the top of your Life cards face-up.", "CHARACTER");
    let a = e[0]["actions"].as_array().unwrap();
    assert_eq!((a[0]["block"].as_str(), a[1]["block"].as_str()), (Some("select"), Some("if")));
    assert_eq!(a[1]["actions"][0]["options"][1][0], json!({"block": "move", "target": "that-card", "from": "trash", "to": "life", "top": true, "face_up": true}));
    let e = effects("[Activate: Main] [Once Per Turn] You may rest 1 of your DON!! cards: Select up to 1 {Zork} type card with a cost of 5 or less from your hand and play it or add it to the top of your Life cards face-up.", "LEADER");
    assert!(e[0]["actions"][0]["filter"].get("kind").is_none() && e[0]["actions"][0]["filter"].get("kinds").is_none(), "any card may be selected");
    let branch = &e[0]["actions"][1];
    assert_eq!(branch["conditions"][0], json!({"cond": "that-card", "filter": {"kinds": ["character", "stage"]}}));
    assert_eq!(branch["else"], json!([{"block": "move", "target": "that-card", "from": "hand", "to": "life", "top": true, "face_up": true}]));
}

#[test]
fn two_picks_placed_at_the_bottom_together() {
    // rules 3-1-7, 3-1-8 (open question 44 without "in any order")
    let e = effects("[Main] Place up to 1 of your opponent's Characters with a cost of 3 or less and up to 1 of your opponent's Characters with a cost of 2 or less at the bottom of the owner's deck in any order.", "EVENT");
    assert_eq!((e[0]["actions"][0]["order"].as_bool(), e[0]["actions"][0]["also"]["pick"].clone()), (Some(true), json!({"min": 0, "max": 1})));
    let e = effects("[On Play] You may trash 1 card from your hand: Place up to 1 of your opponent's Characters with 5000 base power or less and up to 1 Character with a base cost of 2 or less at the bottom of the owner's deck.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["also"]["filter"]["side"], "any");
}

#[test]
fn the_next_play_costs_less() {
    // rule 1-3-1
    let e = effects("[Activate: Main] [Once Per Turn] If you have 1 or less Characters, the next time you play a {Zork} type Character card with a cost of 3 or more from your hand during this turn, the cost will be reduced by 1.", "LEADER");
    assert_eq!((e[0]["actions"][0]["rule"].as_str(), e[0]["actions"][0]["amount"].as_i64()), (Some("next-play-cost"), Some(1)));
}

#[test]
fn the_trashed_card_is_tested() {
    let e = effects("[Activate: Main] Trash 1 card from the top of your deck. If the trashed card has a cost of 6 or more, draw 1 card.", "CHARACTER");
    let a = e[0]["actions"].as_array().unwrap();
    assert_eq!(a[0], json!({"block": "mill", "count": 1, "remember": true}));
    assert_eq!(a[1]["conditions"][0]["cond"], "that-card");
}
