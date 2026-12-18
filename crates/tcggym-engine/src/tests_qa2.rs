use crate::state::{Choice, Handle, State};
use crate::tests_m7::*;
use serde_json::json;

fn workshop_fixture(cards: &[(&str, &str, &str)]) -> (std::sync::Arc<crate::Game>, State) {
    let mut files = op_files();
    for &(original, id, card) in cards {
        files.push((format!("cards/test/{id}.json"), card.into()));
        for (_, deck) in files.iter_mut().filter(|(path, _)| path.starts_with("decks/test-")) {
            *deck = deck.replace(original, id);
        }
    }
    let game = std::sync::Arc::new(crate::Game::load(&files).unwrap());
    let state = (1..=20).map(|seed| start(&game, seed)).find(|state| state.active == 0).unwrap();
    (game, state)
}

fn relocate_workshop_card(state: &mut State, owner: usize, id: &str, destination: usize) -> Handle {
    let def = state.game.0.card_index[id];
    let (zone, index) = [0, 1, 3].into_iter().filter(|&zone| zone != destination).find_map(|zone| {
        state.players[owner].zones[zone].iter().position(|card| card.def == def).map(|index| (zone, index))
    }).unwrap();
    let card = state.take_from(owner, zone, index);
    let handle = card.handle;
    state.put_in(owner, destination, card);
    handle
}

fn assert_prompt_round_trip(state: &State, game: &std::sync::Arc<crate::Game>, player: usize) -> State {
    let loaded = State::load_save_str(game.clone(), &state.save_string()).unwrap();
    assert_eq!(state.state_hash(), loaded.state_hash());
    assert_eq!(state.legal_choices(), loaded.legal_choices());
    assert_eq!(state.legal_choices(), state.observe(player).sample(game.clone(), 5).unwrap().legal_choices());
    loaded
}

#[test]
fn permanent_effects_settle_targets_and_scales_after_later_effects() {
    let aura = |name: &str, effects: serde_json::Value| json!({"id":name,"name":name,"kind":"character","colors":["red"],
        "stats":{"power":3000,"cost":0},"continuous":effects,"text":"Invented test card."}).to_string();
    let filter = json!({"side":"self","zone":"character","names":{"any":["Workshop Surveyor"]},"stats":[{"stat":"power","op":">=","value":4000}]});
    let game = with_cards(&[
        &aura("Workshop Surveyor", json!([])),
        &aura("Workshop Observer", json!([
            {"stat":"power","amount":2000,"scale":{"by":{"cards":filter}}},
            {"stat":"cost","amount":1,"filter":filter}
        ])),
        &aura("Workshop Mentor", json!([{"stat":"power","amount":1000,"conditions":[{"cond":"rested"}],
            "filter":{"side":"self","zone":"character","names":{"any":["Workshop Surveyor"]}}}]))
    ]);
    let mut state = table_in(&game);
    let observer = unit(&mut state, 0, "Workshop Observer");
    let surveyor = unit(&mut state, 0, "Workshop Surveyor");
    let mentor = unit(&mut state, 0, "Workshop Mentor");
    let stat = |state: &State, handle, stat| state.ctx().stat(0, 5, inst(state, handle), stat);
    assert_eq!(stat(&state, observer, 1), 3000);
    assert_eq!(stat(&state, surveyor, 0), 0);
    let (_, _, pos) = state.locate(mentor).unwrap();
    state.players[0].zones[5][pos].rested = true;
    assert_eq!(stat(&state, observer, 1), 5000);
    assert_eq!(stat(&state, surveyor, 0), 1);
    state.players[0].zones[5].remove(pos);
    assert_eq!(stat(&state, observer, 1), 3000);
    assert_eq!(stat(&state, surveyor, 0), 0);
}

#[test]
fn permanent_negation_chains_settle_without_changing_the_cycle_reading() {
    let negator = |name: &str, target: &str| json!({"id":name,"name":name,"kind":"character","colors":["red"],
        "stats":{"power":3000,"cost":0},"continuous":[{"negate":"all","filter":{"zone":"character","side":"any","names":{"any":[target]}}}],
        "text":"Invented test card."}).to_string();
    let game = with_cards(&[
        &negator("Workshop First", "Workshop Second"),
        &negator("Workshop Second", "Workshop Third"),
        &negator("Workshop Third", "Workshop None"),
        &negator("Workshop Loop A", "Workshop Loop B"),
        &negator("Workshop Loop B", "Workshop Loop A"),
    ]);
    let mut state = table_in(&game);
    let second = unit(&mut state, 0, "Workshop Second");
    let third = unit(&mut state, 1, "Workshop Third");
    assert!(state.ctx().negated(inst(&state, third)));
    unit(&mut state, 1, "Workshop First");
    assert!(state.ctx().negated(inst(&state, second)));
    assert!(!state.ctx().negated(inst(&state, third)));
    let left = unit(&mut state, 0, "Workshop Loop A");
    let right = unit(&mut state, 1, "Workshop Loop B");
    assert!(state.ctx().negated(inst(&state, left)));
    assert!(state.ctx().negated(inst(&state, right)));
}

#[test]
fn qa_op17_p3_r4_only_the_tagged_attack_limits_can_act_as_alternatives() {
    use crate::state::AttackTarget;
    let guard = |id: &str, member: Option<u8>| {
        let mut limit = json!({"conditions":[{"cond":"rested"}],"filter":{"side":"opponent","zones":["character","leader"]},
            "attack_only":{"side":"self","zone":"character","names":{"any":[id]}}});
        if let Some(member) = member {
            limit["attack_alternative"] = json!(["workshop-guard-pair", member]);
        }
        json!({"id":id,"name":id,"kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "continuous":[limit],"text":"Invented test card."}).to_string()
    };
    let game = with_cards(&[&guard("Q3-Gate", Some(1)), &guard("Q3-Tower", Some(2)), &guard("Q3-Wall", None)]);
    let mut state = table_in(&game);
    let gate = unit(&mut state, 1, "Q3-Gate");
    let tower = unit(&mut state, 1, "Q3-Tower");
    let wall = unit(&mut state, 1, "Q3-Wall");
    let attacker = leader(&state, 0);
    let targets = |state: &State| state.legal_choices().iter().filter_map(|choice| match choice {
        Choice::Attack { attacker: source, target: AttackTarget::Unit { card }, .. } if *source == attacker => Some(*card),
        _ => None,
    }).collect::<Vec<_>>();
    state.players[1].zones[5][0].rested = true;
    assert_eq!(targets(&state), [gate]);
    state.players[1].zones[5][1].rested = true;
    assert_eq!(targets(&state), [gate, tower]);
    state.players[1].zones[5][2].rested = true;
    assert!(targets(&state).is_empty());
    state.players[1].zones[5][0].rested = false;
    state.players[1].zones[5][1].rested = false;
    assert_eq!(targets(&state), [wall]);
}

#[test]
fn qa_op10_p4_r3_r4_orders_entry_reactions_together_without_a_removed_source() {
    use crate::state::{Opt, Purpose};
    let mut files = op_files();
    for (id, card) in [
        ("Q3-Producer", r#"{"id":"Q3-Producer","name":"Workshop Producer","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},"effects":[{"trigger":"activate","actions":[
            {"block":"reveal","filter":{"side":"self","zone":"hand","kind":"character"},"chooser":"self","pick":{"min":0,"max":2}},
            {"block":"play","filter":{"side":"self","zone":"hand","kind":"character","face_up":true},"chooser":"self","pick":{"min":1,"max":1},"group_entries":true},
            {"block":"play","filter":{"side":"self","zone":"hand","kind":"character","face_up":true},"chooser":"self","pick":{"min":1,"max":1},"rested":true,"group_entries":true}
        ]}],"text":"Invented test card."}"#),
        ("Q3-Runner", r#"{"id":"Q3-Runner","name":"Workshop Runner","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},"effects":[{"trigger":"on-play","actions":[{"block":"draw","count":1}]}],"text":"Invented test card."}"#),
    ] {
        files.push((format!("cards/test/{id}.json"), card.into()));
    }
    let (_, deck) = files.iter_mut().find(|(path, _)| path == "decks/test-red.json").unwrap();
    *deck = deck.replace("TC-R01", "Q3-Producer").replace("TC-R02", "Q3-Runner");
    let game = std::sync::Arc::new(crate::Game::load(&files).unwrap());
    let relocate = |state: &mut State, id: &str, destination: usize| {
        let (zone, index) = [0, 1, 3].into_iter().find_map(|zone| {
            state.players[0].zones[zone].iter().position(|card| card.def == game.card_index[id]).map(|index| (zone, index))
        }).unwrap();
        let card = state.players[0].zones[zone].remove(index);
        let handle = card.handle;
        state.players[0].zones[destination].push(card);
        handle
    };
    for remove_first in [false, true] {
        let mut state = (1..=20).map(|seed| start(&game, seed)).find(|state| state.active == 0).unwrap();
        let source = relocate(&mut state, "Q3-Producer", 5);
        if remove_first {
            for _ in 0..3 {
                relocate(&mut state, "TC-R03", 5);
            }
        }
        let first = relocate(&mut state, "Q3-Runner", 1);
        let second = relocate(&mut state, "Q3-Runner", 1);
        assert_ne!(first, second);
        let deck_before = n(&state, 0, 0);
        state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
        choose(&mut state, first);
        choose(&mut state, second);
        choose(&mut state, first);
        assert_eq!(n(&state, 0, 0), deck_before);
        choose(&mut state, second);
        if remove_first {
            assert_eq!(purpose(&state), Some(Purpose::Replace));
            assert_eq!(n(&state, 0, 0), deck_before);
            let mut loaded = State::load_save_str(game.clone(), &state.save_string()).unwrap();
            assert_eq!(state.legal_choices(), loaded.legal_choices());
            assert_eq!(state.legal_choices(), state.observe(0).sample(game.clone(), 5).unwrap().legal_choices());
            choose(&mut loaded, first);
            choose(&mut state, first);
            assert_eq!(state.state_hash(), loaded.state_hash());
            assert_eq!(purpose(&state), None);
            assert_eq!(n(&state, 0, 0), deck_before - 1);
        } else {
            assert_eq!(purpose(&state), Some(Purpose::Order));
            assert!(!inst(&state, first).rested);
            assert!(inst(&state, second).rested);
            assert_eq!(options(&state).len(), 2);
            assert!(options(&state).contains(&Opt::Trigger { card: first, effect: 0 }));
            state.apply(Opt::Trigger { card: second, effect: 0 }.choice()).unwrap();
            assert_eq!(n(&state, 0, 0), deck_before - 2);
        }
    }
}

#[test]
fn qa_op01_p2_r4_announces_only_the_chosen_unit_before_making_room() {
    let game = with_cards(&[r#"{"id":"Q3-Stagehand","name":"Workshop Stagehand","kind":"character","colors":["red"],
        "stats":{"cost":0,"power":3000},"text":"Invented test card.","effects":[{"trigger":"activate","actions":[
            {"block":"play","filter":{"zone":"hand","side":"self","kind":"character","names":{"any":["Workshop Stagehand"]}},"cost":{"free":true}}
        ]}]}"#]);
    let mut state = table_in(&game);
    let source = unit(&mut state, 0, "Q3-Stagehand");
    let occupants: Vec<_> = (0..4).map(|_| unit(&mut state, 0, "Q3-Stagehand")).collect();
    let announced = hand(&mut state, 0, "Q3-Stagehand");
    let other = hand(&mut state, 0, "Q3-Stagehand");
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    choose(&mut state, announced);
    assert_eq!(purpose(&state), Some(crate::state::Purpose::Replace));
    assert!(state.players[0].zones[1].iter().find(|card| card.handle == announced).unwrap().face_up);
    assert!(!state.players[0].zones[1].iter().find(|card| card.handle == other).unwrap().face_up);
    let observation = state.observe(1);
    let visible = &observation.view.players[0].zones[1].face_up;
    assert_eq!(visible.iter().map(|entry| entry.card.handle).collect::<Vec<_>>(), vec![announced]);
    choose(&mut state, occupants[0]);
    assert_eq!(where_is(&state, announced), Some((0, 5)));
    assert_eq!(where_is(&state, other), Some((0, 1)));
}

#[test]
fn cr_11_2_implicit_move_reveals_close_at_their_own_effect_or_cost() {
    let game = with_cards(&[r#"{"id":"Q3-Pack","name":"Workshop Pack","kind":"character","colors":["red"],
        "stats":{"cost":0,"power":3000},"text":"Invented test card.","effects":[
            {"trigger":"activate","cost":{"buffer_cards":{"count":1,"from":"top","to":"hand"}},"actions":[
                {"block":"take-buffer","count":1,"to":"hand"},
                {"block":"may","actions":[{"block":"draw","count":1}]}]}]}"#]);
    let mut state = table_in(&game);
    let card = unit(&mut state, 0, "Q3-Pack");
    let cost_card = state.players[0].zones[3][0].handle;
    let moved_card = state.players[0].zones[3][1].handle;
    state.apply(Choice::Activate { card, effect: 0 }).unwrap();
    assert_eq!(where_is(&state, cost_card), Some((0, 1)));
    assert!(!inst(&state, cost_card).face_up);
    assert_eq!(where_is(&state, moved_card), Some((0, 1)));
    assert!(inst(&state, moved_card).face_up);
    assert_eq!(state.view(1).players[0].turn_log.iter().filter(|entry| entry.kind == "revealed").count(), 2);
    say(&mut state, false);
    assert!(!inst(&state, moved_card).face_up);
}

#[test]
fn qa_op04_p8_r3_and_qa_op09_p8_r5_protected_picks_are_legal_but_do_not_move() {
    let game = with_cards(&[
        r#"{"id":"Q3-Valve","name":"Workshop Valve","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
        "text":"Invented test card.","effects":[
            {"trigger":"activate","actions":[{"block":"remove","chooser":"self","pick":{"min":1,"max":1},
              "filter":{"side":"self","zone":"character","other_than_source":true}}]},
            {"trigger":"activate","actions":[{"block":"move","to":"hand","chooser":"opponent","pick":{"min":1,"max":1},
              "filter":{"side":"opponent","zone":"character"}}]},
            {"trigger":"activate","cost":{"choose":[{"block":"remove","count":1,"filter":{"side":"self","zone":"character",
                "names":{"any":["Workshop Cover"]}}}]},"actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q3-Cover","name":"Workshop Cover","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
        "text":"Invented test card.","flags":["cannot-be-koed-by-effects","cannot-be-removed-by-opponent-effects"]}"#,
    ]);
    let mut state = table_in(&game);
    let source = unit(&mut state, 0, "Q3-Valve");
    let ours = unit(&mut state, 0, "Q3-Cover");
    let theirs = unit(&mut state, 1, "Q3-Cover");
    for seat in 0..2 {
        unit(&mut state, seat, "Q3-Valve");
    }
    assert!(!state.legal_choices().contains(&Choice::Activate { card: source, effect: 2 }));
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    assert!(card_options(&state).contains(&ours));
    choose(&mut state, ours);
    assert_eq!(where_is(&state, ours), Some((0, 5)));
    state.apply(Choice::Activate { card: source, effect: 1 }).unwrap();
    assert_eq!(state.prompt.as_ref().unwrap().player, 1);
    assert!(card_options(&state).contains(&theirs));
    choose(&mut state, theirs);
    assert_eq!(where_is(&state, theirs), Some((1, 5)));
}

#[test]
fn qa_eb02_p3_r3_battle_protection_does_not_extend_to_new_arrivals() {
    let game = with_cards(&[r#"{"id":"Q3-Shield","name":"Workshop Shield","kind":"character","colors":["red"],
        "stats":{"cost":0,"power":3000},"text":"Invented test card.","effects":[{"trigger":"activate","actions":[
            {"block":"player-rule","rule":"replace","instead_of":"instead-of-destroy-in-battle","filter":{"kind":"character"},
             "discard":1,"snapshot":true,"who":"opponent"}
        ]}]}"#]);
    let mut state = table_in(&game);
    let source = unit(&mut state, 0, "Q3-Shield");
    let original = unit(&mut state, 1, "Q3-Shield");
    let returning = unit(&mut state, 1, "Q3-Shield");
    let payment = hand(&mut state, 1, "Q3-Shield");
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    let (_, zone, index) = state.locate(returning).unwrap();
    let card = state.take_from(1, zone, index);
    state.put_at(1, zone, card, false);
    let late = unit(&mut state, 1, "Q3-Shield");
    assert_eq!(state.players[1].rules[0].eligible, Some(vec![original]));
    for target in [original, returning, late] {
        let (_, zone, index) = state.locate(target).unwrap();
        state.players[1].zones[zone][index].rested = true;
    }
    let attacker = leader(&state, 0);
    let mut protected = state.clone();
    attack_unit(&mut protected, attacker, original);
    pass_all(&mut protected);
    assert_eq!(purpose(&protected), Some(crate::state::Purpose::ReplaceInstead));
    choose(&mut protected, payment);
    assert_eq!(where_is(&protected, original), Some((1, 5)));
    for target in [returning, late] {
        let mut unprotected = state.clone();
        attack_unit(&mut unprotected, attacker, target);
        pass_all(&mut unprotected);
        assert_eq!(where_is(&unprotected, target), Some((1, 2)));
        assert_eq!(where_is(&unprotected, payment), Some((1, 1)));
    }
}

#[test]
fn qa_op03_p1_r6_the_defending_primary_reacts_only_after_an_unredirected_attack() {
    let game = with_cards(&[
        r#"{"id":"Q3-Captain","name":"Workshop Captain","kind":"leader","colors":["green"],
            "stats":{"power":5000,"life":5},"text":"Invented test card.","effects":[{"trigger":"on-attacked-after-redirect",
            "optional":true,"actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q3-Guard","name":"Workshop Guard","kind":"character","colors":["green"],
            "stats":{"cost":0,"power":3000},"flags":["blocker"],"text":"Invented test card."}"#,
    ]);
    let mut initial = table_in(&game);
    initial.players[1].zones[4][0].def = game.card_index["Q3-Captain"];
    let guard = unit(&mut initial, 1, "Q3-Guard");
    let attacker = leader(&initial, 0);
    for redirect in [false, true] {
        let mut state = initial.clone();
        attack_leader(&mut state, attacker, 1);
        let block = crate::state::Opt::Redirect(guard).choice();
        assert!(state.legal_choices().contains(&block));
        state.apply(if redirect { block } else { Choice::Pass }).unwrap();
        if redirect {
            pass_all(&mut state);
            assert_eq!(n(&state, 1, 1), 0);
        } else {
            assert!(state.legal_choices().contains(&Choice::Answer { yes: true }));
            say(&mut state, true);
            assert_eq!(n(&state, 1, 1), 1);
        }
    }
}

#[test]
fn explicit_end_phase_durations_expire_before_during_turn_durations() {
    let (game, mut state) = workshop_fixture(&[("TC-R01", "Q2-Clock", r#"{"id":"Q2-Clock","name":"Workshop Clock","kind":"character","colors":["red"],
        "stats":{"cost":0,"power":3000},"text":"Invented test card.","effects":[{"trigger":"activate","actions":[
            {"block":"bonus","stat":"power","amount":1000,"target":"self","duration":"end-phase"},
            {"block":"bonus","stat":"power","amount":2000,"target":"self"},
            {"block":"grant-flag","flag":"blocker","target":"self","duration":"end-phase"},
            {"block":"set-base","stat":"power","value":4000,"target":"self","duration":"end-phase"},
            {"block":"player-rule","rule":"no-block","who":"opponent","duration":"end-phase"},
            {"block":"delayed","actions":[{"block":"check","conditions":[{"cond":"count","filter":{"side":"self","zone":"character",
             "only_source":true,"stats":[{"stat":"power","op":">=","value":7000}]},"op":">=","value":1}]},{"block":"draw","count":1}]}
        ]}]}"#)]);
    let clock = relocate_workshop_card(&mut state, 0, "Q2-Clock", 5);
    let activate = |state: &mut State, card: Handle| state.apply(Choice::Activate { card, effect: 0 }).unwrap();
    activate(&mut state, clock);
    assert_eq!(power(&state, clock), 7000);
    assert!(has_flag(&state, clock, "blocker"));
    assert_eq!(state.players[1].rules.len(), 1);
    assert!(state.save_string().contains("\"until_end_phase\":true"));
    let mut boundary = state.clone();
    boundary.expire_end_phase();
    assert_eq!(power(&boundary, clock), 5000);
    assert!(!has_flag(&boundary, clock, "blocker"));
    assert!(boundary.players[1].rules.is_empty());

    let before = state.players[0].zones[1].len();
    end_phase(&mut state);
    assert_eq!(purpose(&state), Some(crate::state::Purpose::EndPhaseOrder));
    assert_eq!(state.prompt.as_ref().unwrap().player, 0, "a rule on an opponent expires for its controller");
    assert_eq!(options(&state).len(), 2, "the stat, base, flag and opposing rule share an expiry");
    let loaded = assert_prompt_round_trip(&state, &game, 0);
    for (index, draws) in [(0, 1), (1, 0)] {
        let mut branch = state.clone();
        let mut loaded = loaded.clone();
        branch.apply(Choice::Mode { index }).unwrap();
        loaded.apply(Choice::Mode { index }).unwrap();
        assert_eq!(branch.state_hash(), loaded.state_hash());
        assert_eq!(branch.players[0].zones[1].len(), before + draws);
        assert_eq!(power(&branch, clock), 3000);
        assert!(branch.players[1].rules.is_empty());
    }
}

#[test]
fn cr_6_6_1_2_both_controllers_order_their_end_phase_work_in_turn_order() {
    let clock = |id: &str, color: &str| json!({"id":id,"name":id,"kind":"character","colors":[color],"stats":{"cost":0,"power":3000},
        "effects":[{"trigger":"activate","actions":[
            {"block":"bonus","stat":"power","amount":1000,"target":"self","duration":"end-phase"},
            {"block":"delayed","actions":[{"block":"draw","count":1}]}
        ]}]}).to_string();
    let (game, mut state) = workshop_fixture(&[("TC-R01", "Q4-Clock-A", &clock("Q4-Clock-A", "red")),
        ("TC-R10", "Q4-Clock-B", &clock("Q4-Clock-B", "green"))]);
    let sources = [relocate_workshop_card(&mut state, 0, "Q4-Clock-A", 5), relocate_workshop_card(&mut state, 1, "Q4-Clock-B", 5)];
    for (player, source) in sources.into_iter().enumerate() {
        let def = inst(&state, source).def;
        state.stack.push(crate::state::Task::Effect(crate::state::EffectTask { player, source, def, effect: 0, stage: 2,
            action: 0, sub: 0, chosen: None, number: None, expiry_group: None }));
        state.run_tasks();
    }
    let counts = [n(&state, 0, 1), n(&state, 1, 1)];
    end_phase(&mut state);
    for player in [0, 1] {
        assert_eq!(purpose(&state), Some(crate::state::Purpose::EndPhaseOrder));
        assert_eq!(state.prompt.as_ref().unwrap().player, player);
        assert_prompt_round_trip(&state, &game, player);
        assert_eq!(n(&state, player, 1), counts[player]);
        state.apply(Choice::Mode { index: player }).unwrap();
        assert_eq!(power(&state, sources[player]), 3000);
        if player == 0 {
            assert_eq!(n(&state, 0, 1), counts[0] + 1);
            assert_eq!(power(&state, sources[1]), 4000);
        }
    }
    assert!(state.legal_choices().contains(&Choice::EndPhase));
}

#[test]
fn cr_8_1_3_4_2_single_and_simultaneous_payments_round_trip_at_the_order_choice() {
    let (game, initial) = workshop_fixture(&[
        ("TC-R01", "Q4-Sweep", r#"{"id":"Q4-Sweep","name":"Workshop Sweep","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},"effects":[
            {"trigger":"activate","actions":[{"block":"remove","chooser":"all","filter":{"side":"opponent","zone":"character","names":{"any":["Workshop Pair"]}}}]},
            {"trigger":"activate","actions":[{"block":"remove","chooser":"self","pick":{"min":1,"max":1},"filter":{"side":"opponent","zone":"character","names":{"any":["Workshop Pair"]}}}]}
        ]}"#),
        ("TC-R10", "Q4-Pair", r#"{"id":"Q4-Pair","name":"Workshop Pair","kind":"character","colors":["green"],"stats":{"cost":0,"power":3000}}"#),
        ("TC-R13", "Q4-Team", r#"{"id":"Q4-Team","name":"Workshop Team","kind":"character","colors":["green"],"stats":{"cost":0,"power":3000},"effects":[
            {"trigger":"instead-of-destroy","by":"opponent","when":{"side":"self","names":{"any":["Workshop Pair"]}},"cost":{"tire_self":true},"actions":[]},
            {"trigger":"instead-of-destroy","by":"opponent","when":{"side":"self","names":{"any":["Workshop Pair"]}},"cost":{"move_self":{"to":"trash"}},"actions":[]}
        ]}"#),
    ]);
    for effect in [0, 1] {
        let mut state = initial.clone();
        let sweep = relocate_workshop_card(&mut state, 0, "Q4-Sweep", 5);
        let target = relocate_workshop_card(&mut state, 1, "Q4-Pair", 5);
        let witness = relocate_workshop_card(&mut state, 1, "Q4-Team", 5);
        state.apply(Choice::Activate { card: sweep, effect }).unwrap();
        assert_eq!(purpose(&state), Some(crate::state::Purpose::ReplacementOrder));
        let mut loaded = assert_prompt_round_trip(&state, &game, 1);
        for branch in [&mut state, &mut loaded] {
            branch.apply(Choice::Mode { index: 1 }).unwrap();
            say(branch, false);
            say(branch, true);
            assert!(inst(branch, witness).rested);
            assert_eq!(where_is(branch, target), Some((1, 5)));
        }
        assert_eq!(state.state_hash(), loaded.state_hash());
    }
}

#[test]
fn cr_11_2_1_ordered_hand_payments_disclose_identities_not_the_order() {
    use crate::catalog::MarkKind;
    let (game, mut state) = workshop_fixture(&[("TC-R01", "Q4-Packer", r#"{"id":"Q4-Packer","name":"Workshop Packer","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
        "effects":[{"trigger":"activate","cost":{"move_self":{"to":"deck"},"choose":[{"block":"move","to":"deck","count":2,"order":true,"private":true,
            "filter":{"side":"self","zone":"hand"}}]},"actions":[{"block":"draw","count":1}]}] }"#)]);
    let packer = relocate_workshop_card(&mut state, 0, "Q4-Packer", 5);
    let first = relocate_workshop_card(&mut state, 0, "TC-R02", 1);
    let second = relocate_workshop_card(&mut state, 0, "TC-R03", 1);
    let mut expected = [inst(&state, first).def, inst(&state, second).def];
    expected.sort_unstable();
    let reveals = |state: &State| state.players[0].turn_log.iter().filter(|mark| mark.kind == MarkKind::Revealed).map(|mark| (mark.def, mark.unit)).collect::<Vec<_>>();
    state.apply(Choice::Activate { card: packer, effect: 0 }).unwrap();
    for picks in [[first, second], [second, first]] {
        let mut branch = state.clone();
        choose(&mut branch, picks[0]);
        assert!(reveals(&branch).is_empty());
        assert_prompt_round_trip(&branch, &game, 0);
        choose(&mut branch, picks[1]);
        assert_eq!(purpose(&branch), Some(crate::state::Purpose::BottomOrder));
        assert_eq!(reveals(&branch), expected.map(|def| (def, None)));
        assert!(!inst(&branch, first).face_up && !inst(&branch, second).face_up);
        assert_prompt_round_trip(&branch, &game, 0);
        choose(&mut branch, packer);
        choose(&mut branch, second);
        assert_eq!(reveals(&branch), expected.map(|def| (def, None)));
        assert!(branch.players[0].zones[0].iter().rev().take(3).map(|card| card.handle).eq([first, second, packer]));
    }
}

#[test]
fn cr_8_6_1_separate_entry_groups_wait_for_the_original_effect_but_do_not_mix() {
    let play = json!({"block":"play","group_entries":true,"chooser":"self","pick":{"min":1,"max":1},
        "filter":{"side":"self","zone":"hand","names":{"any":["Workshop Porter"]}}});
    let mut new_group = play.clone();
    new_group["entry_group_start"] = json!(true);
    let builder = json!({"id":"Q4-Builder","name":"Workshop Builder","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
        "effects":[{"trigger":"activate","actions":[play.clone(),play.clone(),new_group,play,{"block":"draw","count":1}]}]}).to_string();
    let (game, mut state) = workshop_fixture(&[("TC-R01", "Q4-Builder", &builder),
        ("TC-R02", "Q4-Porter", r#"{"id":"Q4-Porter","name":"Workshop Porter","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "effects":[{"trigger":"on-play","actions":[{"block":"draw","count":1}]}]}"#)]);
    let source = relocate_workshop_card(&mut state, 0, "Q4-Builder", 5);
    let mut porters: Vec<_> = state.players[0].zones[1].iter().filter(|card| card.def == game.card_index["Q4-Porter"]).map(|card| card.handle).collect();
    while porters.len() < 4 {
        porters.push(relocate_workshop_card(&mut state, 0, "Q4-Porter", 1));
    }
    let deck = n(&state, 0, 0);
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    for &porter in &porters {
        assert_eq!(purpose(&state), Some(crate::state::Purpose::Pick));
        choose(&mut state, porter);
    }
    assert_eq!(n(&state, 0, 0), deck - 1);
    assert_prompt_round_trip(&state, &game, 0);
    for pair in porters.chunks_exact(2) {
        assert_eq!(purpose(&state), Some(crate::state::Purpose::Order));
        assert_eq!(state.legal_choices(), [pair[1], pair[0]].map(|card| Choice::Trigger { card, effect: 0 }));
        state.apply(Choice::Trigger { card: pair[0], effect: 0 }).unwrap();
    }
    assert_eq!(n(&state, 0, 0), deck - 5);
}

#[test]
fn cr_8_1_3_4_2_competing_group_payments_can_be_considered_in_either_order() {
    let card = |id: &str, effects: serde_json::Value| json!({"id":id,"name":id,"kind":"character","colors":["red"],
        "stats":{"cost":0,"power":3000},"text":"Invented test card.","effects":effects}).to_string();
    let protection = |cost: serde_json::Value| json!([{"trigger":"instead-of-destroy","by":"opponent",
        "when":{"side":"self","names":{"any":["Workshop Pair"]}},"cost":cost,"actions":[]}]);
    let game = with_cards(&[
        &card("Workshop Sweep", json!([{"trigger":"activate","actions":[{"block":"remove","chooser":"all","filter":{"side":"opponent","zone":"character"}}]}])),
        &card("Workshop Brace", protection(json!({"tire_self":true}))),
        &card("Workshop Release", protection(json!({"move_self":{"to":"trash"}}))),
        &card("Workshop Pair", json!([])),
    ]);
    let mut state = table_in(&game);
    let sweep = unit(&mut state, 0, "Workshop Sweep");
    let brace = unit(&mut state, 1, "Workshop Brace");
    let release = unit(&mut state, 1, "Workshop Release");
    let members = [unit(&mut state, 1, "Workshop Pair"), unit(&mut state, 1, "Workshop Pair")];
    state.apply(Choice::Activate { card: sweep, effect: 0 }).unwrap();
    assert_eq!(purpose(&state), Some(crate::state::Purpose::ReplacementOrder));
    assert_eq!(state.prompt.as_ref().unwrap().player, 1);
    let choices = state.group_replacement_order();
    assert_eq!(choices.len(), 2);
    for (index, chosen) in choices.iter().enumerate() {
        let mut branch = state.clone();
        branch.apply(Choice::Mode { index }).unwrap();
        assert_eq!(purpose(&branch), Some(crate::state::Purpose::ReplaceMay));
        say(&mut branch, true);
        for member in members {
            assert_eq!(where_is(&branch, member), Some((1, 5)));
        }
        assert_eq!(where_is(&branch, brace), Some((1, 2)));
        assert_eq!(where_is(&branch, release), Some((1, 2)));
        assert!(branch.prompt.is_none());
        assert!([brace, release].contains(&chosen.replacement.2));
    }
    state.apply(Choice::Mode { index: 1 }).unwrap();
    say(&mut state, false);
    assert_eq!(purpose(&state), Some(crate::state::Purpose::ReplaceMay));
    say(&mut state, false);
    assert!(members.into_iter().all(|member| where_is(&state, member) == Some((1, 2))));
}

#[test]
fn an_opponent_turn_duration_can_end_on_the_current_turn() {
    let game = with_cards(&[r#"{"id":"Q2-Watch","name":"Workshop Watch","kind":"character","colors":["red"],
        "stats":{"cost":0,"power":3000},"text":"Invented test card.","effects":[{"trigger":"on-opponent-attack","actions":[
            {"block":"bonus","stat":"power","amount":1000,"target":"self","duration":"end-phase-of-opponent-turn"}
        ]}]}"#]);
    let mut state = table_in(&game);
    let watch = unit(&mut state, 1, "Q2-Watch");
    let attacker = leader(&state, 0);
    let defender = leader(&state, 1);
    attack_unit(&mut state, attacker, defender);
    settle(&mut state);
    pass_all(&mut state);
    if purpose(&state) == Some(crate::state::Purpose::Taken) {
        say(&mut state, false);
    }
    assert_eq!(power(&state, watch), 4000);
    end_phase(&mut state);
    assert_eq!(power(&state, watch), 3000);
}

#[test]
fn continuous_conditions_follow_a_dependency_chain_until_stable() {
    let card = |name: &str, condition: &str| {
        json!({"id": name, "name": name, "kind": "character", "colors": ["red"], "stats": {"cost": 0, "power": 3000},
            "text": "Invented test card.", "continuous": [{"stat": "power", "amount": 1000,
                "conditions": [{"cond": "count", "filter": {"zone": "character", "names": {"any": [condition]},
                    "stats": [{"stat": "power", "op": ">=", "value": 4000}]}, "op": ">=", "value": 1}]}]}).to_string()
    };
    let end = card("Q2-Output", "Q2-Relay");
    let middle = card("Q2-Relay", "Q2-Source");
    let source = r#"{"id":"Q2-Source","name":"Q2-Source","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},"text":"Invented test card."}"#;
    let game = with_cards(&[&end, &middle, source]);
    let mut state = table_in(&game);
    let output = unit(&mut state, 0, "Q2-Output");
    unit(&mut state, 0, "Q2-Relay");
    assert_eq!(power(&state, output), 3000);
    unit(&mut state, 0, "Q2-Source");
    assert_eq!(power(&state, output), 4000);
}

#[test]
fn qa_op17_p4_r6_only_the_highest_counter_applies() {
    let game = with_cards(&[
        r#"{"id":"Q3-Ruler","name":"Workshop Ruler","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","continuous":[{"set_base":{"stat":"counter","value":2000},"filter":{"side":"self","zone":"hand","kind":"character"}}]}"#,
        r#"{"id":"Q3-Spring","name":"Workshop Spring","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","continuous":[{"stat":"counter","amount":1000,"filter":{"side":"self","zone":"hand","kind":"character"}}]}"#,
        r#"{"id":"Q3-Weight","name":"Workshop Weight","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000,"counter":3000},
            "text":"Invented test card."}"#,
    ]);
    let mut state = table_in(&game);
    unit(&mut state, 1, "Q3-Ruler");
    unit(&mut state, 1, "Q3-Spring");
    let low = hand(&mut state, 1, "Q3-Spring");
    let high = hand(&mut state, 1, "Q3-Weight");
    let stat = state.game.0.ruleset.stats.iter().position(|stat| stat == "counter").unwrap();
    assert_eq!(state.ctx().stat(1, 1, inst(&state, low), stat), 2000);
    assert_eq!(state.ctx().stat(1, 1, inst(&state, high), stat), 3000);
}

#[test]
fn qa_op03_p7_r1_a_fixed_zero_survives_the_removal_of_the_earlier_modifier() {
    let game = with_cards(&[
        r#"{"id":"Q3-Vice","name":"Workshop Vice","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","continuous":[{"stat":"cost","amount":-5,"filter":{"side":"opponent","zone":"character"}}]}"#,
        r#"{"id":"Q3-Fastener","name":"Workshop Fastener","kind":"character","colors":["red"],"stats":{"cost":6,"power":3000},"text":"Invented test card."}"#,
        r#"{"id":"Q3-Stop","name":"Workshop Stop","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},"text":"Invented test card.",
            "effects":[{"trigger":"activate","actions":[{"block":"bonus","stat":"cost","amount":0,"to_zero":true,"target":"chosen","duration":"end-phase",
                "filter":{"side":"opponent","zone":"character"},"chooser":"self","pick":{"min":1,"max":1}}]},
                {"trigger":"activate","actions":[{"block":"remove","filter":{"side":"self","zone":"character","names":{"any":["Workshop Vice"]}},"chooser":"all"}]}]}"#,
    ]);
    let mut state = table_in(&game);
    let operator = unit(&mut state, 0, "Q3-Stop");
    let vice = unit(&mut state, 0, "Q3-Vice");
    let target = unit(&mut state, 1, "Q3-Fastener");
    let cost = |state: &State| state.ctx().stat(1, 5, inst(state, target), 0);
    assert_eq!(cost(&state), 1);
    state.apply(Choice::Activate { card: operator, effect: 0 }).unwrap();
    assert_eq!(cost(&state), 0);
    assert_eq!(state.ctx().base_value(1, 5, inst(&state, target), 0), 6);
    state.apply(Choice::Activate { card: operator, effect: 1 }).unwrap();
    assert_eq!(where_is(&state, vice), Some((0, 2)));
    assert_eq!(cost(&state), 0);
    state.expire_end_phase();
    assert_eq!(cost(&state), 6);
}

#[test]
fn damage_trigger_is_public_but_not_in_hand_or_discard_until_it_finishes() {
    let game = with_cards(&[r#"{"id":"Q2-Flare","name":"Workshop Flare","kind":"event","colors":["red"],"stats":{"cost":0},
        "text":"Invented test card.","effects":[{"trigger":"on-taken","actions":[
            {"block":"check","conditions":[{"cond":"count","filter":{"zones":["hand","trash"],"only_source":true},"op":"==","value":0}]},
            {"block":"may","actions":[{"block":"draw","count":1}]}
        ]}]}"#]);
    let mut state = table_in(&game);
    let source = put(&mut state, 1, 3, "Q2-Flare");
    let held = state.players[1].zones[3].pop().unwrap();
    state.players[1].zones[3].insert(0, held);
    state.deal_damage(1, 1, false);
    state.run_tasks();
    assert_eq!(where_is(&state, source), Some((1, 10)));
    assert_eq!(n(&state, 1, 1), 0);
    assert!(!serde_json::to_string(&state.observe(0)).unwrap().contains("Q2-Flare"));
    assert!(serde_json::to_string(&state.observe(1)).unwrap().contains("Q2-Flare"));
    say(&mut state, true);
    assert_eq!(purpose(&state), Some(crate::state::Purpose::May));
    assert_eq!(where_is(&state, source), Some((1, 9)));
    assert!(serde_json::to_string(&state.observe(0)).unwrap().contains("Q2-Flare"));
    assert!(state.save_string().contains("finish-taken"));
    say(&mut state, true);
    assert_eq!(where_is(&state, source), Some((1, 2)));
}

#[test]
fn qa_op09_p3_r6_a_taken_card_can_invoke_a_negated_timing_without_paying_for_it() {
    let game = with_cards(&[
        r#"{"id":"Q3-Bell","name":"Workshop Bell","kind":"character","colors":["green"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[
             {"trigger":"on-play","cost":{"discard":{"count":1}},"actions":[{"block":"draw","count":1}]},
             {"trigger":"on-taken","invoked_timing":"on-play","cost":{"discard":{"count":1}},"actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q3-Quiet","name":"Quiet Workshop","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"activate","actions":[
            {"block":"player-rule","rule":"negate-triggers","triggers":["on-play"],"who":"opponent"}]}]}"#,
    ]);
    let mut initial = table_in(&game);
    let source = unit(&mut initial, 0, "Q3-Quiet");
    let taken = put(&mut initial, 1, 3, "Q3-Bell");
    initial.players[1].zones[3].rotate_right(1);
    for (negated, accept, payable) in [(true, true, false), (true, true, true), (true, false, true), (false, true, true)] {
        let mut state = initial.clone();
        let payment = payable.then(|| hand(&mut state, 1, "Q3-Bell"));
        if negated {
            state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
        }
        state.deal_damage(1, 1, false);
        state.run_tasks();
        say(&mut state, accept);
        if !negated {
            choose(&mut state, payment.unwrap());
            assert_eq!(where_is(&state, payment.unwrap()), Some((1, 2)));
            assert_eq!(n(&state, 1, 1), 1);
        } else if let Some(payment) = payment {
            assert_eq!(where_is(&state, payment), Some((1, 1)));
        }
        assert_eq!(where_is(&state, taken), Some((1, if accept { 2 } else { 1 })));
    }
}

#[test]
fn qa_op12_p8_r7_a_taken_unit_effect_is_not_a_unit_kind_play_cause() {
    let game = with_cards(&[
        r#"{"id":"Q3-Arrival","name":"Workshop Arrival","kind":"character","colors":["green"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-taken","actions":[{"block":"play","source":"self"}]}]}"#,
        r#"{"id":"Q3-Operator","name":"Workshop Operator","kind":"character","colors":["green"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"activate","actions":[{"block":"play","cost":{"free":true},
                "filter":{"side":"self","zone":"hand","kind":"character"}}]}]}"#,
        r#"{"id":"Q3-Spotter","name":"Workshop Spotter","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-card-played","when":{"side":"opponent","kind":"character"},
            "by_card":{"side":"any","kind":"character"},"exclude_taken_cause":true,"actions":[{"block":"draw","count":1}]}]}"#,
    ]);
    let mut state = table_in(&game);
    unit(&mut state, 0, "Q3-Spotter");
    let arrival = put(&mut state, 1, 3, "Q3-Arrival");
    state.players[1].zones[3].rotate_right(1);
    state.deal_damage(1, 1, false);
    state.run_tasks();
    say(&mut state, true);
    assert_eq!(where_is(&state, arrival), Some((1, 5)));
    assert_eq!(n(&state, 0, 1), 0);
    state.active = 1;
    let operator = unit(&mut state, 1, "Q3-Operator");
    let from_hand = hand(&mut state, 1, "Q3-Arrival");
    state.apply(Choice::Activate { card: operator, effect: 0 }).unwrap();
    if purpose(&state).is_some() {
        choose(&mut state, from_hand);
    }
    assert_eq!(where_is(&state, from_hand), Some((1, 5)));
    assert_eq!(n(&state, 0, 1), 1);
}

#[test]
fn qa_rules_p6_r2_a_damage_check_does_not_supply_hand_costs_or_disclose_a_failed_trigger() {
    let game = with_cards(&[r#"{"id":"Q3-Parcel","name":"Workshop Parcel","kind":"event","colors":["red"],"stats":{"cost":0},
        "text":"Invented test card.","effects":[{"trigger":"on-taken","cost":{"discard":{"count":1}},"actions":[{"block":"draw","count":1}]}]}"#]);
    let mut state = table_in(&game);
    let checked = put(&mut state, 1, 3, "Q3-Parcel");
    state.players[1].zones[3].rotate_right(1);
    state.deal_damage(1, 1, false);
    state.run_tasks();
    assert_eq!(where_is(&state, checked), Some((1, 10)));
    let mut declined = state.clone();
    say(&mut declined, false);
    say(&mut state, true);
    assert_eq!(where_is(&state, checked), Some((1, 1)));
    assert_eq!(state.observe(0), declined.observe(0));
    assert!(!serde_json::to_string(&state.observe(0)).unwrap().contains("Q3-Parcel"));
}

#[test]
fn qa_op04_p7_r3_trigger_payment_and_play_reactions_share_an_order_even_without_damage_watchers() {
    let game = with_cards(&[
        r#"{"id":"Q3-Workshop","name":"Workshop Ledger","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-resources-returned","actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q3-Arriver","name":"Workshop Operator","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-taken","cost":{"return_resources":1},"actions":[{"block":"play","source":"self"}]},
            {"trigger":"on-play","actions":[{"block":"draw","count":1}]}]}"#,
    ]);
    let mut state = table_in(&game);
    let watcher = unit(&mut state, 1, "Q3-Workshop");
    let arriving = put(&mut state, 1, 3, "Q3-Arriver");
    state.players[1].zones[3].rotate_right(1);
    dons(&mut state, 1, 1);
    state.deal_damage(1, 1, false);
    state.run_tasks();
    say(&mut state, true);
    assert_eq!(purpose(&state), Some(crate::state::Purpose::Order));
    assert!(state.legal_choices().contains(&Choice::Trigger { card: arriving, effect: 1 }));
    assert!(state.legal_choices().contains(&Choice::Trigger { card: watcher, effect: 0 }));
    assert_eq!(where_is(&state, arriving), Some((1, 5)));
    assert_eq!(n(&state, 1, 1), 0);
    settle(&mut state);
    assert_eq!(n(&state, 1, 1), 2);
}

#[test]
fn qa_prb02_p1_r7_a_removed_attack_observer_does_not_start() {
    let game = with_cards(&[
        r#"{"id":"Q2-Sentinel","name":"Workshop Sentinel","kind":"character","colors":["red"],
            "stats":{"cost":0,"power":3000},"text":"Invented test card.","effects":[{"trigger":"on-opponent-attack",
            "actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q2-Raider","name":"Workshop Raider","kind":"character","colors":["red"],
            "stats":{"cost":0,"power":3000},"text":"Invented test card.","effects":[{"trigger":"on-attack",
            "actions":[{"block":"remove","filter":{"side":"opponent","zone":"character"},"chooser":"self","pick":{"min":0,"max":1}}]}]}"#,
    ]);
    let mut initial = table_in(&game);
    let sentinel = unit(&mut initial, 1, "Q2-Sentinel");
    let raider = unit(&mut initial, 0, "Q2-Raider");
    let initial_hand = n(&initial, 1, 1);
    for remove in [false, true] {
        let mut state = initial.clone();
        attack_leader(&mut state, raider, 1);
        if remove { choose(&mut state, sentinel); } else { say(&mut state, false); }
        pass_all(&mut state);
        assert_eq!(n(&state, 1, 1), initial_hand + usize::from(!remove));
        assert_eq!(where_is(&state, sentinel), Some((1, if remove { 2 } else { 5 })));
    }
}

/// CR 10-1-4-1 ("one of your other cards") and qa_rules ("Can I activate the [Blocker] of a Character being attacked? No"): an attacked card never
/// blocks for itself, also when it is given [Blocker] during the attack. Japanese Q1361 only rules
/// that the granted [Blocker] works against the current attack.
#[test]
fn qa_op16_p5_r4_an_attacked_unit_never_blocks_its_own_attack() {
    let game = with_cards(&[
        r#"{"id":"Q2-Lamp","name":"Workshop Lamp","kind":"character","colors":["red"],
            "stats":{"cost":0,"power":4000},"text":"Invented test card.","effects":[{"trigger":"on-opponent-attack",
            "actions":[{"block":"grant-flag","target":"attacked-unit","flag":"blocker"}]}]}"#,
        r#"{"id":"Q2-Climber","name":"Workshop Climber","kind":"character","colors":["red"],
            "stats":{"cost":0,"power":3000},"flags":["can-attack-active"],"text":"Invented test card."}"#,
    ]);
    let mut state = table_in(&game);
    let target = unit(&mut state, 1, "Q2-Lamp");
    let attacker = unit(&mut state, 0, "Q2-Climber");
    attack_unit(&mut state, attacker, target);
    let block = crate::state::Opt::Redirect(target).choice();
    assert!(!state.legal_choices().contains(&block), "the attacked card gained [Blocker] but may not block for itself");
    pass_all(&mut state);
    assert!(!state.players[1].zones[5][0].rested, "no block happened");
    assert_eq!(where_is(&state, target), Some((1, 5)));
}

/// Japanese Q1361: a [Blocker] given "when your opponent attacks" can be used against the current attack, by a DIFFERENT card.
#[test]
fn qa_op16_p5_r4_a_blocker_granted_during_the_attack_blocks_for_another_card() {
    let game = with_cards(&[
        r#"{"id":"Q2-Granter","name":"Workshop Granter","kind":"character","colors":["red"],
            "stats":{"cost":0,"power":4000},"text":"Invented test card.","effects":[{"trigger":"on-opponent-attack","optional":true,
            "actions":[{"block":"grant-flag","chooser":"self","target":"chosen","flag":"blocker","pick":{"min":0,"max":1},
            "filter":{"side":"self","zones":["character"]}}]}]}"#,
        r#"{"id":"Q2-Mate","name":"Workshop Mate","kind":"character","colors":["red"],
            "stats":{"cost":0,"power":2000},"text":"Invented test card."}"#,
        r#"{"id":"Q2-Climber","name":"Workshop Climber","kind":"character","colors":["red"],
            "stats":{"cost":0,"power":3000},"flags":["can-attack-active"],"text":"Invented test card."}"#,
    ]);
    for give_to_attacked in [false, true] {
        let mut state = table_in(&game);
        let granter = unit(&mut state, 1, "Q2-Granter");
        let attacked = unit(&mut state, 1, "Q2-Mate");
        let mate = unit(&mut state, 1, "Q2-Mate");
        let attacker = unit(&mut state, 0, "Q2-Climber");
        attack_unit(&mut state, attacker, attacked);
        if state.legal_choices().contains(&Choice::Answer { yes: true }) {
            say(&mut state, true);
        }
        choose(&mut state, if give_to_attacked { attacked } else { mate });
        let legal = state.legal_choices();
        assert!(!legal.contains(&crate::state::Opt::Redirect(attacked).choice()), "the attacked card is never its own blocker");
        assert!(!legal.contains(&crate::state::Opt::Redirect(granter).choice()), "the unflagged granter cannot block");
        assert_eq!(legal.contains(&crate::state::Opt::Redirect(mate).choice()), !give_to_attacked, "the other card blocks only if it got [Blocker]");
        if !give_to_attacked {
            state.apply(crate::state::Opt::Redirect(mate).choice()).unwrap();
            assert!(inst(&state, mate).rested, "the blocker rests");
            assert!(!inst(&state, attacked).rested);
        }
        pass_all(&mut state);
    }
}

#[test]
fn qa_op01_p4_r2_the_open_counter_window_survives_an_attacker_leaving() {
    let game = with_cards(&[
        r#"{"id":"Q2-Snare","name":"Workshop Snare","kind":"event","colors":["red"],
            "stats":{"cost":0},"text":"Invented test card.","effects":[{"trigger":"on-response","window":"counter",
            "actions":[{"block":"remove","filter":{"side":"opponent","zone":"character"},"chooser":"all"}]}]}"#,
        r#"{"id":"Q2-Reply","name":"Workshop Reply","kind":"event","colors":["red"],
            "stats":{"cost":0},"text":"Invented test card.","effects":[{"trigger":"on-response","window":"counter",
            "actions":[{"block":"draw","count":1}]}]}"#,
    ]);
    let mut state = table_in(&game);
    let raider = unit(&mut state, 0, "TC-R01");
    let snare = hand(&mut state, 1, "Q2-Snare");
    let reply = hand(&mut state, 1, "Q2-Reply");
    let life = n(&state, 1, 3);
    let deck = n(&state, 1, 0);
    attack_leader(&mut state, raider, 1);
    choose(&mut state, snare);
    assert_eq!(where_is(&state, raider), Some((0, 2)));
    assert!(card_options(&state).contains(&reply));
    choose(&mut state, reply);
    pass_all(&mut state);
    assert_eq!(n(&state, 1, 0), deck - 1);
    assert_eq!(n(&state, 1, 3), life);
}

#[test]
fn faq_op15_p3_r5_attached_resource_condition_is_checked_at_declaration() {
    let game = with_cards(&[
        r#"{"id":"Q2-Dynamo","name":"Workshop Dynamo","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-attack","actions":[{"block":"give-resource","count":1,
            "chooser":"self","filter":{"side":"opponent","zone":"character"},"pick":{"min":0,"max":1}}]}]}"#,
        r#"{"id":"Q2-Meter","name":"Workshop Meter","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-opponent-attack","conditions":[{"cond":"attached","op":">=","value":1}],
            "actions":[{"block":"draw","count":1}]}]}"#,
    ]);
    for already_attached in [false, true] {
        let mut state = table_in(&game);
        let source = unit(&mut state, 0, "Q2-Dynamo");
        let observer = unit(&mut state, 1, "Q2-Meter");
        dons(&mut state, 1, 2);
        if already_attached { give(&mut state, 1, observer, 1); }
        state.players[1].zones[8].iter_mut().for_each(|resource| resource.rested = true);
        attack_leader(&mut state, source, 1);
        choose(&mut state, observer);
        pass_all(&mut state);
        assert_eq!(state.players[1].zones[5][0].attached.len(), 1 + usize::from(already_attached));
        assert_eq!(n(&state, 1, 1), usize::from(already_attached));
    }
}

#[test]
fn qa_op03_p4_r3_r5_r6_dealer_reacts_once_before_a_two_point_damage_trigger() {
    let game = with_cards(&[
        r#"{"id":"Q2-Hammer","name":"Workshop Hammer","kind":"character","colors":["red"],"stats":{"cost":0,"power":6000},
            "flags":["double-attack"],"text":"Invented test card."}"#,
        r#"{"id":"Q2-Bell","name":"Workshop Bell","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-damage-dealt","actions":[{"block":"may","actions":[{"block":"draw","count":1}]}]}]}"#,
        r#"{"id":"Q2-Kit","name":"Workshop Kit","kind":"event","colors":["red"],"stats":{"cost":0},"text":"Invented test card.",
            "effects":[{"trigger":"on-taken","actions":[{"block":"draw","count":1}]}]}"#,
    ]);
    let mut state = table_in(&game);
    let attacker = unit(&mut state, 0, "Q2-Hammer");
    unit(&mut state, 0, "Q2-Bell");
    let taken = put(&mut state, 1, 3, "Q2-Kit");
    state.players[1].zones[3].rotate_right(1);
    let life = n(&state, 1, 3);
    attack_leader(&mut state, attacker, 1);
    pass_all(&mut state);
    assert_eq!(n(&state, 1, 3), life - 1);
    assert_eq!(purpose(&state), Some(crate::state::Purpose::May));
    assert_eq!(state.prompt.as_ref().unwrap().player, 0);
    assert!(!serde_json::to_string(&state.observe(0)).unwrap().contains("Q2-Kit"));
    say(&mut state, true);
    assert_eq!(purpose(&state), Some(crate::state::Purpose::Taken));
    say(&mut state, true);
    assert_eq!(where_is(&state, taken), Some((1, 2)));
    assert_eq!(purpose(&state), Some(crate::state::Purpose::Taken));
    say(&mut state, false);
    assert_eq!(n(&state, 1, 3), life - 2);
    assert_eq!(n(&state, 0, 1), 1);
}

#[test]
fn qa_op14_p5_r1_and_qa_eb01_p3_r6_destruction_uses_the_subject_before_it_leaves() {
    let game = with_cards(&[
        r#"{"id":"Q2-Mirror","name":"Workshop Mirror","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
            "text":"Invented test card.","continuous":[{"set_base":{"stat":"power","value":6000}}],
            "effects":[{"trigger":"on-card-destroyed","when":{"side":"self","kind":"character","base_stats":[{"stat":"power","op":"==","value":6000}]},"actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q2-Witness","name":"Workshop Witness","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
            "text":"Invented test card.","effects":[{"trigger":"on-card-destroyed","when":{"side":"self","kind":"character","base_stats":[{"stat":"power","op":"==","value":6000}]},"actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q2-Crane","name":"Workshop Crane","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
            "text":"Invented test card.","effects":[{"trigger":"activate","actions":[{"block":"remove","filter":{"side":"self","zone":"character"},"chooser":"self","pick":{"min":1,"max":1}}]}]}"#,
    ]);
    let mut state = table_in(&game);
    let target = unit(&mut state, 0, "Q2-Mirror");
    let witness = unit(&mut state, 0, "Q2-Witness");
    let source = unit(&mut state, 0, "Q2-Crane");
    assert_eq!(power(&state, target), 6000);
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    choose(&mut state, target);
    settle(&mut state);
    assert_eq!(where_is(&state, target), Some((0, 2)));
    assert_eq!(n(&state, 0, 1), 2);
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    choose(&mut state, witness);
    assert_eq!(n(&state, 0, 1), 2);
}

#[test]
fn qa_eb05_p4_r4_r6_destruction_sees_effective_flags_before_the_whole_batch() {
    let game = with_cards(&[
        r#"{"id":"Q3-Rail","name":"Workshop Rail","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","traits":["Jig"],"continuous":[{"flag":"blocker","filter":{"side":"self","zone":"character",
             "names":{"any":["Workshop Cart"]}}}]}"#,
        r#"{"id":"Q3-Cart","name":"Workshop Cart","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","traits":["Jig"],"flags":["blocker"]}"#,
        r#"{"id":"Q3-Auditor","name":"Workshop Auditor","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[
            {"trigger":"on-card-destroyed","when":{"side":"self","kind":"character","names":{"any":["Workshop Cart"]},"flags":{"not":["blocker"]}},
             "actions":[{"block":"draw","count":1}]},
            {"trigger":"activate","actions":[{"block":"grant-flag","flag":"effects-negated","target":"chosen","chooser":"all",
             "filter":{"side":"self","zone":"character","names":{"any":["Workshop Cart"]}}},
             {"block":"remove","chooser":"all","filter":{"side":"self","zone":"character","traits":{"any":["Jig"]}}}]}]}"#,
    ]);
    for has_rail in [false, true] {
        let mut state = table_in(&game);
        let auditor = unit(&mut state, 0, "Q3-Auditor");
        if has_rail {
            unit(&mut state, 0, "Q3-Rail");
        }
        let cart = unit(&mut state, 0, "Q3-Cart");
        state.apply(Choice::Activate { card: auditor, effect: 1 }).unwrap();
        assert_eq!(where_is(&state, cart), Some((0, 2)));
        assert_eq!(n(&state, 0, 1), usize::from(!has_rail));
    }
}

#[test]
fn cr_8_4_5_departure_observers_see_field_flags_but_the_mover_needs_a_public_destination() {
    let game = with_cards(&[
        r#"{"id":"Q3-Witness","name":"Workshop Witness","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-leave","to":"hand","when":{"side":"self","flags":{"any":["blocker"]}},
            "actions":[{"block":"draw","count":1}]},{"trigger":"activate","actions":[{"block":"move","to":"hand","chooser":"all",
            "filter":{"side":"self","zone":"character","names":{"any":["Workshop Sled"]}}}]}]}"#,
        r#"{"id":"Q3-Sled","name":"Workshop Sled","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":[{"trigger":"on-leave","actions":[{"block":"draw","count":2}]}]}"#,
        r#"{"id":"Q3-Pedestal","name":"Workshop Pedestal","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","continuous":[{"flag":"blocker","filter":{"side":"self","zone":"character","names":{"any":["Workshop Sled"]}}}]}"#,
    ]);
    for grant in [false, true] {
        let mut state = table_in(&game);
        let witness = unit(&mut state, 0, "Q3-Witness");
        let sled = unit(&mut state, 0, "Q3-Sled");
        if grant {
            unit(&mut state, 0, "Q3-Pedestal");
        }
        state.apply(Choice::Activate { card: witness, effect: 1 }).unwrap();
        assert_eq!(where_is(&state, sled), Some((0, 1)));
        assert_eq!(n(&state, 0, 1), 1 + usize::from(grant));
    }
}

#[test]
fn faq_op15_p3_r6_p6_r1_and_qa_op12_p2_r2_activator_chooses_rested_resource_copies() {
    let mut files = op_files();
    files.push(("cards/test/Q2-Loader.json".into(),
        r#"{"id":"Q2-Loader","name":"Workshop Loader","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
            "text":"Invented test card.","effects":[
                {"trigger":"activate","actions":[{"block":"give-resource","count":1,"up_to":true,"filter":{"side":"opponent","zone":"character"},"chooser":"self","pick":{"min":1,"max":1}}]},
                {"trigger":"activate","cost":{"move_self":{"to":"trash"}},"actions":[{"block":"give-resource","count":2,"up_to":true,"filter":{"side":"self","zone":"leader"},"chooser":"self","pick":{"min":1,"max":1}}]}
            ]}"#.into()));
    let (_, deck) = files.iter_mut().find(|(path, _)| path == "decks/test-red.json").unwrap();
    *deck = deck.replace("TC-R01", "Q2-Loader");
    let game = std::sync::Arc::new(crate::Game::load(&files).unwrap());
    let mut state = (1..=20).map(|seed| start(&game, seed)).find(|state| state.active == 0).unwrap();
    let on_board = |state: &mut State, seat: usize, id: &str| {
        let def = game.card_index[id];
        let (zone, index) = [0, 1, 3].into_iter().find_map(|zone| {
            state.players[seat].zones[zone].iter().position(|card| card.def == def).map(|index| (zone, index))
        }).unwrap();
        let card = state.players[seat].zones[zone].remove(index);
        let handle = card.handle;
        state.players[seat].zones[5].push(card);
        handle
    };
    let source = on_board(&mut state, 0, "Q2-Loader");
    let target = on_board(&mut state, 1, "TC-R10");
    let resource_pool = |state: &mut State, seat: usize| {
        let missing = 3 - state.players[seat].zones[8].len();
        for _ in 0..missing {
            let resource = state.players[seat].zones[7].pop().unwrap();
            state.players[seat].zones[8].push(resource);
        }
    };
    resource_pool(&mut state, 1);
    state.players[1].zones[8][0].rested = true;
    state.players[1].zones[8][1].rested = true;
    let opposing: Vec<_> = state.players[1].zones[8][..2].iter().map(|card| card.handle).collect();
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    let gift = state.view(0).prompt.unwrap().give_rested.unwrap();
    assert_eq!((gift.target, gift.max, gift.cards), (target, Some(1), opposing.clone()));
    assert!(state.view(1).prompt.is_none());
    state.apply(Choice::Mode { index: 1 }).unwrap();
    assert_eq!(state.prompt.as_ref().unwrap().player, 0);
    assert_eq!(card_options(&state), opposing);
    let sample = state.observe(0).sample(game.clone(), 5).unwrap();
    assert_eq!(state.legal_choices(), sample.legal_choices());
    let mut loaded = State::load_save_str(game.clone(), &state.save_string()).unwrap();
    assert_eq!(state.legal_choices(), loaded.legal_choices());
    choose(&mut state, opposing[1]);
    choose(&mut loaded, opposing[1]);
    assert_eq!(state.state_hash(), loaded.state_hash());
    assert_eq!(inst(&state, target).attached[0].handle, opposing[1]);

    resource_pool(&mut state, 0);
    give(&mut state, 0, source, 2);
    let mine: Vec<_> = inst(&state, source).attached.iter().map(|card| card.handle).collect();
    state.players[0].zones[8][0].rested = true;
    state.apply(Choice::Activate { card: source, effect: 1 }).unwrap();
    let gift = state.view(0).prompt.unwrap().give_rested.unwrap();
    assert_eq!((gift.target, gift.max, gift.cards.len()), (leader(&state, 0), Some(2), 3));
    state.apply(Choice::Mode { index: 2 }).unwrap();
    assert_eq!(card_options(&state).len(), 3);
    choose(&mut state, mine[1]);
    choose(&mut state, mine[0]);
    assert_eq!(inst(&state, leader(&state, 0)).attached.iter().map(|card| card.handle).collect::<Vec<_>>(), [mine[1], mine[0]]);
}

fn identity_game() -> std::sync::Arc<crate::catalog::Game> {
    let aliases = ["Locksmith", "Gearwright", "Tinkerer", "Foundry Guard", "Drill Master", "Cartographer", "Pilot", "Harbormaster"];
    let named = |name: &str| json!({"side":"self","zones":["leader","character","stage"],"names":{"any":[name]}});
    let count = |name: &str, cmp: &str, value: u32| json!({"cond":"count","filter":named(name),"op":cmp,"value":value});
    let test_card = |id: &str, kind: &str, effects: serde_json::Value, continuous: serde_json::Value| {
        json!({"id":id,"name":id,"kind":kind,"colors":["red"],"stats":{"cost":0,"power":3000},
            "text":"Invented test card.","effects":effects,"continuous":continuous}).to_string()
    };
    let dispatch: Vec<_> = ["Locksmith", "Gearwright"].iter().map(|name| json!({"trigger":"activate","conditions":[count(name, ">=", 1)],
        "actions":[{"block":"play","filter":{"side":"self","kind":"character","zone":"hand","stats":[{"stat":"cost","op":"<=","value":2}]},
        "chooser":"self","pick":{"min":0,"max":1},"cost":{"free":true}}]})).collect();
    let leader = json!({"id":"Q2-Many","name":"Workshop Principal","kind":"leader","colors":["red"],"also_names":aliases,
        "stats":{"life":5,"power":5000},"text":"Invented test card."}).to_string();
    let cards = [
        leader,
        test_card("Q2-Dispatch", "character", json!(dispatch), json!([])),
        test_card("Q2-Foreman", "character", json!([
            {"trigger":"activate","actions":[{"block":"set-base","stat":"power","value":7000,"target":"chosen",
                "filter":{"side":"self","zones":["leader","character"],"names":{"any":["Tinkerer"]}},"chooser":"self","pick":{"min":0,"max":1}}]},
            {"trigger":"activate","conditions":[count("Cartographer", ">=", 1),count("Pilot", ">=", 1)],"actions":[
                {"block":"grant-flag","flag":"stays-rested","target":"chosen","filter":{"side":"opponent","zone":"character","rested":true,"stats":[{"stat":"cost","op":"<=","value":6}]},
                "chooser":"self","pick":{"min":0,"max":1},"duration":"end-phase-of-opponent-turn"}]},
            {"trigger":"activate","conditions":[count("Harbormaster", "==", 0)],"actions":[
                {"block":"grant-flag","flag":"blocker","target":"self"},{"block":"bonus","stat":"power","amount":2000,"target":"self"}]}
        ]), json!([])),
        test_card("Q2-Responder", "event", json!([{"trigger":"on-response","window":"counter","conditions":[count("Foundry Guard", ">=", 2)],
            "actions":[{"block":"bonus","stat":"power","amount":4000,"target":"attacked-unit","duration":"until-end-of-battle"}]}]), json!([])),
        test_card("Q2-Guard", "character", json!([{"trigger":"on-opponent-attack","once_per_turn":"card","actions":[
            {"block":"grant-flag","flag":"blocker","target":"chosen","filter":{"side":"self","zones":["leader","character"],"names":{"any":["Tinkerer"]}},
            "chooser":"self","pick":{"min":0,"max":1}}]}]), json!([])),
        test_card("Q2-Scale", "character", json!([]), json!([
            {"stat":"power","amount":1000,"scale":{"by":{"cards":named("Drill Master")},"every":1},"conditions":[{"cond":"turn","whose":"yours"}]},
            {"stat":"power","amount":1000,"conditions":[count("Cartographer", ">=", 1)]},
            {"flag":"rush","conditions":[count("Cartographer", ">=", 1)]}
        ])),
        json!({"id":"Q2-GuardHand","name":"Foundry Guard","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},"text":"Invented test card."}).to_string(),
        json!({"id":"Q2-Drill","name":"Drill Master","kind":"character","colors":["red"],"stats":{"cost":0,"power":3000},"text":"Invented test card."}).to_string(),
    ];
    with_cards(&cards.iter().map(String::as_str).collect::<Vec<_>>())
}

#[test]
fn qa_op02_p10_r3_a_resource_return_can_be_observed_from_either_side() {
    let game = with_cards(&[
        r#"{"id":"Q2-Gauge","name":"Workshop Gauge","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","effects":[{"trigger":"on-resources-returned","when":{"side":"any","kind":"don"},"actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q2-Meter","name":"Workshop Meter","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","effects":[{"trigger":"on-resources-returned","actions":[{"block":"draw","count":2}]}]}"#,
        r#"{"id":"Q2-Track","name":"Workshop Track","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","effects":[{"trigger":"activate","actions":[{"block":"return-resources","from":"field","count":1,"who":"opponent"}]}]}"#,
    ]);
    let mut state = table_in(&game);
    unit(&mut state, 0, "Q2-Gauge");
    unit(&mut state, 0, "Q2-Meter");
    unit(&mut state, 1, "Q2-Meter");
    let source = unit(&mut state, 0, "Q2-Track");
    dons(&mut state, 1, 1);
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    assert_eq!(n(&state, 0, 1), 1);
    assert_eq!(n(&state, 1, 1), 2);
    assert_eq!(n(&state, 1, 8), 0);
}

#[test]
fn qa_st_01_st_04_p10_r1_empty_damage_buffer_can_be_targeted_without_inflicting_damage() {
    let game = with_cards(&[r#"{"id":"Q2-Pump","name":"Workshop Pump","kind":"character","colors":["red"],
        "stats":{"cost":0,"power":4000},"text":"Invented test card.","effects":[{"trigger":"activate","once_per_turn":"card",
        "cost":{"return_chosen":{"count":7}},"actions":[{"block":"take-life","count":1,"who":"opponent","to":"trash","up_to":true}]}]}"#]);
    for life in [0, 1] {
        let mut state = table_in(&game);
        let source = unit(&mut state, 0, "Q2-Pump");
        state.players[1].zones[3].truncate(life);
        dons(&mut state, 0, 7);
        state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
        while let Some(prompt) = state.prompt.as_ref() {
            let choice = prompt.options.last().unwrap().choice();
            state.apply(choice).unwrap();
        }
        assert_eq!(n(&state, 0, 8), 0);
        assert_eq!(n(&state, 1, 3), 0);
        assert_eq!(n(&state, 1, 2), life);
        assert!(!state.is_over());
    }
}

#[test]
fn qa_op02_p14_r4_removing_an_aura_and_removing_its_target_have_different_results() {
    let game = with_cards(&[
        r#"{"id":"Q2-Field","name":"Workshop Field","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","continuous":[{"filter":{"side":"opponent","zone":"character"},"stat":"cost","amount":-5}]}"#,
        r#"{"id":"Q2-Part","name":"Workshop Part","kind":"character","colors":["red"],"stats":{"cost":6,"power":4000},"text":"Invented test card."}"#,
        r#"{"id":"Q2-Lift","name":"Workshop Lift","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","effects":[{"trigger":"activate","actions":[
              {"block":"bonus","stat":"cost","amount":-2,"target":"chosen","filter":{"side":"opponent","zone":"character"},"chooser":"self","pick":{"min":1,"max":1}}]},
              {"trigger":"activate","actions":[{"block":"move","filter":{"side":"any","zone":"character"},"chooser":"self","pick":{"min":1,"max":1},"to":"hand"}]}]}"#,
    ]);
    let mut state = table_in(&game);
    let aura = unit(&mut state, 0, "Q2-Field");
    let actor = unit(&mut state, 0, "Q2-Lift");
    let target = unit(&mut state, 1, "Q2-Part");
    let cost = |state: &State| {
        let (owner, zone, index) = state.locate(target).unwrap();
        state.ctx().stat(owner, zone, &state.players[owner].zones[zone][index], 0)
    };
    state.apply(Choice::Activate { card: actor, effect: 0 }).unwrap();
    assert_eq!(cost(&state), 0);
    state.apply(Choice::Activate { card: actor, effect: 1 }).unwrap();
    let mut other = state.clone();
    choose(&mut state, aura);
    choose(&mut other, target);
    assert_eq!(cost(&state), 4);
    assert_eq!(where_is(&other, target), Some((1, 1)));
    assert_eq!(cost(&other), 6);
}

#[test]
fn qa_op12_p7_r1_discard_reaction_cannot_supply_the_resolving_play_effect() {
    let game = with_cards(&[
        r#"{"id":"Q2-Foundry","name":"Workshop Foundry","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","effects":[{"trigger":"on-discarded","actions":[{"block":"draw","count":1}]}]}"#,
        r#"{"id":"Q2-Assembly","name":"Workshop Assembly","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","effects":[{"trigger":"on-play","cost":{"discard":{"count":1}},"actions":[
              {"block":"play","filter":{"side":"self","zone":"hand","kind":"character"},"cost":{"free":true},"chooser":"self","pick":{"min":0,"max":1}}]}]}"#,
    ]);
    let mut state = table_in(&game);
    unit(&mut state, 0, "Q2-Foundry");
    let play_from_hand = hand(&mut state, 0, "Q2-Assembly");
    let payment = hand(&mut state, 0, "Q2-Foundry");
    let next = state.players[0].zones[0][0].handle;
    play(&mut state, play_from_hand);
    if purpose(&state) == Some(crate::state::Purpose::PayCost) {
        say(&mut state, true);
    }
    if purpose(&state) == Some(crate::state::Purpose::CostDiscard) {
        choose(&mut state, payment);
    }
    assert_eq!(where_is(&state, payment), Some((0, 2)));
    if purpose(&state) == Some(crate::state::Purpose::Pick) {
        assert!(card_options(&state).is_empty());
        say(&mut state, false);
    }
    assert_eq!(where_is(&state, next), Some((0, 1)));
    assert_eq!(n(&state, 0, 5), 2);
    assert_eq!(purpose(&state), None);
}

#[test]
fn faq_op15_p13_r5_a_protecting_unit_can_pay_to_keep_itself_on_the_board() {
    let game = with_cards(&[
        r#"{"id":"Q2-Guard","name":"Workshop Guard","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","effects":[{"trigger":"instead-of-leave","by":"opponent","when":{"kind":"character",
              "base_stats":[{"stat":"power","op":"<=","value":7000}]},"cost":{"life":{"count":1,"from":"top","to":"hand"}},"actions":[]}]}"#,
        r#"{"id":"Q2-Hoist","name":"Workshop Hoist","kind":"character","colors":["red"],"stats":{"cost":0,"power":4000},
           "text":"Invented test card.","effects":[{"trigger":"activate","actions":[{"block":"move","filter":{"side":"opponent","zone":"character"},"chooser":"self","pick":{"min":1,"max":1},"to":"hand"}]}]}"#,
    ]);
    let mut state = table_in(&game);
    let actor = unit(&mut state, 0, "Q2-Hoist");
    let target = unit(&mut state, 1, "Q2-Guard");
    let payment = state.players[1].zones[3][0].handle;
    state.apply(Choice::Activate { card: actor, effect: 0 }).unwrap();
    assert_eq!(state.prompt.as_ref().unwrap().player, 1);
    let mut declined = state.clone();
    say(&mut state, true);
    say(&mut declined, false);
    assert_eq!(where_is(&state, target), Some((1, 5)));
    assert_eq!(where_is(&state, payment), Some((1, 1)));
    assert_eq!(where_is(&declined, target), Some((1, 1)));
    assert_eq!(where_is(&declined, payment), Some((1, 3)));
}

#[test]
fn qa_op02_p8_r2_an_attacking_effect_can_choose_a_friendly_unit_for_either_destination() {
    for destination in ["hand", "deck"] {
        let card = json!({"id":"Q2-Rig", "name":"Workshop Rig", "kind":"character", "colors":["red"], "stats":{"cost":0,"power":4000},
            "text":"Invented test card.", "effects":[{"trigger":"on-attack", "actions":[{"block":"move",
                "filter":{"side":"any","zone":"character"}, "chooser":"self", "pick":{"min":0,"max":1}, "to":destination}]}]}).to_string();
        let game = with_cards(&[&card]);
        let mut state = table_in(&game);
        let attacker = unit(&mut state, 0, "Q2-Rig");
        let target = unit(&mut state, 0, "Q2-Rig");
        attack_leader(&mut state, attacker, 1);
        choose(&mut state, target);
        assert_eq!(where_is(&state, target), Some((0, usize::from(destination == "hand"))));
        if destination == "deck" {
            assert_eq!(state.players[0].zones[0].last().unwrap().handle, target);
        }
    }
}

#[test]
fn qa_promotion_p4_r6_the_hand_owner_selects_for_either_reported_timing_and_destination() {
    for (trigger, destination, zone) in [("on-play", "trash", 2), ("on-attack", "deck", 0)] {
        let card = json!({"id":"Q2-Press", "name":"Workshop Press", "kind":"character", "colors":["red"], "stats":{"cost":0,"power":4000},
            "text":"Invented test card.", "effects":[{"trigger":trigger, "actions":[{"block":"move", "filter":{"side":"opponent","zone":"hand"},
                "chooser":"opponent", "pick":{"min":1,"max":1}, "to":destination}]}]}).to_string();
        let game = with_cards(&[&card]);
        let mut state = table_in(&game);
        let keep = hand(&mut state, 1, "TC-R10");
        let chosen = hand(&mut state, 1, "TC-R13");
        if trigger == "on-play" {
            let actor = hand(&mut state, 0, "Q2-Press");
            play(&mut state, actor);
        } else {
            let actor = unit(&mut state, 0, "Q2-Press");
            attack_leader(&mut state, actor, 1);
        }
        assert_eq!(state.prompt.as_ref().unwrap().player, 1);
        choose(&mut state, chosen);
        assert_eq!(where_is(&state, chosen), Some((1, zone)));
        assert_eq!(where_is(&state, keep), Some((1, 1)));
    }
}

fn install_identity_leader(state: &mut State, seat: usize) -> Handle {
    state.players[seat].zones[4].clear();
    put(state, seat, 4, "Q2-Many")
}

#[test]
fn qa_op16_p3_r4_r6_alternate_leader_names_qualify_for_both_play_effects() {
    let game = identity_game();
    for effect in 0..2 {
        let mut state = table_in(&game);
        let source = unit(&mut state, 0, "Q2-Dispatch");
        let play_card = hand(&mut state, 0, "TC-R01");
        let choice = Choice::Activate { card: source, effect };
        assert!(!state.legal_choices().contains(&choice));
        install_identity_leader(&mut state, 0);
        state.apply(choice).unwrap();
        choose(&mut state, play_card);
        assert_eq!(where_is(&state, play_card), Some((0, 5)));
    }
}

#[test]
fn qa_op16_p5_r7_p9_r4_and_qa_op17_p1_r6_p9_r4_alternate_names_set_base_and_gate_effects() {
    let game = identity_game();
    let mut state = table_in(&game);
    let source = unit(&mut state, 0, "Q2-Foreman");
    let opponent = unit(&mut state, 1, "TC-R01");
    state.players[1].zones[5][0].rested = true;
    let inhibit_refresh = Choice::Activate { card: source, effect: 1 };
    let absent_name_bonus = Choice::Activate { card: source, effect: 2 };
    assert!(!state.legal_choices().contains(&inhibit_refresh));
    assert!(state.legal_choices().contains(&absent_name_bonus));
    let target = install_identity_leader(&mut state, 0);
    assert!(!state.legal_choices().contains(&absent_name_bonus));
    assert!(!has_flag(&state, source, "blocker"));
    assert_eq!(power(&state, source), 3000);
    state.apply(Choice::Activate { card: source, effect: 0 }).unwrap();
    choose(&mut state, target);
    assert_eq!(power(&state, target), 7000);
    state.apply(inhibit_refresh).unwrap();
    choose(&mut state, opponent);
    end_phase(&mut state);
    assert_eq!(state.active, 1);
    assert!(state.players[1].zones[5][0].rested);
}

#[test]
fn qa_op16_p5_r6_p9_r5_and_qa_op17_p9_r5_alternate_names_count_in_counter_and_receive_blocker() {
    let game = identity_game();
    for alternate_name in [false, true] {
        let mut state = table_in(&game);
        let target = if alternate_name { install_identity_leader(&mut state, 1) } else { leader(&state, 1) };
        unit(&mut state, 1, "Q2-Guard");
        unit(&mut state, 1, "Q2-GuardHand");
        let response = hand(&mut state, 1, "Q2-Responder");
        let attacker = unit(&mut state, 0, "TC-R01");
        attack_unit(&mut state, attacker, target);
        if alternate_name {
            assert_eq!(card_options(&state), vec![target]);
            choose(&mut state, target);
        }
        assert_eq!(has_flag(&state, target, "blocker"), alternate_name);
        let before = power(&state, target);
        choose(&mut state, response);
        assert_eq!(power(&state, target), before + if alternate_name { 4000 } else { 0 });
    }
}

#[test]
fn qa_op18_p1_r6_r7_alternate_names_enable_counted_and_static_bonuses() {
    let game = identity_game();
    let mut state = table_in(&game);
    let source = unit(&mut state, 0, "Q2-Scale");
    unit(&mut state, 0, "Q2-Drill");
    assert_eq!(power(&state, source), 4000);
    assert!(!has_flag(&state, source, "rush"));
    install_identity_leader(&mut state, 0);
    assert_eq!(power(&state, source), 6000);
    assert!(has_flag(&state, source, "rush"));
}
