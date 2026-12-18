use crate::state::{Handle, Purpose, State};
use crate::tests_m7::*;
use crate::{Choice, Game};
use serde_json::{Value, json};
use std::sync::Arc;

fn card(name: &str, effects: Value) -> String {
    card_with_power(name, 4000, effects)
}

fn card_with_power(name: &str, power: i64, effects: Value) -> String {
    json!({"id": name, "name": name, "kind": "character", "colors": ["red"],
        "stats": {"power": power, "cost": 0}, "effects": effects, "text": "Invented test card."}).to_string()
}

fn fixture(cards: &[(&str, &str, String)]) -> (Arc<Game>, State) {
    let mut files = op_files();
    for (original, id, card) in cards {
        files.push((format!("cards/test/{id}.json"), card.clone()));
        for (_, deck) in files.iter_mut().filter(|(path, _)| path.starts_with("decks/test-")) {
            *deck = deck.replace(original, id);
        }
    }
    let game = Arc::new(Game::load(&files).unwrap());
    let state = (1..=20).map(|seed| start(&game, seed)).find(|state| state.active == 0).unwrap();
    (game, state)
}

#[test]
fn cr_4_8_1_selects_before_resting_even_across_replacements() {
    let game = with_cards(&[
        &card("Signal Keeper", json!([{"trigger":"activate", "actions":[
            {"block":"rest", "filter":{"side":"opponent", "zone":"character"}, "pick":{"max":2}}
        ]}])),
        &card("Signal Guard", json!([{"trigger":"instead-of-rest", "by":"opponent", "actions":[{"block":"draw","count":1}]} ])),
    ]);
    let mut state = table_in(&game);
    let source = unit(&mut state, 0, "Signal Keeper");
    let first = unit(&mut state, 1, "Signal Guard");
    let second = unit(&mut state, 1, "TC-R01");
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    choose(&mut state, first);
    assert_eq!(card_options(&state), [second]);
    assert!(!inst(&state, first).rested && !inst(&state, second).rested);
    choose(&mut state, second);
    assert_eq!(purpose(&state), Some(Purpose::ReplaceMay));
    assert!(!inst(&state, second).rested);
    say(&mut state, true);
    assert!(!inst(&state, first).rested);
    assert!(inst(&state, second).rested);
}

#[test]
fn cr_4_8_1_private_library_choices_stay_private_until_selection_closes() {
    let (game, mut state) = fixture(&[("TC-L01", "Signal Chief", json!({
        "id":"Signal Chief", "name":"Signal Chief", "kind":"leader", "colors":["red"],
        "stats":{"power":5000,"life":5}, "effects":[{"trigger":"activate","actions":[
            {"block":"look-top", "count":3, "take":2, "to":"hand", "rest":"bottom"}
        ]}], "text":"Invented test card."
    }).to_string())]);
    let source = leader(&state, 0);
    let before = state.players[0].zones[0].iter().take(3).map(|card| card.handle).collect::<Vec<_>>();
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    choose(&mut state, before[1]);
    assert_eq!(where_is(&state, before[1]), Some((0, 0)));
    assert!(!inst(&state, before[1]).face_up);
    assert_eq!(card_options(&state), [before[0], before[2]]);
    let opponent = state.observe(1);
    assert!(!opponent.picked.contains(&before[1]));
    assert!(!opponent.exposed[0][0].contains(&before[1]));
    let mut loaded = State::load_save_str(game.clone(), &state.save_string()).unwrap();
    assert_eq!(loaded.state_hash(), state.state_hash());
    assert_eq!(state.observe(0).sample(game, 7).unwrap().legal_choices(), state.legal_choices());
    choose(&mut loaded, before[2]);
    assert_eq!(where_is(&loaded, before[1]), Some((0, 1)));
    assert_eq!(where_is(&loaded, before[2]), Some((0, 1)));
}

#[test]
fn cr_4_8_1_multiple_entries_share_one_trigger_order() {
    let game = with_cards(&[
        &card("Signal Captain", json!([{"trigger":"activate", "actions":[
            {"block":"play", "filter":{"side":"self","zones":["hand","trash"],"names":{"any":["Signal East","Signal West"]}},
            "pick":{"max":2,"distinct_names":true}}
        ]}])),
        &card("Signal East", json!([{"trigger":"on-play", "actions":[{"block":"draw","count":1}]}])),
        &card("Signal West", json!([{"trigger":"on-play", "actions":[{"block":"draw","count":1}]}])),
    ]);
    let mut state = table_in(&game);
    let source = unit(&mut state, 0, "Signal Captain");
    let first = hand(&mut state, 0, "Signal East");
    let second = put(&mut state, 0, 2, "Signal West");
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    choose(&mut state, first);
    assert_eq!(where_is(&state, first), Some((0, 1)));
    assert_eq!(card_options(&state), [second]);
    choose(&mut state, second);
    assert_eq!(where_is(&state, first), Some((0, 5)));
    assert_eq!(where_is(&state, second), Some((0, 5)));
    assert_eq!(purpose(&state), Some(Purpose::Order));
}

fn set_rested(state: &mut State, handle: Handle) {
    let (seat, zone, index) = state.locate(handle).unwrap();
    state.players[seat].zones[zone][index].rested = true;
}

#[test]
fn cr_8_1_3_4_nested_rest_replacement_still_avoids_original_destruction() {
    let game = with_cards(&[
        &card("Signal Breaker", json!([{"trigger":"activate", "actions":[
            {"block":"remove", "filter":{"side":"opponent", "zone":"character"}, "pick":{"min":1,"max":1}}
        ]}])),
        &card("Signal Shelter", json!([{"trigger":"instead-of-leave", "by":"opponent", "once_per_turn":"card", "actions":[
            {"block":"rest", "filter":{"side":"opponent", "zone":"character", "rested":false}, "pick":{"min":1,"max":1}}
        ]}])),
        &card("Signal Deflector", json!([{"trigger":"instead-of-rest", "by":"opponent", "by_card":{"side":"opponent","kind":"character"},
            "cost":{"choose":[{"block":"rest","count":1,"filter":{"side":"self","zone":"character","names":{"any":["Signal Spare"]}}}]},
            "actions":[]} ])),
        &card("Signal Spare", json!([])),
    ]);
    for restable in [true, false] {
        let mut state = table_in(&game);
        let source = unit(&mut state, 0, "Signal Breaker");
        let deflector = unit(&mut state, 0, "Signal Deflector");
        let spare = unit(&mut state, 0, "Signal Spare");
        let shelter = unit(&mut state, 1, "Signal Shelter");
        if !restable {
            for target in [source, deflector, spare] {
                set_rested(&mut state, target);
            }
        }
        state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
        if purpose(&state) == Some(Purpose::Pick) {
            choose(&mut state, shelter);
        }
        if restable {
            assert_eq!(purpose(&state), Some(Purpose::ReplaceMay));
            say(&mut state, true);
            choose(&mut state, deflector);
            assert_eq!(purpose(&state), Some(Purpose::ReplaceMay));
            say(&mut state, true);
            if purpose(&state) == Some(Purpose::CostPick) {
                choose(&mut state, spare);
            }
            assert!(inst(&state, spare).rested);
            assert!(!inst(&state, deflector).rested);
            assert_eq!(where_is(&state, shelter), Some((1, 5)));
        } else {
            assert_eq!(purpose(&state), None);
            assert_eq!(where_is(&state, shelter), Some((1, 2)));
        }
    }
}

#[test]
fn cr_10_2_1_follow_up_requires_actual_destruction() {
    for destination in ["life", "trash"] {
        let game = with_cards(&[
            &card("Signal Duelist", json!([{"trigger":"on-battle-end", "actions":[
                {"block":"may", "conditions":[{"cond":"that-card-in-play"}], "actions":[
                    {"block":"remove", "target":"that-card", "require_success":true},
                    {"block":"remove", "filter":{"side":"self", "zone":"character", "only_source":true}, "chooser":"all"}
                ]}
            ]}])),
            &card_with_power("Signal Veteran", 6000, json!([{"trigger":"instead-of-destroy", "by":"opponent", "actions":[
                {"block":"move", "target":"that-card", "to":destination, "top":true}
            ]}])),
        ]);
        for (attempt, replace) in [(false, false), (true, true), (true, false)] {
            let mut state = table_in(&game);
            let attacker = unit(&mut state, 0, "Signal Duelist");
            let target = unit(&mut state, 1, "Signal Veteran");
            set_rested(&mut state, target);
            attack_unit(&mut state, attacker, target);
            pass_all(&mut state);
            assert_eq!(purpose(&state), Some(Purpose::May));
            say(&mut state, attempt);
            if attempt {
                assert_eq!(purpose(&state), Some(Purpose::ReplaceMay));
                say(&mut state, replace);
            }
            let target_zone = if !attempt { 5 } else if replace && destination == "life" { 3 } else { 2 };
            assert_eq!(where_is(&state, target), Some((1, target_zone)));
            assert_eq!(where_is(&state, attacker), Some((0, if attempt && !replace { 2 } else { 5 })));
        }
    }
}
