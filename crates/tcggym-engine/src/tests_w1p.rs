use super::tests_m7::*;
use crate::catalog::{Game, MarkKind};
use crate::state::{Handle, Purpose, State, Task};
use crate::{Choice, Rng};
use serde_json::{json, Value};
use std::sync::Arc;

const LIBRARY: usize = 0;
const HAND: usize = 1;
const TRASH: usize = 2;
const BUFFER: usize = 3;
const BOARD: usize = 5;

fn card(id: &str, effects: Value) -> Value {
    json!({"id": id, "name": id, "kind": "character", "stats": {"cost": 1, "power": 9000}, "colors": ["red"], "effects": effects, "text": "test"})
}

fn fixture() -> Arc<Game> {
    let mut effects = Vec::new();
    for (block, side, name) in [("remove", "self", "guard"), ("move", "self", "guard"), ("rest", "opponent", "shield")] {
        let mut pick = json!({"block": block, "count": 1, "filter": {"side": side, "zone": "character", "names": {"any": [name]}}});
        if block == "move" {
            pick["to"] = json!("life");
            pick["face_up"] = json!(true);
        }
        effects.push(json!({"trigger": "activate", "cost": {"choose": [pick]}, "actions": [{"block": "draw", "count": 1}]}));
    }
    effects.push(json!({"trigger": "activate", "actions": [{"block": "remove", "filter": {"side": "self", "zone": "character", "other_than_source": true}, "chooser": "all"}]}));
    let cards = [
        card("payer", json!(effects)),
        card("guard", json!([{"trigger": "instead-of-leave", "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "self", "zone": "character", "names": {"any": ["shield"]}}}]}, "actions": []}])),
        card("shield", json!([{"trigger": "instead-of-rest", "by": "opponent", "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "self", "zone": "character", "other_than_source": true}}]}, "actions": []}])),
        card("interceptor", json!([{"trigger": "instead-of-leave", "by": "opponent", "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "opponent", "zone": "character", "names": {"any": ["shield"]}}}]}, "actions": []}])),
        card("sweeper", json!([
            {"trigger": "activate", "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "all"}]},
            {"trigger": "on-attack", "actions": [{"block": "move", "to": "hand", "filter": {"side": "opponent", "zone": "character", "names": {"any": ["watcher"]}}, "chooser": "all"}]}
        ])),
        card("watcher", json!([
            {"trigger": "on-battle-end", "when": {"side": "opponent", "kind": "character"}, "actions": [{"block": "draw", "count": 1}]},
            {"trigger": "on-buffer-empty", "actions": [{"block": "add-to-damage", "from": "deck", "count": 1}]},
            {"trigger": "activate", "conditions": [{"cond": "this-turn", "event": "battled", "filter": {"side": "opponent", "kind": "character"}}], "actions": [{"block": "draw", "count": 1}]}
        ])),
        card("arrival", json!([{"trigger": "on-taken", "actions": [{"block": "play", "source": "self"}]}, {"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}])),
    ];
    let mut files = op_files();
    let deck = files.iter_mut().find(|(path, _)| path == "decks/test-red.json").unwrap();
    let mut list: Value = serde_json::from_str(&deck.1).unwrap();
    for (entry, value) in list["cards"].as_array_mut().unwrap().iter_mut().skip(2).zip(&cards) {
        entry["id"] = value["id"].clone();
    }
    deck.1 = list.to_string();
    files.extend(cards.iter().map(|value| (format!("cards/{}.json", value["id"].as_str().unwrap()), value.to_string())));
    Arc::new(Game::load(&files).unwrap())
}

fn activate(state: &mut State, source: Handle, effect: usize) {
    state.apply(Choice::Activate { card: source, effect }).unwrap();
}

#[test]
fn replaced_selected_costs_do_not_pay_but_declined_replacements_resume() {
    let game = fixture();
    for index in 0..3 {
        for replace in [false, true] {
            let mut state = table_in(&game);
            let payer = unit(&mut state, 0, "payer");
            let side = usize::from(index == 2);
            let target = unit(&mut state, side, if index == 2 { "shield" } else { "guard" });
            let helper = unit(&mut state, side, if index == 2 { "watcher" } else { "shield" });
            activate(&mut state, payer, index);
            assert_eq!(purpose(&state), Some(Purpose::ReplaceMay));
            say(&mut state, replace);
            if replace {
                assert!(inst(&state, helper).rested);
                assert_eq!(where_is(&state, target), Some((side, BOARD)));
                assert!(!inst(&state, target).rested);
                assert_eq!(n(&state, 0, HAND), 0);
            } else {
                assert_eq!(n(&state, 0, HAND), 1);
                assert_eq!(where_is(&state, target), Some((side, [TRASH, BUFFER, BOARD][index])));
                assert_eq!(inst(&state, target).rested, index == 2);
                if index == 1 {
                    assert!(inst(&state, target).face_up);
                }
            }
            assert_no_hidden_card_stated(&state, 1 - side);
        }
    }
}

#[test]
fn a_replaced_rest_cannot_prevent_the_original_removal() {
    let game = fixture();
    let mut state = table_in(&game);
    let sweeper = unit(&mut state, 0, "sweeper");
    let shield = unit(&mut state, 0, "shield");
    let helper = unit(&mut state, 0, "watcher");
    let target = unit(&mut state, 1, "interceptor");
    activate(&mut state, sweeper, 0);
    say(&mut state, true);
    assert_eq!(purpose(&state), Some(Purpose::ReplaceMay));
    say(&mut state, true);
    choose(&mut state, helper);
    assert_eq!(where_is(&state, target), Some((1, TRASH)));
    assert!(!inst(&state, shield).rested);
    assert!(inst(&state, helper).rested);
}

#[test]
fn group_destruction_waits_for_replacements_before_destroying_any_target() {
    let game = fixture();
    for helper_first in [true, false] {
        let mut state = table_in(&game);
        let payer = unit(&mut state, 0, "payer");
        let (guard, shield) = if helper_first {
            let shield = unit(&mut state, 0, "shield");
            (unit(&mut state, 0, "guard"), shield)
        } else {
            (unit(&mut state, 0, "guard"), unit(&mut state, 0, "shield"))
        };
        activate(&mut state, payer, 3);
        assert_eq!(purpose(&state), Some(Purpose::ReplaceMay));
        assert_eq!(where_is(&state, shield), Some((0, BOARD)));
        say(&mut state, true);
        assert_eq!(where_is(&state, guard), Some((0, BOARD)));
        assert_eq!(where_is(&state, shield), Some((0, TRASH)));
    }
}

#[test]
fn cr_8_1_3_4_4_one_replacement_covers_the_entire_matching_part_of_an_event() {
    for cost in [
        json!({"discard":{"count":1}}),
        json!({"return_resources":1}),
        json!({"move_self":{"to":"trash"}}),
        json!({"choose":[{"block":"bonus","stat":"power","amount":-2000,"count":1,"filter":{"side":"self","zone":"leader"}}]}),
        json!({"choose":[{"block":"rest","count":1,"filter":{"side":"self","zone":"character","names":{"any":["group helper"]}}}]}),
        json!({"buffer_cards":{"count":1,"from":"top","to":"hand"}}),
    ] {
        let sweeper = card("group sweeper", json!([
            {"trigger":"activate","actions":[{"block":"remove","filter":{"side":"opponent","zone":"character"},"chooser":"all"}]},
            {"trigger":"activate","actions":[{"block":"remove","filter":{"side":"opponent","zone":"character"},"chooser":"self","pick":{"min":2,"max":2}}]}
        ])).to_string();
        let shield = card("group shield", json!([{
            "trigger":"instead-of-destroy","by":"opponent","when":{"side":"self","names":{"any":["group member"]}},
            "once_per_turn":"card","cost":cost,"actions":[]
        }])).to_string();
        let member = card("group member", json!([])).to_string();
        let helper = card("group helper", json!([])).to_string();
        let game = with_cards(&[&sweeper, &shield, &member, &helper]);
        for (selection, protect) in [(false, true), (true, true), (true, false)] {
            let mut state = table_in(&game);
            let sweeper = unit(&mut state, 0, "group sweeper");
            let shield = unit(&mut state, 1, "group shield");
            let first = unit(&mut state, 1, "group member");
            let second = unit(&mut state, 1, "group member");
            let helper = unit(&mut state, 1, "group helper");
            let primary = leader(&state, 1);
            let strength = power(&state, primary);
            let fodder = hand(&mut state, 1, "TC-R01");
            hand(&mut state, 1, "TC-R01");
            dons(&mut state, 1, 2);
            activate(&mut state, sweeper, usize::from(selection));
            if selection {
                choose(&mut state, first);
                assert_eq!(where_is(&state, first), Some((1, BOARD)));
                assert!(!card_options(&state).contains(&first));
                choose(&mut state, second);
            }
            assert_eq!(purpose(&state), Some(Purpose::ReplaceMay));
            say(&mut state, protect);
            if purpose(&state) == Some(Purpose::CostPick) || purpose(&state) == Some(Purpose::CostDiscard) {
                let payment = if cost.get("discard").is_some() { fodder } else { card_options(&state)[0] };
                choose(&mut state, payment);
            }
            assert_eq!(purpose(&state), None, "the group gets just one offer: {cost}");
            assert_eq!(where_is(&state, first), Some((1, if protect { BOARD } else { TRASH })));
            assert_eq!(where_is(&state, second), Some((1, if protect { BOARD } else { TRASH })));
            if protect {
                if cost.get("discard").is_some() { assert_eq!(n(&state, 1, HAND), 1); }
                if cost.get("return_resources").is_some() { assert_eq!(n(&state, 1, 8), 1); }
                if cost.get("move_self").is_some() { assert_eq!(where_is(&state, shield), Some((1, TRASH))); }
                if cost["choose"][0]["block"] == "rest" && selection { assert!(inst(&state, helper).rested); }
                if cost["choose"][0]["block"] == "bonus" { assert_eq!(power(&state, primary), strength - 2000); }
                if cost.get("buffer_cards").is_some() { assert_eq!(n(&state, 1, BUFFER), 4); }
                if selection {
                    activate(&mut state, sweeper, 0);
                    assert_eq!(purpose(&state), None);
                    assert_eq!(where_is(&state, first), Some((1, TRASH)));
                    assert_eq!(where_is(&state, second), Some((1, TRASH)));
                }
            }
        }
    }
}

#[test]
fn triggers_from_the_last_buffer_card_can_be_ordered_with_its_on_play() {
    let game = fixture();
    for refill_first in [false, true] {
        let mut state = table_in(&game);
        state.players[1].zones[BUFFER].clear();
        let arriving = put(&mut state, 1, BUFFER, "arrival");
        let watcher = unit(&mut state, 1, "watcher");
        let attacker = unit(&mut state, 0, "payer");
        let first_card = state.players[1].zones[LIBRARY][0].handle;
        attack_leader(&mut state, attacker, 1);
        pass_all(&mut state);
        assert_eq!(purpose(&state), Some(Purpose::Taken));
        assert_no_hidden_card_stated(&state, 0);
        say(&mut state, true);
        assert_eq!(purpose(&state), Some(Purpose::Order));
        assert!(state.legal_choices().contains(&Choice::Trigger { card: watcher, effect: 1 }));
        assert!(state.legal_choices().contains(&Choice::Trigger { card: arriving, effect: 1 }));
        state.apply(Choice::Trigger { card: if refill_first { watcher } else { arriving }, effect: 1 }).unwrap();
        assert_eq!(where_is(&state, first_card), Some((1, if refill_first { BUFFER } else { HAND })));
    }
}

#[test]
fn a_battle_marks_its_parties_only_if_they_reached_damage() {
    let game = fixture();
    for early in [false, true] {
        let mut state = table_in(&game);
        let attacker = unit(&mut state, 0, if early { "sweeper" } else { "watcher" });
        let defender = unit(&mut state, 1, "watcher");
        state.players[1].zones[BOARD][0].rested = true;
        attack_unit(&mut state, attacker, defender);
        pass_all(&mut state);
        assert_eq!(where_is(&state, defender), Some((1, if early { HAND } else { TRASH })));
        assert_eq!(n(&state, 0, HAND), usize::from(!early));
        for player in 0..2 {
            assert_eq!(state.players[player].turn_log.iter().filter(|record| record.kind == MarkKind::Battled).count(), usize::from(!early));
        }
    }
}

#[test]
fn seeded_games_mix_costs_and_replacements_without_panics() {
    let game = fixture();
    let mut seen = [0; 4];
    for seed in 1..=96 {
        let mut rng = Rng::new(seed ^ 0x52e57);
        let mut state = State::new(game.clone(), seed, &["test-red", "test-red"]).unwrap();
        for _ in 0..4000 {
            if state.is_over() {
                break;
            }
            if let Some(index) = match purpose(&state) {
                Some(Purpose::CostPick) => Some(0),
                Some(Purpose::ReplaceMay) if matches!(state.stack.last(), Some(Task::Replace { payment: true, .. })) => Some(1),
                Some(Purpose::ReplaceMay) => Some(2),
                Some(Purpose::Taken) => Some(3),
                _ => None,
            } {
                seen[index] += 1;
                let saved = State::load_save_str(game.clone(), &state.save_string()).unwrap();
                assert_eq!(saved.state_hash(), state.state_hash());
                assert_eq!(saved.legal_choices(), state.legal_choices());
            }
            let all = state.legal_choices();
            let choice = all[rng.below(all.len() as u64) as usize];
            state.apply(choice).unwrap();
        }
        assert!(state.is_over());
        assert_eq!(state.replay().run(game.clone()).unwrap().state_hash(), state.state_hash());
    }
    assert!(seen.into_iter().all(|count| count > 0), "did not exercise every choice class: {seen:?}");
}
