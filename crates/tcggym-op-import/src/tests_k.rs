//! translations the audit found wrong. Each test translates a card made up for the test (no real card text)
//! and loads the result into the engine with the One Piece ruleset, which must accept it.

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

// ---------------------------------------------------------------------------------------------
// Cause A: "{X} type or <Y> attribute" / "{X} type or a type including ..." are alternatives, not both tests at once.

#[test]
fn a_type_or_an_attribute_is_a_union_with_the_other_tests_on_top() {
    // rule 2-5 (a card's types) and 2-4 (attributes): the card passes the type test or the attribute test
    let e = effects("[On Play] If you have 2 or less Characters, play up to 1 {Zork} type or <Slash> attribute Character card with a cost of 4 or less other than [Quux] from your hand rested.", "CHARACTER");
    let f = &e[0]["actions"][0]["filter"];
    assert_eq!(f["either"], json!([{"traits": {"any": ["Zork"]}}, {"attributes": {"any": ["slash"]}}]));
    assert!(f.get("traits").is_none() && f.get("attributes").is_none(), "{f}");
    assert_eq!((f["kind"].as_str(), f["names"].clone()), (Some("character"), json!({"not": ["Quux"]})));
    assert_eq!(f["stats"], json!([{"stat": "cost", "op": "<=", "value": 4}]));
    // the other way round, and several words on each side
    let e = effects("[On Play] Play up to 1 <Slash> or <Strike> attribute or {Zork} or {Quux} type Character card from your hand.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["either"], json!([{"attributes": {"any": ["slash", "strike"]}}, {"traits": {"any": ["Zork", "Quux"]}}]));
}

#[test]
fn a_type_or_a_type_including_a_word_is_a_union() {
    // rule 2-5: "a type including" tests the words of the card's types; the two tests are alternatives
    let e = effects("[On Play] Your Leader with the {Zork} type or a type including \"Quux\" gains [Unblockable] during this turn.", "CHARACTER");
    let f = &e[0]["actions"][0]["filter"];
    assert_eq!(f["either"], json!([{"traits": {"any": ["Zork"]}}, {"trait_contains": ["Quux"]}]));
    assert_eq!((f["zone"].as_str(), f["side"].as_str()), (Some("leader"), Some("self")));
    assert!(f.get("traits").is_none() && f.get("trait_contains").is_none(), "{f}");
    let e = effects("[On Play] Play up to 1 a type including \"Quux\" or <Slash> attribute Character card from your hand.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["either"], json!([{"trait_contains": ["Quux"]}, {"attributes": {"any": ["slash"]}}]));
}

#[test]
fn a_union_beside_another_word_test_stays_untranslated() {
    // exact or nothing: a further type, attribute or name test could belong to one alternative only, so it is not read
    for text in [
        "[On Play] Play up to 1 {Zork} type or <Slash> attribute Character card with a type including \"Quux\" from your hand.",
        "[On Play] Play up to 1 {Zork} type or <Slash> attribute red Character card from your hand.",
        "[On Play] Play up to 1 {Zork} type or <Slash> attribute Character card [Quux] from your hand.",
    ] {
        let t = translate(&card(text, "", "CHARACTER"));
        assert!(!t.playable(), "{text}: {:?}", t.effects);
    }
}

#[test]
fn conditions_on_a_leader_with_a_type_or_an_attribute_stay_alternatives() {
    // rules 2-4, 2-5: "If your Leader has the {X} type or the <Y> attribute" holds when either does
    let e = effects("[On Play] If your Leader has the {Zork} type or the <Strike> attribute, draw 1 card.", "CHARACTER");
    let c = &e[0]["conditions"][0];
    assert_eq!(c["cond"], "any");
    assert_eq!(c["of"].as_array().map(|a| a.len()), Some(2));
}

// ---------------------------------------------------------------------------------------------
// Cause B: "your [Name] cards" on the field (no kind word) includes the Stage area where the action can act on a Stage.

#[test]
fn a_named_card_of_the_field_in_a_cost_or_a_condition_reaches_the_stage_area() {
    // rule 3-1-2: Leader, Character and Stage areas are the areas of the field a card can be in
    let e = effects("[Activate: Main] [Once Per Turn] You may rest 1 of your [Quux] cards: If your Leader has the {Zork} type, this Character gains +4000 power during this turn.", "CHARACTER");
    assert_eq!(e[0]["cost"]["choose"][0]["filter"]["zones"], json!(["character", "leader", "stage"]));
    let e = effects("[Main] If you have 2 or more {Zork} type cards, draw 1 card.", "EVENT");
    assert_eq!(e[0]["conditions"][0]["filter"]["zones"], json!(["character", "leader", "stage"]));
    // a kind word names the areas itself
    let e = effects("[Activate: Main] You may rest 1 of your Characters: Draw 1 card.", "CHARACTER");
    assert_eq!(e[0]["cost"]["choose"][0]["filter"]["zone"], "character");
}

#[test]
fn a_set_active_of_named_cards_reaches_the_stage_but_a_power_bonus_or_a_given_don_does_not() {
    // 3-1-2, 6-5-5-1: a Stage can be set active, but it has no power and no DON!! card is given to it
    let e = effects("[On Play] Set up to 1 of your [Quux] cards as active.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["zones"], json!(["character", "leader", "stage"]));
    let e = effects("[On Play] Up to 1 of your [Quux] cards gains +1000 power during this turn.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["filter"]["zones"], json!(["character", "leader"]));
}

// ---------------------------------------------------------------------------------------------
// Cause D: "set up to N DON!! as active" / "rest up to N of your opponent's DON!!" ask how many (rule 4-8-1).

#[test]
fn set_and_rest_up_to_n_don_ask_how_many_but_exact_numbers_do_not() {
    let e = effects("[On Play] Set up to 3 of your DON!! cards as active.", "CHARACTER");
    assert_eq!(e[0]["actions"][0], json!({"block": "ready-resources", "count": 3, "up_to": true}));
    let e = effects("[On Play] Set 2 of your DON!! cards as active.", "CHARACTER");
    assert_eq!(e[0]["actions"][0], json!({"block": "ready-resources", "count": 2}));
    let e = effects("[Main] Rest up to 1 of your opponent's DON!! cards.", "EVENT");
    assert_eq!(e[0]["actions"][0], json!({"block": "rest-resources", "count": 1, "who": "opponent", "up_to": true}));
    // "all" is all: no question
    let e = effects("[When Attacking] Set all of your DON!! cards as active.", "CHARACTER");
    assert_eq!(e[0]["actions"][0], json!({"block": "ready-resources", "count": 1000}));
    // the other places the shape is read
    let e = effects("[On Play] Set this Character or up to 1 of your DON!! cards as active.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["options"][1][0], json!({"block": "ready-resources", "count": 1, "up_to": true}));
    let e = effects("[On Play] Set up to 1 of your {Zork} type Characters and up to 1 of your DON!! cards as active.", "CHARACTER");
    assert_eq!(e[0]["actions"][1], json!({"block": "ready-resources", "count": 1, "up_to": true}));
}

#[test]
fn the_how_many_question_replaces_the_as_many_as_possible_assumption() {
    // the assumption is kept only for what is still an assumption (giving DON!! cards, open question 4)
    let t = engine_checked("[On Play] Set up to 3 of your DON!! cards as active.", "", "CHARACTER");
    assert!(!t.assumptions.contains("up-to-don-count-as-many-as-possible"), "{:?}", t.assumptions);
}
