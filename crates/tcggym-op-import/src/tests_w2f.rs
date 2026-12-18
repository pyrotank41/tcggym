//! sentences the grammar did not recognise. Each test translates a card made up for the test (no real card
//! text) and loads the result into the engine with the One Piece ruleset, which must accept it and mark nothing `needs-block`.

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

fn playable(effect: &str, kind: &str) -> Vec<Value> {
    let t = engine_checked(effect, "", kind);
    assert!(t.playable(), "{t:?}");
    t.effects
}

#[test]
fn a_deck_search_is_the_engines_find_block() {
    // rule 11-2-1: the found card is revealed as it moves from the deck to the hand; the shuffle is its own block
    let e = playable("[On Play] Reveal up to 1 [Zork Fruit] from your deck and add it to your hand. Then, shuffle your deck.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["block"], "find");
    assert_eq!(e[0]["actions"][1]["block"], "shuffle");
}

fn one_effect(effect: &str) -> Value {
    let e = playable(effect, "CHARACTER");
    assert_eq!(e.len(), 1, "{e:?}");
    e[0].clone()
}

#[test]
fn replacement_effects_of_other_cards_and_any_replacing_action() {
    // rule 8-1-3-4: the watched card (`when`), whose effect (`by`), the replacing action as a cost that must be possible (8-1-3-4-5)
    let e = one_effect("[Once Per Turn] If your {Zork} type Character would be removed from the field by your opponent's effect, you may rest 1 of your cards instead.");
    assert_eq!((e["trigger"].as_str(), e["by"].as_str(), e["once_per_turn"].as_str()), (Some("instead-of-leave"), Some("opponent"), Some("card")));
    assert_eq!(e["when"], json!({"kind": "character", "traits": {"any": ["Zork"]}}));
    assert_eq!(e["cost"]["choose"][0]["block"], "rest");
    let e = one_effect("If this Character would be K.O.'d by an effect, you may trash 1 Event or Stage card from your hand instead.");
    assert_eq!((e["by"].as_str(), e.get("when")), (Some("effect"), None));
    assert_eq!(e["cost"]["discard"]["filter"], json!({"kinds": ["event", "stage"]}));
    let e = one_effect("If your Character with 7000 base power or less would be removed from the field by your opponent's effect, you may give your Leader -2000 power during this turn instead.");
    assert_eq!(e["cost"]["choose"][0]["filter"], json!({"side": "self", "zone": "leader"}));
    let e = one_effect("[Once Per Turn] If this Character would be removed from the field by your opponent's effect, you may give this Character -2000 power during this turn instead.");
    assert_eq!(e["cost"]["choose"][0]["filter"]["only_source"], true);
    let e = one_effect("If your <Wisdom> attribute Character with a cost of 4 or less other than this Character would be K.O.'d by your opponent's effect, you may rest this Character instead.");
    assert_eq!((e["when"]["other_than_source"].as_bool(), e["cost"]["tire_self"].as_bool()), (Some(true), Some(true)));
    let e = one_effect("[DON!! x1] [Opponent's Turn] [Once Per Turn] If your Character with 5000 power or more would be K.O.'d, you may give that Character -1000 power during this turn instead of that Character being K.O.'d.");
    assert_eq!(e["actions"], json!([{"block": "bonus", "stat": "power", "amount": -1000, "target": "that-card"}]));
    assert_eq!(e["conditions"].as_array().unwrap().len(), 2);
    let e = one_effect("If your Character with 8000 base power would be removed from the field by your opponent's effect, you may trash this Character and draw 1 card instead.");
    assert_eq!((e["cost"].clone(), e["actions"][0]["block"].as_str()), (json!({"move_self": {"to": "trash"}}), Some("draw")));
    let e = one_effect("If your {Zork} type Character would be K.O.'d, you may DON!! -1 and rest this Character instead.");
    assert_eq!(e["cost"], json!({"return_chosen": {"count": 1}, "tire_self": true}));
    let e = one_effect("If you have a green Character other than [Zork Captain] that would be removed from the field by your opponent's effect, you may rest this Character instead.");
    assert_eq!(e["when"]["colors"], json!({"any": ["green"]}));
    let e = one_effect("[Once Per Turn] If this Character would leave the field, you may trash 1 card from the top of your Life cards instead. If there is a [Zork King] Character, this effect is negated.");
    assert_eq!(e["conditions"][0]["filter"]["side"], "any");
    let e = one_effect("If this Character would be K.O.'d, you may rest your Leader or 1 [Zork Arena] instead.");
    assert_eq!(e["cost"]["choose"][0]["filter"]["either"][0], json!({"zone": "leader"}));
    let e = one_effect("[Once Per Turn] If your {Zork} type Character other than [Zork Captain] would be removed from the field by your opponent's effect, you may add it to the top of your Life cards face-down instead.");
    assert_eq!(e["actions"][0]["target"], "that-card");
    // E's short form is unchanged
    let e = one_effect("If this Character would be K.O.'d, you may trash 1 card from your hand instead.");
    assert_eq!((e.get("cost"), e["actions"].clone()), (None, json!([{"block": "discard", "count": 1}])));
}

#[test]
fn replacement_sentences_still_blocked() {
    // "By your opponent" includes battle under the provisional reading of question 62.
    let t = engine_checked("If your Character would be removed from the field by your opponent, you may trash 1 card from your hand instead.", "", "CHARACTER");
    assert!(t.playable());
    assert_eq!(t.effects[0]["or"]["trigger"], "instead-of-ko-in-battle");
    // The replacing action still cannot ask to rest up to two.
    let t = engine_checked("If this Character would be K.O.'d, you may rest up to 2 of your Characters instead.", "", "CHARACTER");
    assert!(!t.playable());
}

#[test]
fn a_clause_whose_whole_reading_fails_may_still_be_two_clauses() {
    // "Draw 1 card and this Character gains ...": not one subject "Draw 1 card and this Character"
    let e = one_effect("[On Play] Draw 1 card and this Character gains [Rush] during this turn.");
    assert_eq!(e["actions"].as_array().unwrap().len(), 2);
    let e = one_effect("[Activate: Main] [Once Per Turn] Rest up to 1 of your opponent's Characters with a cost of 2 or less and this Character gains +3000 power during this turn. Then, add 1 card from the top of your Life cards to your hand.");
    assert_eq!(e["actions"].as_array().unwrap().iter().map(|b| b["block"].as_str().unwrap()).collect::<Vec<_>>(), ["rest", "bonus", "take-life"]);
    let e = one_effect("[When Attacking] K.O. up to 1 of your opponent's Characters with a cost of 3 or less, then add up to 1 DON!! card from your DON!! deck and set it as active.");
    assert_eq!(e["actions"][1]["block"], "add-resources");
}

#[test]
fn ranges_totals_and_other_object_tests() {
    let e = one_effect("[On Play] Add up to 1 black Character card with a cost of 3 to 7 other than [Zork] from your trash to your hand.");
    assert_eq!(e["actions"][0]["filter"]["stats"], json!([{"stat": "cost", "op": ">=", "value": 3}, {"stat": "cost", "op": "<=", "value": 7}]));
    let e = one_effect("[On Play] Play up to 1 {Zork} type Character card with 2000 to 5000 power from your hand.");
    assert_eq!(e["actions"][0]["filter"]["stats"][1], json!({"stat": "power", "op": "<=", "value": 5000}));
    // rule 8-4-4-1: up to N different cards of the two areas
    let e = one_effect("[Main] Up to a total of 3 of your Leader and Character cards gain +4000 power during this turn.");
    assert_eq!((e["actions"][0]["pick"].clone(), e["actions"][0]["filter"]["zones"].clone()), (json!({"min": 0, "max": 3}), json!(["character", "leader"])));
    let e = one_effect("[Activate: Main] Give up to 1 of your opponent's 0 cost Characters -3000 power during this turn.");
    assert_eq!(e["actions"][0]["filter"]["stats"], json!([{"stat": "cost", "op": "==", "value": 0}]));
    let e = one_effect("[Activate: Main] Up to 1 of your Characters without an [On Play] effect and with a cost of 8 or less gains [Rush] during this turn.");
    assert_eq!(e["actions"][0]["filter"]["lacks_trigger"], json!(["on-play"]));
    let e = one_effect("[When Attacking] Up to 1 of your Characters with both the {Zork} and {Quux} types gains +1000 power during this turn.");
    assert_eq!(e["actions"][0]["filter"]["traits"], json!({"all": ["Zork", "Quux"]}));
    let e = one_effect("[Once Per Turn] When one of your Characters with the <Wisdom> attribute and without [Blocker] is K.O.'d, draw 1 card.");
    assert_eq!(e["when"]["flags"], json!({"not": ["blocker"]}));
    let e = one_effect("[Counter] K.O. up to 1 of your opponent's Characters with a cost 5 or less.");
    assert_eq!(e["actions"][0]["filter"]["stats"][0]["value"], 5);
}

#[test]
fn two_abilities_printed_on_one_line_are_two_abilities() {
    let t = engine_checked("[On Play] Draw 1 card.[On Your Opponent's Attack] [Once Per Turn] You may trash 1 card from your hand: Draw 1 card.", "", "CHARACTER");
    assert!(t.playable());
    assert_eq!(t.effects.len(), 2);
}

#[test]
fn one_predicate_for_two_subjects_and_other_clause_shapes() {
    let e = one_effect("[On Play] Your Leader and all of your Characters gain +1000 power until the start of your next turn.");
    assert_eq!(e["actions"].as_array().unwrap().len(), 2);
    assert_eq!(e["actions"][1]["chooser"], "all");
    let e = one_effect("[Main] Give your opponent's Leader and all of their Characters -1000 power during this turn.");
    assert_eq!((e["actions"][0]["filter"]["side"].as_str(), e["actions"][1]["filter"]["side"].as_str()), (Some("opponent"), Some("opponent")));
    let e = one_effect("[Counter] Give up to 1 each of your opponent's Leader and Character cards -2000 power during this turn.");
    assert_eq!((e["actions"][0]["filter"]["zone"].as_str(), e["actions"][1]["filter"]["zone"].as_str()), (Some("leader"), Some("character")));
    let e = one_effect("[When Attacking] This Character and up to 1 of your Leader gain +1000 power during this turn.");
    assert_eq!(e["actions"][0]["target"], "self");
    // the player chooses K.O. or rest
    let e = one_effect("[On KO] K.O. or rest up to 1 of your opponent's Characters with a cost of 5 or less.");
    assert_eq!(e["actions"][0]["block"], "choose");
    // rule 10-2-1-3: trashed, not K.O.'d
    let e = one_effect("[When Attacking] Trash up to 1 of your opponent's Characters with 4000 power or less.");
    assert_eq!((e["actions"][0]["block"].as_str(), e["actions"][0]["to"].as_str()), (Some("move"), Some("trash")));
    // rule 3-10-2: the top Life card
    let e = one_effect("[Activate: Main] You may add 1 card from your Life area to your hand: This Character gains [Rush] during this turn.");
    assert_eq!(e["cost"]["life"]["from"], "top");
    let e = one_effect("[On Play] If your opponent has 8 or more cards in their hand, they trash 3 cards from their hand.");
    assert_eq!(e["actions"][0], json!({"block": "discard", "count": 3, "who": "opponent"}));
    let e = one_effect("[Activate: Main] Set up to 1 of your Characters as active. It gains +1000 power during this turn.");
    assert_eq!(e["actions"][1]["target"], "that-card");
    let e = one_effect("[Activate: Main] [Once Per Turn] You can trash 1 {Zork} type card from your hand: Set up to 2 of your DON!! cards as active.");
    assert!(e["cost"]["discard"].is_object());
    let t = engine_checked("", "[Trigger] K.O. up to 1 of your opponent's Characters with a cost of 2 or less and add this card to your hand.", "CHARACTER");
    assert!(t.playable());
    assert_eq!(t.effects[0]["actions"][1], json!({"block": "move", "chooser": "all", "filter": {"side": "self", "zones": ["resolving", "life"], "only_source": true}, "to": "hand"}));
    // "trash up to 1 of your opponent's Life cards" is not a Character trashed
    let e = one_effect("[Activate: Main] Trash up to 1 of your opponent's Life cards.");
    assert_eq!(e["actions"][0]["block"], "take-life");
}

#[test]
fn conditions_inside_an_effect() {
    // rules 4-10-1, 4-10-2: a failed "if" stops what follows it (a `check`)
    let e = one_effect("[On Block] Draw 1 card if you have 4 or less cards in your hand. Then, this Character gains +3000 power during this battle.");
    assert_eq!(e["actions"].as_array().unwrap().iter().map(|b| b["block"].as_str().unwrap()).collect::<Vec<_>>(), ["check", "draw", "bonus"]);
    let e = one_effect("[On Play] Rest up to 1 of your opponent's Characters with a cost of 2 or less and, if you don't have [Zork], play up to 1 [Zork] from your hand.");
    assert_eq!(e["actions"][1]["block"], "check");
    // one wording or the other: an `if` with an `else`
    let e = one_effect("[Main] Choose up to 1 of your opponent's Characters with a cost of 3 or less and K.O. it. If you have 12 or more cards in your trash, choose up to 1 of your opponent's Characters with a cost of 5 or less instead of a Character with a cost of 3 or less.");
    assert_eq!(e["actions"][0]["block"], "if");
    assert_eq!(e["actions"][0]["else"][0]["filter"]["stats"][0]["value"], 3);
}

#[test]
fn continuous_texts_of_two_parts() {
    let t = engine_checked("If you have 3 or more Events in your trash, this Character gains +3000 power and +2 cost.", "", "CHARACTER");
    assert_eq!(t.continuous.len(), 2);
    let t = engine_checked("[DON!! x2] [Opponent's Turn] If you have a Character with a cost of 7 or more, this Character cannot be K.O.'d by your opponent's effects and gains +1000 power.", "", "CHARACTER");
    assert_eq!((t.continuous.len(), t.continuous[0]["conditions"].as_array().unwrap().len()), (2, 3));
    let t = engine_checked("[DON!! x2] All of your Characters gain +2 cost. If you have a Character with a cost of 9 or more, this Leader gains +3000 power.", "", "LEADER");
    assert_eq!(t.continuous[1]["conditions"].as_array().unwrap().len(), 2, "the second sentence has its own condition");
    let t = engine_checked("If you have 7 or more cards in your trash, this Character gains +1000 power, and all of your Characters with a type including \"Zork\" gain +2 cost.", "", "CHARACTER");
    assert_eq!(t.continuous[1]["stat"], "cost");
    let t = engine_checked("[Your Turn] If you have 1 or less Life cards, your [Zork King] and all your Characters with a type including \"Zork\" gain +2000 power.", "", "STAGE");
    assert_eq!(t.continuous.len(), 1);
    assert_eq!(t.continuous[0]["filter"]["either"].as_array().unwrap().len(), 2);
    let t = engine_checked("All of your Characters with both the {Zork} and {Quux} types gain [Rush] and +1000 power.", "", "LEADER");
    assert_eq!((t.continuous[0]["flag"].as_str(), t.continuous[1]["stat"].as_str()), (Some("rush"), Some("power")));
}

#[test]
fn this_effect_can_be_activated_when() {
    // an event trigger the player may decline (open question 63)
    let e = one_effect("[DON!! x1] [Once Per Turn] This effect can be activated when your opponent attacks. Give up to 1 of your opponent's Leader or Character cards -1000 power during this turn.");
    assert_eq!((e["trigger"].as_str(), e["optional"].as_bool()), (Some("on-opponent-attack"), Some(true)));
    let e = one_effect("This effect can be activated at the start of your turn. Draw 1 card.");
    assert_eq!(e["trigger"], "start-of-turn");
    let e = one_effect("[DON!! x1] [Once Per Turn] This effect can be activated when your opponent's Character attacks. If that Character has the <Slash> attribute, this Character gains +3000 power during this battle.");
    assert_eq!(e["when"]["attributes"], json!({"any": ["slash"]}));
    let e = one_effect("This effect can be activated when this Character is rested by your opponent's effect. Draw 2 cards.");
    assert_eq!((e["trigger"].as_str(), e["by"].as_str()), (Some("on-rested"), Some("opponent")));
    let e = one_effect("[DON!! x2] [Your Turn] [Once Per Turn] Draw 1 card when your opponent activates an Event.");
    assert_eq!((e["trigger"].as_str(), e.get("optional")), (Some("on-card-activated"), None));
    let e = one_effect("[Your Turn] [Once Per Turn] You may trash 3 cards from your hand: When your opponent's Character is K.O.'d, set this Leader as active.");
    assert_eq!((e["trigger"].as_str(), e["cost"].clone()), (Some("on-ko"), json!({"discard": {"count": 3}})));
}

#[test]
fn hands_damage_two_picks_and_that_character() {
    let e = one_effect("[End of Your Turn] Trash cards from your hand until you have 6 cards in your hand.");
    assert_eq!(e["actions"][0], json!({"block": "discard-to", "keep": 6}));
    let e = one_effect("[Counter] Draw cards so that you have 2 cards in your hand.");
    assert_eq!(e["actions"][0], json!({"block": "draw-to", "keep": 2}));
    let e = one_effect("[On Play] Then, you and your opponent trash cards from your hands until you each have 4 cards in your hands.");
    assert_eq!(e["actions"][0]["who"], "each-player");
    let e = one_effect("[On KO] You may deal 1 damage to your opponent.");
    assert_eq!(e["actions"][0], json!({"block": "damage", "amount": 1, "who": "opponent"}));
    let e = one_effect("[On Play] Return up to 1 Character with a cost of 6 or less and up to 1 Character with a cost of 2 or less to the owner's hand.");
    assert_eq!(e["actions"].as_array().unwrap().len(), 2);
    let e = one_effect("[When Attacking] Rest up to 1 of your opponent's Characters and that Character will not become active in your opponent's next Refresh Phase.");
    assert_eq!(e["actions"][1]["target"], "that-card");
    let e = one_effect("[On Your Opponent's Attack] Change the target of that attack to this Leader or to one of your {Zork} type Character cards.");
    assert_eq!((e["actions"][0]["block"].as_str(), e["actions"][1]["block"].as_str()), (Some("select"), Some("retarget")));
    let e = one_effect("[Main] K.O. up to 1 of your opponent's Characters with a cost of 0 or your opponent's Stages with a cost of 2 or less.");
    assert_eq!(e["actions"][0]["filter"]["zones"], json!(["character", "stage"]));
    let e = one_effect("[On Play] Set up to 2 of your {Zork} type Characters and your Leader as active.");
    assert_eq!(e["actions"].as_array().unwrap().len(), 2);
}


#[test]
fn smaller_shapes_of_the_last_batch() {
    let t = engine_checked("[Your Turn] If you have [Zork A] and [Zork B] in your trash, this Character gains +2000 power.", "", "CHARACTER");
    let c = t.continuous[0]["conditions"].as_array().unwrap();
    assert!(c[1..].iter().all(|x| x["filter"]["zone"] == "trash"), "both names in the trash: {c:?}");
    let e = one_effect("[Activate: Main] If your Leader has the {Zork} type, and this Character was played on this turn, K.O. up to 1 of your opponent's Characters with a base cost of 4 or less.");
    assert_eq!(e["conditions"].as_array().unwrap().len(), 2);
    let t = engine_checked("If your Leader has the {Zork} type, you have 3 or less Life cards and your opponent has 5 or more rested cards, give this card in your hand -3 cost.", "", "CHARACTER");
    assert_eq!(t.continuous[0]["conditions"].as_array().unwrap().len(), 3);
    let t = engine_checked("[Your Turn] If you have 14 or more cards in your trash, your Leader gains +3000 power.", "", "CHARACTER");
    assert!(t.playable(), "a part after the condition that is not a condition is the effect");
    let e = one_effect("[On Play] Play up to 1 {Zork} type Character with a cost of 5 or less from your trash. The Character played with this effect gains [Rush] during this turn.");
    assert_eq!(e["actions"][1], json!({"block": "grant-flag", "flag": "rush", "target": "that-card"}));
    let e = one_effect("[On Play] Play up to 1 each of [Zork A], [Zork B], and [Zork C] with a cost of 2 from your hand.");
    assert_eq!(e["actions"].as_array().unwrap().len(), 3);
    let e = one_effect("[Counter] Draw 1 card and none of your Characters can be K.O.'d during this turn.");
    assert_eq!(e["actions"][1]["chooser"], "all");
    let e = one_effect("[Activate: Main] You may add 1 of your Characters with a cost of 3 or more and 7000 power or more to the top of your Life cards face-up: Draw 1 card.");
    assert_eq!(e["cost"]["choose"][0]["face_up"], true);
}

#[test]
fn a_character_rested_by_your_effect() {
    let e = one_effect("[DON!! x1] [Your Turn] [Once Per Turn] If a Character is rested by your effect, draw 2 cards and trash 1 card from your hand.");
    assert_eq!((e["trigger"].as_str(), e["by"].as_str(), e["when"].clone()), (Some("on-rested"), Some("self"), json!({"side": "any", "kind": "character"})));
}

#[test]
fn a_cost_that_gives_an_active_don() {
    let e = one_effect("[Main] You may give 1 active DON!! card to 1 of your [Zork King]: Draw 1 card.");
    assert_eq!(e["cost"]["choose"][0]["block"], "give-resource");
    assert_eq!(e["cost"]["choose"][0]["active_only"], true);
    // two cards to one unit: the unit must be able to take both (2)
    let t = engine_checked("[Main] You may give 2 active DON!! cards to 1 of your [Zork King]: Draw 1 card.", "", "EVENT");
    assert!(t.playable());
    assert_eq!(t.effects[0]["cost"]["choose"][0]["each"], 2);
}
