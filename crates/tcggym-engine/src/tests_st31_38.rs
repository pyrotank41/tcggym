//! Costs that turn the top or the bottom Life card face up or face down (the player's choice of end), and the effect shapes that
//! go with them on newer starter-deck cards: changing the attack target to a named card of yours or to the effect's own card, and a
//! power change multiplied by a count of your cards. Original test cards only; rule numbers are from the Comprehensive Rules 1.2.1
//! (1-3-2-1: a card already in a state cannot be turned to it; 8-3-1-3: a cost must be paid in full; 3-1-2: the field).

use crate::catalog::Game;
use crate::state::*;
use crate::tests_m7::*;
use std::sync::Arc;

const TRASH: usize = 2;
const LIFE: usize = 3;
const CHAR: usize = 5;
const COST: usize = 8;

fn cards() -> Vec<String> {
    vec![
        // [On Your Opponent's Attack] [Once Per Turn] You may turn 1 card from the top or bottom of your Life cards face-down: change
        // the target of the attack to your [Ironjaw] with 5000 base power or more.
        // [Activate: Main] [Once Per Turn] You may turn 1 card from the top or bottom of your Life cards face-up: give up to 1 rested
        // DON!! card to your Leader.
        r#"{"id": "TG-K01", "name": "Ironjaw", "kind": "character", "stats": {"cost": 6, "power": 7000}, "colors": ["red"], "traits": ["Rustbelt"],
            "effects": [
              {"trigger": "on-opponent-attack", "once_per_turn": "card", "cost": {"turn_life": {"count": 1, "face_up": false, "from": "top-or-bottom"}},
               "actions": [{"block": "select", "chooser": "self", "pick": {"min": 1, "max": 1},
                            "filter": {"side": "self", "zones": ["character", "leader"], "names": {"any": ["Ironjaw"]}, "base_stats": [{"stat": "power", "op": ">=", "value": 5000}]}},
                           {"block": "retarget", "target": "that-card"}]},
              {"trigger": "activate", "once_per_turn": "card", "cost": {"turn_life": {"count": 1, "face_up": true, "from": "top-or-bottom"}},
               "actions": [{"block": "give-resource", "chooser": "self", "count": 1, "up_to": true, "filter": {"side": "self", "zone": "leader"}, "pick": {"min": 1, "max": 1}}]}
            ], "text": "test"}"#.to_string(),
        // the same name with too little base power
        r#"{"id": "TG-K02", "name": "Ironjaw", "kind": "character", "stats": {"cost": 2, "power": 4000}, "colors": ["red"], "traits": [], "text": "test"}"#.to_string(),
        // [On Your Opponent's Attack] [Once Per Turn] You may trash 1 card from your hand: if your Leader has the {Wanderer} type, make this
        // Character the new target of the attack.
        r#"{"id": "TG-K03", "name": "Sandguard", "kind": "character", "stats": {"cost": 5, "power": 6000}, "colors": ["red"], "traits": [],
            "effects": [{"trigger": "on-opponent-attack", "once_per_turn": "card", "cost": {"discard": {"count": 1}},
              "actions": [{"block": "check", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "leader", "traits": {"any": ["Wanderer"]}}, "op": ">=", "value": 1}]},
                          {"block": "select", "chooser": "self", "pick": {"min": 1, "max": 1}, "filter": {"side": "self", "zone": "character", "only_source": true}},
                          {"block": "retarget", "target": "that-card"}]}], "text": "test"}"#.to_string(),
        // the same with a type the test Leader does not have
        r#"{"id": "TG-K04", "name": "Dunewatch", "kind": "character", "stats": {"cost": 5, "power": 6000}, "colors": ["red"], "traits": [],
            "effects": [{"trigger": "on-opponent-attack", "once_per_turn": "card", "cost": {"discard": {"count": 1}},
              "actions": [{"block": "check", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "leader", "traits": {"any": ["Dunes"]}}, "op": ">=", "value": 1}]},
                          {"block": "select", "chooser": "self", "pick": {"min": 1, "max": 1}, "filter": {"side": "self", "zone": "character", "only_source": true}},
                          {"block": "retarget", "target": "that-card"}]}], "text": "test"}"#.to_string(),
        // [On Play] For every {Crew} type card on your field, give up to 1 of your opponent's Characters -1000 power during this turn.
        r#"{"id": "TG-K05", "name": "Tallyman", "kind": "character", "stats": {"cost": 0, "power": 1000}, "colors": ["red"], "traits": ["Crew"],
            "effects": [{"trigger": "on-play", "actions": [{"block": "bonus", "stat": "power", "amount": -1000, "target": "chosen", "chooser": "self", "pick": {"min": 0, "max": 1},
              "filter": {"side": "opponent", "zone": "character"},
              "scale": {"by": {"cards": {"side": "self", "zones": ["character", "leader", "stage"], "traits": {"any": ["Crew"]}}}, "every": 1}}]}], "text": "test"}"#.to_string(),
    ]
}

fn game() -> Arc<Game> {
    with_cards(&cards().iter().map(String::as_str).collect::<Vec<_>>())
}

fn activate_second(st: &mut State, card: Handle) {
    st.apply(Choice::Activate { card, effect: 1 }).unwrap_or_else(|e| panic!("activate {card:?}: {e}"));
}

fn can_activate_second(st: &State, card: Handle) -> bool {
    st.legal_choices().contains(&Choice::Activate { card, effect: 1 })
}

fn life_faces(st: &State, p: usize) -> Vec<bool> {
    st.players[p].zones[LIFE].iter().map(|c| c.face_up).collect()
}

fn battle_target(st: &State) -> Option<TargetRef> {
    st.stack.iter().find_map(|t| if let Task::Battle { target, .. } = t { Some(*target) } else { None })
}

/// One rested DON!! card in seat 0's cost area.
fn rested_don(st: &mut State) {
    dons(st, 0, 1);
    for c in st.players[0].zones[COST].iter_mut() {
        c.rested = true;
    }
}

/// Answer any remaining question with its first option.
fn finish(st: &mut State) {
    for _ in 0..20 {
        let Some(p) = st.prompt.clone() else { return };
        st.apply(p.options[0].choice()).unwrap();
    }
}

#[test]
fn turning_a_life_card_face_up_asks_top_or_bottom_when_both_ends_can_be_turned() {
    let g = game();
    let mut st = table_in(&g);
    rested_don(&mut st);
    let k = unit(&mut st, 0, "TG-K01");
    let bottom = st.players[0].zones[LIFE].last().unwrap().handle;
    assert!(can_activate_second(&st, k));
    activate_second(&mut st, k);
    assert_eq!(purpose(&st), Some(Purpose::TopOrBottom));
    assert_eq!(options(&st), vec![Opt::Yes, Opt::No]);
    assert_no_hidden_card_stated(&st, 1);
    say(&mut st, false);
    assert_eq!(life_faces(&st, 0), vec![false, false, false, false, true], "the bottom card, and only it");
    assert!(inst(&st, bottom).face_up);
    assert_eq!(purpose(&st), Some(Purpose::HowMany), "up to 1: how many");
    st.apply(Opt::Mode(1).choice()).unwrap();
    finish(&mut st);
    let l = leader(&st, 0);
    assert_eq!(inst(&st, l).attached.len(), 1, "the rested DON!! card went to the Leader");
    assert!(!can_activate_second(&st, k), "once per turn");
    assert_no_hidden_card_stated(&st, 1);
}

#[test]
fn only_an_end_whose_card_is_in_the_other_state_can_be_turned_and_with_none_the_cost_cannot_be_paid() {
    let g = game();
    // the top card is face up already: no question, the bottom one is turned (1-3-2-1)
    let mut st = table_in(&g);
    st.players[0].zones[LIFE][0].face_up = true;
    let k = unit(&mut st, 0, "TG-K01");
    activate_second(&mut st, k);
    assert_ne!(purpose(&st), Some(Purpose::TopOrBottom));
    assert_eq!(life_faces(&st, 0), vec![true, false, false, false, true]);
    // both ends face up, a face-down card between them: the cost cannot be paid (8-3-1-3), whatever lies between
    let mut st = table_in(&g);
    st.players[0].zones[LIFE][0].face_up = true;
    st.players[0].zones[LIFE][4].face_up = true;
    let k = unit(&mut st, 0, "TG-K01");
    assert!(!can_activate_second(&st, k));
    // one Life card: it is the top and the bottom, so nothing is asked
    let mut st = table_in(&g);
    st.players[0].zones[LIFE].truncate(1);
    let k = unit(&mut st, 0, "TG-K01");
    activate_second(&mut st, k);
    assert_ne!(purpose(&st), Some(Purpose::TopOrBottom));
    assert_eq!(life_faces(&st, 0), vec![true]);
    // no Life card: nothing to turn
    let mut st = table_in(&g);
    st.players[0].zones[LIFE].clear();
    let k = unit(&mut st, 0, "TG-K01");
    assert!(!can_activate_second(&st, k));
}

#[test]
fn turning_a_face_up_life_card_face_down_pays_for_moving_the_attack_to_a_named_card_with_enough_base_power() {
    let g = game();
    let mut st = table_in(&g);
    st.active = 1;
    let k = unit(&mut st, 0, "TG-K01");
    let _weak = unit(&mut st, 0, "TG-K02");
    // a lower power now does not matter: the test is on base power
    let (o, z, i) = st.locate(k).unwrap();
    st.players[o].zones[z][i].mods.push((1, -3000));
    st.players[0].zones[LIFE][0].face_up = true;
    st.players[0].zones[LIFE][4].face_up = true;
    let attacker = unit(&mut st, 1, "TC-R23");
    let l = leader(&st, 0);
    attack_unit(&mut st, attacker, l);
    settle(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::PayCost));
    say(&mut st, true);
    assert_eq!(purpose(&st), Some(Purpose::TopOrBottom));
    say(&mut st, true);
    assert_eq!(life_faces(&st, 0), vec![false, false, false, false, true], "the top card turned face down");
    if purpose(&st) == Some(Purpose::Pick) {
        assert_eq!(card_options(&st), vec![k], "the weaker card of the same name is not offered");
        choose(&mut st, k);
    }
    assert_eq!(battle_target(&st), Some(TargetRef::Unit(k)));
    assert!(!inst(&st, k).rested, "not a block");
}

#[test]
fn with_both_ends_face_down_the_attack_cost_cannot_be_paid() {
    let g = game();
    let mut st = table_in(&g);
    st.active = 1;
    let _k = unit(&mut st, 0, "TG-K01");
    let attacker = unit(&mut st, 1, "TC-R23");
    let l = leader(&st, 0);
    attack_unit(&mut st, attacker, l);
    settle(&mut st);
    // the question is asked whatever the owner holds; yes with a cost that cannot be paid does nothing (8-3-1-3)
    assert_eq!(purpose(&st), Some(Purpose::PayCost));
    say(&mut st, true);
    assert_ne!(purpose(&st), Some(Purpose::TopOrBottom));
    assert_eq!(life_faces(&st, 0), vec![false; 5]);
    assert_eq!(battle_target(&st), Some(TargetRef::Unit(l)));
}

#[test]
fn the_effects_own_character_becomes_the_target_only_when_the_leader_has_the_type() {
    let g = game();
    for (id, moves) in [("TG-K03", true), ("TG-K04", false)] {
        let mut st = table_in(&g);
        st.active = 1;
        let me = unit(&mut st, 0, id);
        let junk = hand(&mut st, 0, "TC-R01");
        let attacker = unit(&mut st, 1, "TC-R23");
        let l = leader(&st, 0);
        attack_unit(&mut st, attacker, l);
        settle(&mut st);
        assert_eq!(purpose(&st), Some(Purpose::PayCost));
        say(&mut st, true);
        if purpose(&st) == Some(Purpose::CostDiscard) {
            choose(&mut st, junk);
        }
        if purpose(&st) == Some(Purpose::Pick) {
            assert_eq!(card_options(&st), vec![me]);
            choose(&mut st, me);
        }
        assert_eq!(where_is(&st, junk), Some((0, TRASH)), "the cost is paid either way");
        let want = if moves { TargetRef::Unit(me) } else { TargetRef::Unit(l) };
        assert_eq!(battle_target(&st), Some(want), "{id}");
    }
}

#[test]
fn a_power_change_is_multiplied_by_the_typed_cards_of_your_field_the_card_itself_included() {
    let g = game();
    let mut st = table_in(&g);
    // the Leader and one Character have the type; a Character without it does not count
    unit(&mut st, 0, "TC-R01");
    unit(&mut st, 0, "TG-K02");
    let x = unit(&mut st, 1, "TC-R23");
    let h = hand(&mut st, 0, "TG-K05");
    play(&mut st, h);
    if purpose(&st) == Some(Purpose::Pick) || purpose(&st) == Some(Purpose::Target) {
        choose(&mut st, x);
    }
    assert_eq!(power(&st, x), 6000 - 3 * 1000, "the Leader, the Character with the type and the played card");
    assert_eq!(n(&st, 0, CHAR), 3);
}

#[test]
fn a_top_or_bottom_turn_is_one_card_and_names_a_known_end() {
    let bad = |cost: &str| {
        let c = format!(r#"{{"id": "TG-K09", "name": "Bad", "kind": "character", "stats": {{"cost": 1, "power": 1000}}, "colors": ["red"], "traits": [],
            "effects": [{{"trigger": "activate", "cost": {cost}, "actions": [{{"block": "draw", "count": 1}}]}}], "text": "test"}}"#);
        let mut files = op_files();
        files.push(("cards/test/TG-K09.json".to_string(), c));
        Game::load(&files).err().map(|e| e.to_string())
    };
    assert!(bad(r#"{"turn_life": {"count": 2, "face_up": true, "from": "top-or-bottom"}}"#).unwrap().contains("exactly 1"));
    assert!(bad(r#"{"turn_life": {"count": 1, "face_up": true, "from": "middle"}}"#).unwrap().contains("unknown end"));
    assert!(bad(r#"{"turn_life": {"count": 1, "face_up": true, "from": "bottom"}}"#).is_none());
}

#[test]
fn turning_the_bottom_card_turns_only_the_bottom_end() {
    let c = r#"{"id": "TG-K08", "name": "Lowturn", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [],
        "effects": [{"trigger": "activate", "cost": {"turn_life": {"count": 2, "face_up": true, "from": "bottom"}}, "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#;
    let g = with_cards(&[c]);
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TG-K08");
    st.apply(Choice::Activate { card: k, effect: 0 }).unwrap();
    assert_eq!(life_faces(&st, 0), vec![false, false, false, true, true]);
    st.used.clear();
    assert!(!st.legal_choices().contains(&Choice::Activate { card: k, effect: 0 }), "the bottom two are face up already");
}

/// A deck of the test cards above, for random games.
fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string(), r#"{"id": "TC-R23", "count": 4}"#.to_string()];
    for (id, k) in [("TC-R01", 4), ("TC-R02", 4), ("TC-R03", 4), ("TC-R04", 4), ("TC-R05", 4), ("TC-R06", 3), ("TC-R07", 3)] {
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
    }
    for c in cards() {
        let v: serde_json::Value = serde_json::from_str(&c).unwrap();
        let id = v["id"].as_str().unwrap().to_string();
        entries.push(format!(r#"{{"id": "{id}", "count": 4}}"#));
        files.push((format!("cards/test/{id}.json"), c));
    }
    files.push(("decks/st38-red.json".to_string(), format!(r#"{{"id": "st38-red", "name": "Turned Life", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_the_turn_costs_and_new_targets_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..12u64 {
        let decks = if seed % 2 == 0 { ["st38-red", "st38-red"] } else { ["test-green", "st38-red"] };
        let mut st = State::new(g.clone(), seed, &decks).unwrap();
        let mut rng = crate::Rng::new(seed * 41 + 7);
        for step in 0..20000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            if step % 5 == 0 || st.prompt.as_ref().is_some_and(|p| matches!(p.purpose, Purpose::TopOrBottom | Purpose::PayCost | Purpose::Pick)) {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}"));
                assert_eq!(loaded.state_hash(), st.state_hash());
                assert_eq!(loaded.legal_choices(), st.legal_choices());
                for viewer in 0..2 {
                    match st.observe(viewer).sample(g.clone(), step as u64) {
                        Ok(s) => assert_eq!(s.observe(viewer).view, st.observe(viewer).view, "seed {seed} step {step}: a sample shows the viewer what it saw"),
                        Err(crate::SampleError::Unsupported(_)) => {}
                        Err(e) => panic!("seed {seed} step {step} viewer {viewer}: {e}\nprompt {:?}\nstack {:?}", st.prompt, st.stack),
                    }
                }
            }
            let legal = st.legal_choices();
            let c = legal[rng.below(legal.len() as u64) as usize];
            st.apply(c).unwrap_or_else(|e| panic!("seed {seed} step {step} {c:?}: {e}"));
        }
        let rec = st.replay();
        let back: crate::Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        assert_eq!(back.run(g.clone()).unwrap().state_hash(), st.state_hash(), "seed {seed}: the replay reproduces the game");
    }
    assert_eq!(finished, 12);
    let hits = crate::cov::take();
    for m in ["cost-turn-life-top-up", "cost-turn-life-bottom-up", "cost-turn-life-top-down", "cost-turn-life-bottom-down", "retarget"] {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "{m} never ran: {hits:?}");
    }
}
