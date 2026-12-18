//! the one-off cards. Each test translates a card made up for the test (no real card text) and loads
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
fn a_look_of_up_to_n_cards_and_a_look_that_plays_two_are_read() {
    // rules 4-8-1, 11-3, 3-1-7, 3-7: the player chooses how many cards to look at; up to 2 looked-at cards are played together
    let e = effects("[On Play] Look at up to 5 cards from the top of your deck; reveal up to 1 red Character card with a cost of 1 and add it to your hand. Then, place the rest at the bottom of your deck in any order.", "CHARACTER");
    assert_eq!((e[0]["actions"][0]["count"].clone(), e[0]["actions"][0]["count_up_to"].clone()), (json!(5), json!(true)));
    let e = effects("[Main] You may rest 7 of your DON!! cards: Look at 5 cards from the top of your deck; play up to 2 {Zork} type Character cards with 6000 power or less. Then, place the rest at the bottom of your deck in any order.", "EVENT");
    let look = e[0]["actions"].as_array().unwrap().iter().find(|a| a["block"] == "look-top").unwrap();
    assert_eq!((look["take"].clone(), look["play"].clone(), look["order_rest"].clone()), (json!(2), json!(true), json!(true)));
}

#[test]
fn a_base_power_swap_between_the_leader_and_a_character_lasts_for_the_battle() {
    // rules 4-9-2, 7-1-5-3
    let e = effects("[On Your Opponent's Attack] [Once Per Turn] You may trash 1 card from your hand: Select your Leader and 1 Character. Swap the base power of the selected cards with each other during this battle.", "CHARACTER");
    let b = &e[0]["actions"][0];
    assert_eq!((b["copy"].clone(), b["duration"].clone(), b["pick"]["distinct_kinds"].clone()), (json!("each-other"), json!("until-end-of-battle"), json!(true)));
}

#[test]
fn the_opponent_may_return_an_active_don_or_suffer_the_other_part() {
    // rules 8-3-1-6, 4-4-2, 8-4-4
    let e = effects("[On Your Opponent's Attack] You may rest this Character: Your opponent may return 1 of their active DON!! cards to their DON!! deck. If they do not, give up to 1 of your opponent's Leader or Character cards -3000 power during this turn.", "CHARACTER");
    let m = &e[0]["actions"][0];
    assert_eq!((m["block"].clone(), m["chooser"].clone(), m["actions"][0]["active_only"].clone()), (json!("may"), json!("opponent"), json!(true)));
    assert_eq!(m["else"][0]["amount"], json!(-3000));
}

#[test]
fn effects_kept_for_the_end_of_the_battle_and_for_the_start_of_the_next_main_phase_are_read() {
    // rules 7-1-5-2, 6-5-1
    let e = effects("[DON!! x2] [When Attacking] You may trash 1 card from your hand: Place up to 1 Character with a cost of 3 or less at the bottom of the owner's deck. Then, at the end of this battle, place this Character at the bottom of the owner's deck.", "CHARACTER");
    let d = e[0]["actions"].as_array().unwrap().iter().find(|a| a["block"] == "delayed").expect("a delayed block");
    assert_eq!((d["at"].clone(), d["actions"][0]["block"].clone(), d["actions"][0]["target"].clone()), (json!("end-of-battle"), json!("move"), json!("self")));
    let e = effects("[Your Turn] [On Play] If your Leader is multicolored and your opponent has 8 or less DON!! cards on their field, your opponent rests 1 of their active DON!! cards at the start of their next Main Phase.", "CHARACTER");
    let d = e[0]["actions"].as_array().unwrap().iter().find(|a| a["block"] == "delayed").expect("a delayed block");
    assert_eq!((d["at"].clone(), d["whose"].clone(), d["actions"][0]["who"].clone()), (json!("start-of-main-phase"), json!("opponent"), json!("opponent")));
}

#[test]
fn negation_by_a_continuous_effect_and_by_a_rule_on_the_opponent_is_read() {
    // rule 8-2
    let t = engine_checked("your [On Play] effects are negated.\n[Activate: Main] You may trash 2 cards from your hand: Your opponent's [On Play] effects are negated until the end of your opponent's next turn.", "", "CHARACTER");
    assert!(t.playable(), "{t:?}");
    assert_eq!(t.continuous[0], json!({"negate": {"triggers": ["on-play"]}}));
    assert_eq!((t.effects[0]["actions"][0]["rule"].clone(), t.effects[0]["actions"][0]["duration"].clone()), (json!("negate-triggers"), json!("end-phase-of-opponent-turn")));
    let t = engine_checked("Your Leader and all of your Characters that do not have a type including \"Zork\" have their effects negated.", "", "CHARACTER");
    assert!(t.playable(), "{t:?}");
    assert_eq!(t.continuous[0]["filter"]["no_trait_contains"], json!(["Zork"]));
    assert_eq!(t.continuous[0]["negate"], json!("all"));
}

#[test]
fn a_character_may_gain_a_keyword_and_an_attribute_for_a_while() {
    // rules 2-4, 8-1-4
    let e = effects("[Activate: Main] You may trash this Character: If you have 15 or more cards in your trash, up to 1 of your [Zork] Characters gains [Rush: Character] and the <Slash> attribute during this turn.", "CHARACTER");
    let g = e[0]["actions"].as_array().unwrap().iter().find(|a| a["block"] == "grant-flag").expect("a grant-flag block");
    assert_eq!((g["flag"].clone(), g["also"].clone()), (json!("rush-character"), json!(["attribute-slash"])));
}

#[test]
fn one_don_card_placed_in_the_don_phase_is_given_to_the_leader() {
    // rules 6-4-1, 6-5-5-1
    let t = engine_checked("If you have 3 or more DON!! cards on your field, 1 DON!! card placed during your DON!! Phase is given to your Leader.\nIf you have 8 or less DON!! cards on your field, give this Leader -1000 power.", "", "LEADER");
    assert!(t.playable(), "{t:?}");
    let k = t.continuous.iter().find(|c| c["place_given"] == json!(true)).expect("a place_given effect");
    assert_eq!(k["conditions"][0]["op"], json!(">="));
}

#[test]
fn any_number_of_cards_placed_at_the_bottom_in_any_order_count_for_the_bonus() {
    // rules 4-8-1, 3-1-7, 8-1-4-1
    let e = effects("[When Attacking] Trash up to 1 of your opponent's Characters with a cost of 3 or less. Then, place any number of Character cards with a cost of 5 or more from your trash at the bottom of your deck in any order. This Character gains +2000 power during this turn for every 2 cards placed at the bottom of your deck.", "CHARACTER");
    let a = e[0]["actions"].as_array().unwrap();
    let m = a.iter().find(|x| x["block"] == "move" && x["order"] == true).expect("an ordered move");
    assert_eq!(m["pick"], json!({"min": 0, "max": 60, "count": true}));
    let b = a.iter().find(|x| x["block"] == "bonus").expect("a bonus");
    assert_eq!(b["scale"], json!({"by": {"number": true}, "every": 2}));
}

#[test]
fn two_cards_chosen_from_the_trash_are_played_one_normally_and_the_other_rested() {
    // rules 3-7, 3-7-5, 8-4-4
    let e = effects("[On Play] Choose up to 1 Character card with a cost of 5 or less and up to 1 Character card with a cost of 3 or less from your trash. Play 1 card and play the other card rested.", "CHARACTER");
    let a = e[0]["actions"].as_array().unwrap();
    assert_eq!((a[0]["block"].clone(), a[0]["keep"].clone(), a[1]["keep"].clone()), (json!("select"), json!(true), json!(true)));
    assert_eq!((a[2]["block"].clone(), a[2]["source"].clone(), a[2]["rested"].clone()), (json!("play"), json!("picked"), json!(true)));
}

#[test]
fn that_character_across_two_effects_is_the_card_the_first_gave_don_cards_to() {
    // rules 8-4-4, 6-5-5, 3-1-6
    let t = engine_checked("[On Play] Give up to 2 of your opponent's rested DON!! cards to 1 of your opponent's Characters. Then, this Character gains [Rush] during this turn.\n[Activate: Main] [Once Per Turn] If this Character was played on this turn, give all of your opponent's Characters -2000 power during this turn for every DON!! card given to that Character.", "", "CHARACTER");
    assert!(t.playable(), "{t:?}");
    let first = t.effects[0]["actions"].as_array().unwrap();
    assert_eq!(first[1]["block"], json!("remember"), "{first:?}");
    let second = t.effects[1]["actions"].as_array().unwrap();
    assert_eq!((second[0]["block"].clone(), second[1]["scale"].clone()), (json!("recall-attached"), json!({"by": {"number": true}, "every": 1})));
    // with no earlier give the reading is not exact
    let t = engine_checked("[Activate: Main] [Once Per Turn] Give all of your opponent's Characters -1000 power during this turn for every DON!! card given to that Character.", "", "CHARACTER");
    assert!(!t.playable());
}

#[test]
fn revealed_hand_cards_are_played_and_the_other_rested_when_its_cost_is_low() {
    // rules 11-2-2, 3-7, 3-7-5
    let e = effects("[On Play] If there is a Character with a cost of 9 or more, draw 1 card. Then, reveal up to 2 {Zork} type Character cards with a cost of 6 or less other than [Alpha] from your hand. Play 1 of the revealed cards and play the other card rested if it has a cost of 3 or less.", "CHARACTER");
    let acts = e[0]["actions"].as_array().unwrap();
    let at = acts.iter().position(|a| a["block"] == "reveal").expect("a reveal block");
    assert_eq!(acts[at]["pick"], json!({"min": 0, "max": 2}));
    assert_eq!((acts[at + 1]["block"].clone(), acts[at + 1]["filter"]["face_up"].clone()), (json!("play"), json!(true)));
    assert_eq!((acts[at + 2]["rested"].clone(), acts[at + 2]["filter"]["stats"].clone()), (json!(true), json!([{"stat": "cost", "op": "<=", "value": 3}])));
    assert_eq!(acts[at + 1]["group_entries"], true);
    assert_eq!(acts[at + 2]["group_entries"], true);
}

#[test]
fn dons_of_either_state_are_given_from_the_opponents_cost_area_and_a_rested_character_may_be_locked() {
    // rules 6-5-5, 4-4-2, 6-2-4 (the Refresh Phase sets cards active), 6-6-1-2 (kept for the end of the turn)
    let e = effects("[On Play] If your Leader has the {Zork} type, give up to 1 DON!! card from your opponent's cost area to 1 of your opponent's Characters.", "CHARACTER");
    assert_eq!((e[0]["actions"][0]["any_state"].clone(), e[0]["actions"][0]["filter"]["side"].clone()), (json!(true), json!("opponent")));
    let e = effects("[On Play] Give up to 3 DON!! cards from your opponent's cost area to 1 of your opponent's Characters. Then, at the end of this turn, up to 1 rested Character with 2 or more DON!! cards given will not become active in your opponent's next Refresh Phase.", "CHARACTER");
    assert_eq!(e[0]["actions"][0]["count"], json!(3));
    let kept = &e[0]["actions"][1];
    assert_eq!(kept["block"], "delayed");
    assert_eq!(kept["actions"][0]["filter"]["attached_count"], json!({"op": ">=", "value": 2}));
    assert_eq!(kept["actions"][0]["filter"]["side"], json!("opponent"));
}

#[test]
fn the_opponent_plays_a_character_from_their_hand_if_one_of_theirs_was_returned() {
    // rules 3-7, 4-10-1, 8-4-4
    let e = effects("[On Play] Give up to 2 rested DON!! cards to your Leader. Then, you may return up to 1 of your opponent's Characters with a cost of 4 or less to the owner's hand. If you do, your opponent plays up to 1 Character card with a cost of 3 or less from their hand.", "CHARACTER");
    let m = e[0]["actions"].as_array().unwrap().iter().find(|a| a["block"] == "may").expect("a may block");
    let p = m["actions"].as_array().unwrap().last().unwrap();
    assert_eq!((p["block"].clone(), p["chooser"].clone(), p["filter"]["side"].clone(), p["filter"]["zone"].clone()), (json!("play"), json!("opponent"), json!("opponent"), json!("hand")));
}

#[test]
fn a_leaders_start_of_the_game_effect_follows_its_deck_rule() {
    // rules 5-1-2 (deck construction), 5-2-1-5-1 (processed at the start), 5-2-1-5-2 (the changed deck is shuffled)
    let t = engine_checked("Under the rules of this game, you cannot include Events with a cost of 2 or more in your deck and at the start of the game, play up to 1 {Zork} type Stage card from your deck.", "", "LEADER");
    assert!(t.playable(), "{t:?}");
    assert_eq!(t.rules.as_ref().unwrap()["deck_not"][0]["kind"], json!("event"));
    let e = &t.effects[0];
    assert_eq!(e["trigger"], json!("start-of-game"));
    assert_eq!((e["actions"][0]["block"].clone(), e["actions"][0]["filter"]["zone"].clone()), (json!("play"), json!("deck")));
    assert_eq!(e["actions"].as_array().unwrap().len(), 1);
}
