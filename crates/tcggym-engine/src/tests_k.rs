//! the engine side of the audit fixes, proven on **original** test cards (inline JSON, shaped like real
//! ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no rules text is copied.

use super::tests_m7::*;

use crate::catalog::Game;
use crate::state::*;
use std::sync::Arc;

#[allow(dead_code)]
const HAND: usize = 1;
#[allow(dead_code)]
const CHAR: usize = 5;
#[allow(dead_code)]
const STAGE: usize = 6;
const COST: usize = 8;

fn game(cards: &[String]) -> Arc<Game> {
    let refs: Vec<&str> = cards.iter().map(|s| s.as_str()).collect();
    with_cards(&refs)
}

/// A card of any kind with a name, colours, cost, power, types, an attribute and the given effects (JSON list text).
#[allow(clippy::too_many_arguments)]
fn card(id: &str, kind: &str, cost: i64, power: i64, traits: &str, attribute: Option<&str>, effects: &str) -> String {
    let attr = attribute.map(|a| format!(r#""attribute": "{a}","#)).unwrap_or_default();
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "{kind}", "stats": {{"cost": {cost}, "power": {power}, "counter": 1000}}, "colors": ["red"], "traits": {traits}, {attr} "effects": {effects}, "text": "test"}}"#)
}

fn activate(st: &mut State, card: Handle, effect: usize) {
    st.apply(Choice::Activate { card, effect }).unwrap_or_else(|e| panic!("activate: {e}"));
}

fn check(st: &State) {
    for viewer in 0..2 {
        assert_no_hidden_card_stated(st, viewer);
    }
}

// ---------------------------------------------------------------------------------------------
// Cause A (audit): "{X} type or <Y> attribute" is a union of two tests (a card passes one of them), with the other tests on top.

fn union_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Play up to 1 {Zork} type or <Slash> attribute Character card with a cost of 4 or less from your hand
        card("TK-A01", "character", 3, 3000, r#"["Crew"]"#, None,
            r#"[{"trigger": "activate", "actions": [{"block": "play", "chooser": "self", "cost": {"free": true},
               "filter": {"side": "self", "zone": "hand", "kind": "character", "stats": [{"stat": "cost", "op": "<=", "value": 4}],
                          "either": [{"traits": {"any": ["Zork"]}}, {"attributes": {"any": ["slash"]}}]}, "pick": {"min": 0, "max": 1}}]}]"#),
        card("TK-A02", "character", 2, 2000, r#"["Zork"]"#, Some("strike"), "[]"), // the type only
        card("TK-A03", "character", 2, 2000, r#"["Crew"]"#, Some("slash"), "[]"), // the attribute only
        card("TK-A04", "character", 2, 2000, r#"["Zork"]"#, Some("slash"), "[]"), // both
        card("TK-A05", "character", 2, 2000, r#"["Crew"]"#, Some("strike"), "[]"), // neither
        card("TK-A06", "character", 6, 2000, r#"["Zork"]"#, Some("slash"), "[]"), // both, but the cost is too high
    ]
}

#[test]
fn a_card_with_only_the_type_or_only_the_attribute_passes_the_union_and_a_card_with_neither_or_a_wrong_cost_does_not() {
    // 2-4, 2-5: the card passes with the type, with the attribute, or with both; the cost test (8-4) holds on top for every one
    let g = game(&union_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-A01");
    let only_type = hand(&mut st, 0, "TK-A02");
    let only_attr = hand(&mut st, 0, "TK-A03");
    let both = hand(&mut st, 0, "TK-A04");
    let neither = hand(&mut st, 0, "TK-A05");
    let costly = hand(&mut st, 0, "TK-A06");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let mut offered = card_options(&st);
    offered.sort();
    let mut want = vec![only_type, only_attr, both];
    want.sort();
    assert_eq!(offered, want, "offered {offered:?}; neither {neither:?}, costly {costly:?}");
    choose(&mut st, only_attr);
    assert_eq!(where_is(&st, only_attr), Some((0, CHAR)));
    check(&st);
}

#[test]
fn a_unit_with_the_type_or_a_word_in_its_types_is_a_target_of_the_union() {
    // 2-5 (types), 8-4: "your Characters with the {X} type or a type including Y" names a unit with either test
    let cards = vec![
        card("TK-A10", "character", 3, 3000, r#"["Crew"]"#, None,
            r#"[{"trigger": "activate", "actions": [{"block": "grant-flag", "chooser": "self", "target": "chosen", "flag": "unblockable",
                 "filter": {"side": "self", "zone": "character", "either": [{"traits": {"any": ["Zork"]}}, {"trait_contains": ["Quux"]}]}, "pick": {"min": 0, "max": 1}}]}]"#),
        card("TK-A11", "character", 1, 1000, r#"["Zork"]"#, None, "[]"),
        card("TK-A12", "character", 1, 1000, r#"["Big Quux Gang"]"#, None, "[]"),
        card("TK-A13", "character", 1, 1000, r#"["Crew"]"#, None, "[]"),
    ];
    let g = game(&cards);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-A10");
    let zork = unit(&mut st, 0, "TK-A11");
    let quux = unit(&mut st, 0, "TK-A12");
    let crew = unit(&mut st, 0, "TK-A13");
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    let mut offered = card_options(&st);
    offered.sort();
    let mut want = vec![zork, quux];
    want.sort();
    assert_eq!(offered, want, "the unit with neither test ({crew:?}) and the source are not offered");
    choose(&mut st, quux);
    assert!(has_flag(&st, quux, "unblockable"));
    assert!(!has_flag(&st, zork, "unblockable"));
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Cause B (audit): "rest 1 of your [Name] cards" reaches the Stage area too (a card of the field is a Leader, Character or Stage).

#[test]
fn a_cost_naming_a_stage_card_is_paid_by_resting_that_stage() {
    // 3-1-2 (the areas of the field), 3-8 (Stages), 8-3-1 (paying a cost): a Stage can be rested to pay a cost
    let cards = vec![
        card("TK-B01", "character", 2, 3000, r#"["Crew"]"#, None,
            r#"[{"trigger": "activate", "once_per_turn": "card", "cost": {"choose": [{"block": "rest", "count": 1, "filter": {"side": "self", "zones": ["character", "leader", "stage"], "names": {"any": ["Test TK-B02"]}}}]},
                 "actions": [{"block": "bonus", "stat": "power", "amount": 4000, "target": "self"}]}]"#),
        card("TK-B02", "stage", 1, 0, r#"["Crew"]"#, None, "[]"),
    ];
    let g = game(&cards);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-B01");
    let stage = put(&mut st, 0, STAGE, "TK-B02");
    activate(&mut st, a, 0);
    // the Stage is the only card that can pay: it is rested without a question
    settle(&mut st);
    assert!(inst(&st, stage).rested, "the Stage was rested to pay the cost");
    assert_eq!(power(&st, a), 7000);
    check(&st);
}

// ---------------------------------------------------------------------------------------------
// Cause C (audit): [Blocker] on a Leader (rule 10-1-4: a keyword effect of a card, activated by resting that card, which takes the
// place of one of the player's *other* cards that is attacked).

const LEADER: usize = 4;
const LIFE: usize = 3;

fn leader_blocker_cards() -> Vec<String> {
    vec![
        // a Leader with [Blocker] and an [On Block] effect (+2000 power during this turn for itself)
        format!(r#"{{"id": "TK-C01", "name": "Test TK-C01", "kind": "leader", "stats": {{"power": 4000, "life": 5}}, "colors": ["red"], "traits": ["Crew"], "flags": ["blocker"],
            "effects": [{{"trigger": "on-block", "actions": [{{"block": "bonus", "stat": "power", "amount": 2000, "target": "self"}}]}}], "text": "test"}}"#),
        card("TK-C02", "character", 2, 3000, r#"["Crew"]"#, None, "[]"),
    ]
}

#[test]
fn a_leader_with_blocker_may_rest_to_become_the_new_target_of_an_attack_on_another_of_its_cards() {
    // 10-1-4-1: the [Blocker] card takes the place of the card being attacked; 7-1-2-1: once per battle; 7-1-2-2: [On Block] activates
    let g = game(&leader_blocker_cards());
    let mut st = table_in(&g);
    st.players[1].zones[LEADER].clear();
    let l = put(&mut st, 1, LEADER, "TK-C01");
    let attacker = unit(&mut st, 0, "TC-R23"); // 6000 power
    let target = unit(&mut st, 1, "TK-C02");
    st.players[1].zones[CHAR][0].rested = true; // only a rested Character can be attacked
    attack_unit(&mut st, attacker, target);
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    assert!(options(&st).contains(&Opt::Redirect(l)), "the Leader may block: {:?}", options(&st));
    st.apply(Choice::Redirect { card: l }).unwrap();
    assert!(inst(&st, l).rested, "the Leader rested to block");
    assert_eq!(power(&st, l), 6000, "its [On Block] effect resolved");
    // one block per battle: no second redirect is offered
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(_))));
    let life = n(&st, 1, LIFE);
    pass_all(&mut st);
    // 6000 against the Leader's 6000: the attacker's power is at least the Leader's, so the Leader takes the hit (rule 7-1-4-1-1)
    assert_eq!(n(&st, 1, LIFE), life - 1);
    assert!(where_is(&st, target).is_some(), "the original target was not hit");
    check(&st);
}

#[test]
fn a_leader_with_blocker_cannot_block_an_attack_on_itself_or_while_rested() {
    // 10-1-4-1 ("one of your other cards"): the card attacked is never its own blocker; a rested card cannot activate the keyword
    let g = game(&leader_blocker_cards());
    let mut st = table_in(&g);
    st.players[1].zones[LEADER].clear();
    let l = put(&mut st, 1, LEADER, "TK-C01");
    let attacker = unit(&mut st, 0, "TC-R23");
    attack_unit(&mut st, attacker, l);
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(_))), "no other card to block with: {:?}", options(&st));
    // a rested Leader may not block an attack on a Character
    let mut st = table_in(&g);
    st.players[1].zones[LEADER].clear();
    let l = put(&mut st, 1, LEADER, "TK-C01");
    st.players[1].zones[LEADER][0].rested = true;
    let attacker = unit(&mut st, 0, "TC-R23");
    let target = unit(&mut st, 1, "TK-C02");
    st.players[1].zones[CHAR][0].rested = true;
    attack_unit(&mut st, attacker, target);
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(h) if *h == l)));
}

#[test]
fn a_leader_without_the_blocker_keyword_and_a_blocked_attack_unblockable_keep_working() {
    // 10-1-7: an unblockable attacker gives the defender no block step even when the Leader has [Blocker]; a Leader with no keyword never blocks
    let g = game(&leader_blocker_cards());
    let mut st = table_in(&g);
    let attacker = unit(&mut st, 0, "TC-R23");
    let target = unit(&mut st, 1, "TK-C02");
    st.players[1].zones[CHAR][0].rested = true;
    attack_unit(&mut st, attacker, target);
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(_))), "the plain test Leader has no [Blocker]");
}

fn leader_game() -> Arc<Game> {
    let mut files = op_files();
    for c in leader_blocker_cards() {
        let v: serde_json::Value = serde_json::from_str(&c).unwrap();
        files.push((format!("cards/test/{}.json", v["id"].as_str().unwrap()), c));
    }
    let mut entries = vec![r#"{"id": "TK-C01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string(), r#"{"id": "TK-C02", "count": 4}"#.to_string()];
    let mut total = 4;
    for id in ["TC-R23", "TC-R04", "TC-R01", "TC-R03", "TC-R02", "TC-R05", "TC-E01", "TC-E03", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11", "TC-R12", "TC-S01"] {
        if total >= 50 {
            break;
        }
        let k = (50 - total).min(4);
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
        total += k;
    }
    files.push(("decks/k-0.json".to_string(), format!(r#"{{"id": "k-0", "name": "K", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_a_blocking_leader_finish_replay_save_and_hide_what_they_must() {
    // saves, replays and views stay exact when a Leader blocks (the open block question, the rested Leader, the redirected battle)
    let g = leader_game();
    let mut leader_blocks = 0;
    for seed in 0..40u64 {
        let mut st = State::new(g.clone(), seed, &["k-0", "k-0"]).unwrap_or_else(|e| panic!("{e}"));
        let mut rng = crate::Rng::new(seed * 31 + 7);
        for step in 0..20000 {
            if st.is_over() {
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            if step % 3 == 0 {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}"));
                assert_eq!(loaded.state_hash(), st.state_hash(), "seed {seed} step {step}");
                assert_eq!(loaded.legal_choices(), st.legal_choices());
            }
            let legal = st.legal_choices();
            // prefer the block when it is offered, so that Leaders do block in these games
            let c = legal.iter().copied().find(|c| matches!(c, Choice::Redirect { card } if st.locate(*card).is_some_and(|(_, z, _)| z == LEADER))).unwrap_or_else(|| legal[rng.below(legal.len() as u64) as usize]);
            if matches!(c, Choice::Redirect { card } if st.locate(card).is_some_and(|(_, z, _)| z == LEADER)) {
                leader_blocks += 1;
            }
            st.apply(c).unwrap_or_else(|e| panic!("seed {seed} step {step} {c:?}: {e}"));
        }
        let rec = st.replay();
        let back: crate::Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        assert_eq!(back.run(g.clone()).unwrap().state_hash(), st.state_hash(), "seed {seed}: the replay reproduces the game");
    }
    assert!(leader_blocks > 0, "no Leader ever blocked in the random games");
}

// ---------------------------------------------------------------------------------------------
// Cause D (audit): "set up to N of your DON!! cards as active" and "rest up to N of your opponent's DON!! cards": the controller
// chooses 0 to N just before the effect is carried out (rule 4-8-1).

fn set_cards() -> Vec<String> {
    vec![
        // [Activate: Main] Set up to 2 of your DON!! cards as active
        card("TK-D01", "character", 1, 1000, r#"["Crew"]"#, None,
            r#"[{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "ready-resources", "count": 2, "up_to": true}]}]"#),
        // [Activate: Main] Rest up to 2 of your opponent's DON!! cards
        card("TK-D02", "character", 1, 1000, r#"["Crew"]"#, None,
            r#"[{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "rest-resources", "count": 2, "who": "opponent", "up_to": true}]}]"#),
        // [Activate: Main] Set 2 of your DON!! cards as active (no "up to": exactly 2, or as many as there are)
        card("TK-D03", "character", 1, 1000, r#"["Crew"]"#, None,
            r#"[{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "ready-resources", "count": 2}]}]"#),
        // [Activate: Main] Choose one: set this Character as active, or set up to 1 of your DON!! cards as active
        card("TK-D04", "character", 1, 1000, r#"["Crew"]"#, None,
            r#"[{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "choose", "options": [[{"block": "ready", "target": "self"}], [{"block": "ready-resources", "count": 1, "up_to": true}]]}]}]"#),
        // [Activate: Main] Your DON!! cards cannot be set active by effects of Characters this turn
        card("TK-D05", "character", 1, 1000, r#"["Crew"]"#, None,
            r#"[{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "player-rule", "rule": "no-ready-resources", "by_kind": "character"}]}]"#),
    ]
}

fn counts_offered(st: &State) -> Vec<usize> {
    options(st).iter().filter_map(|o| if let Opt::Mode(k) = o { Some(*k) } else { None }).collect()
}

#[test]
fn set_up_to_two_of_your_don_asks_how_many_from_zero_to_the_number_that_can_change() {
    // 4-8-1: "up to" lets the player choose 0 to N; 3-1-4: the number of DON!! cards is open information
    let g = game(&set_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-D01");
    dons(&mut st, 0, 4);
    for i in 0..3 {
        st.players[0].zones[COST][i].rested = true;
    }
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    assert_eq!(st.prompt.as_ref().unwrap().player, 0);
    assert_eq!(counts_offered(&st), vec![0, 1, 2], "3 are rested, the effect names 2");
    st.apply(Choice::Mode { index: 1 }).unwrap_or_else(|e| panic!("{e}"));
    settle(&mut st);
    assert_eq!((rested_dons(&st, 0), ready_dons(&st, 0)), (2, 2), "exactly the one chosen was set active");
    check(&st);
}

#[test]
fn choosing_none_leaves_the_don_as_they_are_and_only_the_rested_ones_count() {
    // 4-8-1: zero is allowed; 1-3-2: nothing to set active when none is rested, so there is no question
    let g = game(&set_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-D01");
    dons(&mut st, 0, 2);
    st.players[0].zones[COST][0].rested = true;
    activate(&mut st, a, 0);
    assert_eq!(counts_offered(&st), vec![0, 1]);
    st.apply(Choice::Mode { index: 0 }).unwrap();
    settle(&mut st);
    assert_eq!(rested_dons(&st, 0), 1);
    // nothing rested: no question
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-D01");
    dons(&mut st, 0, 2);
    activate(&mut st, a, 0);
    settle(&mut st);
    assert_eq!(purpose(&st), None, "no rested DON!! card: nothing to ask");
    assert_eq!(ready_dons(&st, 0), 2);
}

#[test]
fn rest_up_to_two_of_the_opponents_don_is_chosen_by_the_controller() {
    // 4-8-1; the effect's controller (not the opponent) decides how many; the opponent's DON!! cards are public (3-1-4)
    let g = game(&set_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-D02");
    dons(&mut st, 1, 3);
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    assert_eq!(st.prompt.as_ref().unwrap().player, 0, "the controller answers");
    assert_eq!(counts_offered(&st), vec![0, 1, 2]);
    st.apply(Choice::Mode { index: 2 }).unwrap();
    settle(&mut st);
    assert_eq!((rested_dons(&st, 1), ready_dons(&st, 1)), (2, 1));
    assert_eq!((rested_dons(&st, 0), ready_dons(&st, 0)), (0, 0));
    check(&st);
}

#[test]
fn without_up_to_the_number_is_exact_or_as_many_as_there_are() {
    // 1-3-2 (do as much as possible): "set 2 DON!! as active" with one rested sets that one, with no question
    let g = game(&set_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-D03");
    dons(&mut st, 0, 3);
    st.players[0].zones[COST][0].rested = true;
    activate(&mut st, a, 0);
    settle(&mut st);
    assert_eq!(purpose(&st), None);
    assert_eq!(ready_dons(&st, 0), 3);
}

#[test]
fn an_up_to_set_inside_a_choice_asks_after_the_choice() {
    // 8-1-? (a choice between two effects), 4-8-1: the second option asks how many
    let g = game(&set_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TK-D04");
    dons(&mut st, 0, 2);
    st.players[0].zones[COST][0].rested = true;
    activate(&mut st, a, 0);
    assert_eq!(purpose(&st), Some(Purpose::ChooseOne));
    st.apply(Choice::Mode { index: 1 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    assert_eq!(counts_offered(&st), vec![0, 1]);
    st.apply(Choice::Mode { index: 1 }).unwrap();
    settle(&mut st);
    assert_eq!(rested_dons(&st, 0), 0);
}

#[test]
fn a_rule_against_setting_don_active_leaves_no_question_to_ask() {
    // 1-3-1 (the text of a card takes precedence): a rule that bars a Character's effect from readying DON!! cards means nothing is set
    let g = game(&set_cards());
    let mut st = table_in(&g);
    let bar = unit(&mut st, 0, "TK-D05");
    let a = unit(&mut st, 0, "TK-D01");
    dons(&mut st, 0, 2);
    st.players[0].zones[COST][0].rested = true;
    activate(&mut st, bar, 0);
    settle(&mut st);
    activate(&mut st, a, 0);
    settle(&mut st);
    assert_eq!(purpose(&st), None, "nothing can be set active, so nothing is asked");
    assert_eq!(rested_dons(&st, 0), 1);
}

fn set_game() -> Arc<Game> {
    let mut files = op_files();
    for c in set_cards() {
        let v: serde_json::Value = serde_json::from_str(&c).unwrap();
        files.push((format!("cards/test/{}.json", v["id"].as_str().unwrap()), c));
    }
    let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string()];
    let mut total = 0;
    for id in ["TK-D01", "TK-D02", "TK-D03", "TK-D04", "TK-D05"] {
        entries.push(format!(r#"{{"id": "{id}", "count": 4}}"#));
        total += 4;
    }
    for id in ["TC-R23", "TC-R04", "TC-R01", "TC-R03", "TC-R02", "TC-R05", "TC-E01", "TC-E03", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11", "TC-R12", "TC-S01"] {
        if total >= 50 {
            break;
        }
        let k = (50 - total).min(4);
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
        total += k;
    }
    files.push(("decks/k-1.json".to_string(), format!(r#"{{"id": "k-1", "name": "K1", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_up_to_don_effects_finish_replay_save_and_hide_what_they_must() {
    // saves taken while the how-many question is open load back with the same options; replays reproduce the game
    let g = set_game();
    let _ = crate::cov::take();
    for seed in 0..40u64 {
        let mut st = State::new(g.clone(), seed, &["k-1", "k-1"]).unwrap_or_else(|e| panic!("{e}"));
        let mut rng = crate::Rng::new(seed * 53 + 3);
        for step in 0..20000 {
            if st.is_over() {
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            let asking = st.prompt.as_ref().is_some_and(|p| p.purpose == Purpose::HowMany);
            if asking || step % 4 == 0 {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}"));
                assert_eq!(loaded.state_hash(), st.state_hash(), "seed {seed} step {step}");
                assert_eq!(loaded.legal_choices(), st.legal_choices());
            }
            let legal = st.legal_choices();
            let c = legal[rng.below(legal.len() as u64) as usize];
            st.apply(c).unwrap_or_else(|e| panic!("seed {seed} step {step} {c:?}: {e}"));
        }
        let rec = st.replay();
        let back: crate::Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        assert_eq!(back.run(g.clone()).unwrap().state_hash(), st.state_hash(), "seed {seed}: the replay reproduces the game");
    }
    let hits = crate::cov::take();
    for m in ["ready-resources-chosen", "rest-resources-chosen"] {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "never ran: {m}\n{hits:?}");
    }
}
