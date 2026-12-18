//! the provisional readings and the pieces of the card data corrections. Each test translates a card made up for the
//! test (no real card text) and loads the result into the engine with the One Piece ruleset, which must accept it and mark nothing
//! `needs-block`.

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

/// Translate and load into the engine; the engine must agree with the translator on whether the card is playable.
fn engine_checked(effect: &str, trigger: &str, kind: &str) -> (Translated, Value) {
    let c = card(effect, trigger, kind);
    let t = translate(&c);
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |p: &str| std::fs::read_to_string(repo.join(p)).unwrap();
    let j = card_json(&c, &t);
    let files = vec![
        ("ruleset/ruleset.json".to_string(), read("tests/fixtures/onepiece/ruleset/ruleset.json")),
        ("formats/cr-1.2.1.json".to_string(), read("tests/fixtures/onepiece/formats/cr-1.2.1.json")),
        ("manifest.json".to_string(), read("tests/fixtures/onepiece/manifest.json")),
        ("cards/st/DON.json".to_string(), json!({"id": "DON", "name": "DON!!", "kind": "don", "stats": {}, "colors": [], "traits": [], "text": "A resource card.", "verified": null}).to_string()),
        ("cards/x/X-001.json".to_string(), j.to_string()),
    ];
    let g = Game::load(&files).unwrap_or_else(|e| panic!("the engine refused the translation: {e}\n{t:?}"));
    let d = g.cards.iter().find(|d| d.id == "X-001").unwrap();
    assert_eq!(t.playable(), d.needs.is_empty(), "the translator and the engine disagree: engine needs {:?}\n{t:?}", d.needs);
    (t, j)
}

pub(super) fn playable(effect: &str, trigger: &str, kind: &str) -> (Translated, Value) {
    let (t, j) = engine_checked(effect, trigger, kind);
    assert!(t.playable(), "{t:?}");
    (t, j)
}

#[test]
fn corrections_are_applied_before_translating_and_fail_loudly() {
    let dir = std::env::temp_dir().join(format!("tcggym-w3m-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("cards")).unwrap();
    let c = serde_json::to_string(&json!([{"card_id": "X-001", "name": "Synthetic", "card_type": "CHARACTER", "cost": 3, "power": 4000, "effect_text": "[On Play] Draw 1 card, then K.O. up to 1 of your opponent's attribute Characters with a cost of 2 or less."}])).unwrap();
    std::fs::write(dir.join("cards/X.json"), c).unwrap();
    // no corrections file: the text is read as it is
    assert!(crate::pack::read_cards(&dir).unwrap()[0].effect_text.contains("opponent's attribute Characters"));
    std::fs::write(dir.join("corrections.json"), r#"{"_note": "a note", "X-001": [["opponent's attribute Characters", "opponent's <Strike> attribute Characters"]]}"#).unwrap();
    let cards = crate::pack::read_cards(&dir).unwrap();
    assert!(cards[0].effect_text.contains("opponent's <Strike> attribute Characters"), "{}", cards[0].effect_text);
    // an old text that is not there: a loud error
    std::fs::write(dir.join("corrections.json"), r#"{"X-001": [["not in the text", "x"]]}"#).unwrap();
    assert!(crate::pack::read_cards(&dir).unwrap_err().contains("0 times"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_corrected_attribute_translates() {
    let (t, _) = playable("[On Play] Set up to 1 of your <Strike> attribute Characters with a cost of 3 or less as active. Then, you cannot attack a Leader during this turn.", "", "CHARACTER");
    let b = &t.effects[0]["actions"][1];
    assert_eq!(b["block"], "player-rule");
    assert_eq!((b["rule"].clone(), b["target"]["zone"].clone(), b["filter"]["zones"].clone()), (json!("no-attack"), json!("leader"), json!(["leader", "character"])));
}

#[test]
fn open_question_51_a_bonus_or_keyword_with_no_duration_lasts_while_the_card_stays() {
    let (t, _) = playable("[On Play] If your Leader has the {Zork} type, this Character gains [Rush].", "", "CHARACTER");
    assert_eq!(t.effects[0]["actions"][0]["duration"], "while-on-field");
    let (t, _) = playable("[Counter] Up to 1 of your {Zork} type Leader or Character cards gains +1000 power during this battle. Then, if you have 3 or less Life cards, that card gains an additional +3000 power.", "", "EVENT");
    let a = t.effects[0]["actions"].as_array().unwrap();
    assert_eq!((a[0]["duration"].clone(), a[2]["duration"].clone()), (json!("until-end-of-battle"), json!("while-on-field")));
}

#[test]
fn qa_op17_p10_r2_a_total_with_no_up_to_can_choose_none() {
    let (t, _) = playable("[On Play] K.O. your opponent's Characters with a total cost of 5 or less.", "", "CHARACTER");
    assert_eq!(t.effects[0]["actions"][0]["pick"], json!({"min": 0, "max": 60, "total": {"stat": "cost", "max": 5}}));
}

#[test]
fn open_questions_68_and_69_name_counts() {
    let (t, _) = playable("[DON!! x2] [Your Turn] This Character gains +2000 power for each of your Characters with a different card name.", "", "CHARACTER");
    assert_eq!(t.continuous[0]["scale"]["by"], json!({"names": {"side": "self", "zone": "character"}}));
    let (t, _) = playable("[Your Turn] This Character gains +1000 power for every [Zork Hand].", "", "CHARACTER");
    assert_eq!(t.continuous[0]["scale"]["by"]["cards"]["side"], crate::cond::FOR_EVERY_NAMED_SIDE);
    assert_eq!(t.continuous[0]["scale"]["by"]["cards"]["names"], json!({"any": ["Zork Hand"]}));
}

#[test]
fn open_questions_66_and_70_replacements_without_may_two_events_and_a_used_up_protection() {
    // no "you may": applied without asking
    let (t, _) = playable("If this Character would be removed from the field by your opponent's effect or K.O.'d, trash this Character and draw 2 cards instead.", "", "CHARACTER");
    let e = &t.effects[0];
    assert_eq!((e["trigger"].clone(), e["required"].clone(), e["or"].clone()), (json!("instead-of-ko"), json!(true), json!({"trigger": "instead-of-leave", "by": "opponent"})));
    // "you may" with two events and one limit
    let (t, _) = playable("[Once Per Turn] If this Character would be K.O.'d or would be removed from the field by your opponent's effect, you may trash 1 card from your hand instead.", "", "CHARACTER");
    let e = &t.effects[0];
    assert_eq!((e["once_per_turn"].clone(), e["or"]["by"].clone(), e.get("required").cloned()), (json!("card"), json!("opponent"), None));
    // a protection used up once per turn
    let (t, _) = playable("Once per turn, this Character cannot be KO'd by your opponent's effect.", "", "CHARACTER");
    let e = &t.effects[0];
    assert_eq!((e["trigger"].clone(), e["by"].clone(), e["required"].clone(), e["once_per_turn"].clone()), (json!("instead-of-ko"), json!("opponent"), json!(true), json!("card")));
}

#[test]
fn open_question_54_damage_and_being_rested_are_replaced() {
    let (t, _) = playable("If you have 2 or less Life cards and you would take damage, you may trash this Character instead.", "[Trigger] Draw 1 card.", "CHARACTER");
    assert_eq!(t.effects[0]["trigger"], "instead-of-damage");
    assert_eq!(t.effects[0]["cost"], json!({"move_self": {"to": "trash"}}));
    assert!(t.effects[0].get("required").is_none());
    let (t, _) = playable("[Opponent's Turn] [Once Per Turn] If this Character would be rested by your opponent's Character's effect, you may rest 1 of your other Characters instead.", "", "CHARACTER");
    let e = &t.effects[0];
    assert_eq!((e["trigger"].clone(), e["by"].clone(), e["by_card"].clone()), (json!("instead-of-rest"), json!("opponent"), json!({"side": "opponent", "kind": "character"})));
    // "other" is never dropped: the Character itself is not one of the choices
    assert_eq!(e["cost"]["choose"][0]["filter"]["other_than_source"], json!(true));
}

#[test]
fn open_question_98_a_leader_rule_for_face_up_life_cards() {
    let (_, j) = playable("your face-up life cards are placed at the bottom of your deck instead of being added to your hand, according to the rules.", "", "LEADER");
    assert_eq!(j["rules"], json!({"face_up_life": "deck-bottom-on-hand-move"}));
}

#[test]
fn open_question_99_an_attack_cost_is_a_status_on_the_selected_characters() {
    let (t, _) = playable("[On Play] Select all of your opponent's Characters on their field. Until the end of your opponent's next turn, none of the selected Characters can attack unless your opponent trashes 2 cards from their hand whenever they attack.", "", "CHARACTER");
    let b = &t.effects[0]["actions"][0];
    assert_eq!((b["block"].clone(), b["flag"].clone(), b["chooser"].clone(), b["duration"].clone()), (json!("grant-flag"), json!("attack-trash-2"), json!("all"), json!("end-phase-of-opponent-turn")));
}

#[test]
fn open_questions_71_and_72_battle_and_damage_events() {
    let (t, _) = playable("When this Character battles <Strike> attribute Characters, this Character gains +3000 power during this turn.", "", "CHARACTER");
    let e = &t.effects[0];
    assert_eq!(e["trigger"], "on-battle-end");
    assert_eq!(e["when"], json!({"side": "opponent", "kind": "character", "attributes": {"any": ["strike"]}}));
    let (t, _) = playable("When you deal damage to your opponent's Life, you may trash 2 cards from the top of your deck. If you do, trash this Character.", "", "CHARACTER");
    assert_eq!(t.effects[0]["trigger"], "on-damage-dealt");
}

#[test]
fn cards_of_the_hand_or_the_trash_go_face_up_to_the_top_of_life() {
    let (t, _) = playable("[On Play] Add up to 2 Character cards with a cost of 5 from your hand or trash to the top of your Life cards face-up.", "", "CHARACTER");
    let b = &t.effects[0]["actions"][0];
    assert_eq!((b["filter"]["zones"].clone(), b["face_up"].clone(), b["to"].clone()), (json!(["hand", "trash"]), json!(true), json!("life")));
}
