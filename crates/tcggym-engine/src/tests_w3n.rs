//! Original test cards for the final coverage wave. Rule numbers refer to Comprehensive Rules 1.2.1.

use crate::catalog::{Game, MarkKind};
use crate::state::*;
use crate::tests_m7::*;
use serde_json::{Value, json};
use std::sync::Arc;

const DECK: usize = 0;
const HAND: usize = 1;
const TRASH: usize = 2;
const LIFE: usize = 3;
const CHAR: usize = 5;
const COST: usize = 8;

fn test_card(id: &str, kind: &str, cost: i64, effects: Value) -> Value {
    json!({"id": id, "name": id, "kind": kind, "colors": ["red"], "traits": ["Workshop"],
        "stats": {"cost": cost, "power": 6000}, "effects": effects, "text": "Original test card."})
}

fn actor(id: &str, actions: Value) -> Value {
    test_card(id, "character", 0, json!([{"trigger": "activate", "actions": actions}]))
}

fn with(cards: &[Value]) -> Arc<Game> {
    let texts: Vec<_> = cards.iter().map(Value::to_string).collect();
    with_cards(&texts.iter().map(String::as_str).collect::<Vec<_>>())
}

fn activate(st: &mut State, card: Handle) {
    st.apply(Choice::Activate { card, effect: 0 }).unwrap();
}

fn ordered_hand_move(side: &str, top: bool) -> Value {
    json!({"block": "move", "filter": {"side": side, "zone": "hand"}, "chooser": side,
        "pick": {"min": 2, "max": 2}, "to": "deck", "top": top, "order": true, "private": true})
}

#[test]
fn hand_to_deck_is_ordered_in_private_by_each_owner() {
    // 3-1-4, 3-1-7, 3-1-8, 8-4-4-1. Covers both ends, both seats, and too few cards for the full instruction.
    for (side, owner, top) in [("self", 0, true), ("opponent", 1, false)] {
        let g = with(&[actor("N-Order", json!([ordered_hand_move(side, top)]))]);
        let mut st = table_in(&g);
        let source = unit(&mut st, 0, "N-Order");
        let a = hand(&mut st, owner, "TC-R01");
        let b = hand(&mut st, owner, "TC-R02");
        let kept = hand(&mut st, owner, "TC-R03");
        activate(&mut st, source);
        assert_eq!(st.prompt.as_ref().unwrap().player, owner);
        choose(&mut st, a);
        assert_eq!(where_is(&st, a), Some((owner, HAND)));
        assert!(!options(&st).contains(&Opt::No));
        choose(&mut st, b);
        assert_eq!(purpose(&st), Some(if top { Purpose::TopOrder } else { Purpose::BottomOrder }));
        let viewer = 1 - owner;
        let other = st.observe(viewer);
        assert!(other.view.prompt.is_none());
        assert!(other.exposed[owner][DECK].is_empty());
        assert!(other.view.players[owner].zones[DECK].face_up.is_empty());
        assert!(other.picked.is_empty());
        let reveals = &other.view.players[owner].turn_log;
        assert_eq!(reveals.iter().map(|mark| (mark.card.as_str(), mark.unit)).collect::<Vec<_>>(), vec![("TC-R01", None), ("TC-R02", None)]);
        assert!(st.view(owner).prompt.unwrap().options.iter().all(|o| matches!(o, crate::view::OptionView::Card { id: Some(_), .. })));
        assert_no_hidden_card_stated(&st, viewer);
        let mut alternate = st.clone();
        choose(&mut alternate, b);
        choose(&mut st, a);
        assert_eq!(st.view(viewer).players[owner], alternate.view(viewer).players[owner]);
        let deck = &st.players[owner].zones[DECK];
        let end = if top { &deck[..2] } else { &deck[deck.len() - 2..] };
        assert_eq!(end.iter().map(|c| c.handle).collect::<Vec<_>>(), vec![a, b]);
        // The first answer is first in the final group at either end.
        if top {
            assert_eq!(st.observe(owner).known_top.iter().map(|c| c.handle).collect::<Vec<_>>(), vec![a, b]);
        }
        assert_eq!(where_is(&st, kept), Some((owner, HAND)));
    }
    let g = with(&[actor("N-Few", json!([ordered_hand_move("opponent", false)]))]);
    let mut st = table_in(&g);
    let source = unit(&mut st, 0, "N-Few");
    let card = hand(&mut st, 1, "TC-R01");
    activate(&mut st, source);
    choose(&mut st, card);
    settle(&mut st);
    assert_eq!(where_is(&st, card), Some((1, DECK)));
    assert_eq!(st.players[1].known_bottom, vec![card]);
    assert_eq!(st.view(0).players[1].turn_log[0].card, "TC-R01");
}

#[test]
fn a_main_effect_can_be_invoked_without_the_printed_cost() {
    // 2-7-3 (normal use), 8-4-2 (trash before resolving), 8-5-2 (card activation), 10-2-3-1-1 (effect exception).
    let invoke = |zone| json!({"block": "invoke", "filter": {"side": "self", "zone": zone, "kind": "event"}});
    let event = test_card("N-Plan", "event", 9, json!([{"trigger": "on-play", "actions": [
        {"block": "check", "conditions": [{"cond": "count", "filter": {"side": "self", "zone": "trash", "only_source": true}, "op": "==", "value": 1}]},
        {"block": "draw", "count": 1}
    ]}]));
    let counter = test_card("N-Reply", "event", 0, json!([{"trigger": "on-response", "window": "counter", "actions": [{"block": "draw", "count": 2}]}]));
    let g = with(&[actor("N-HandInvoke", json!([invoke("hand"), {"block": "draw", "count": 1}])),
        actor("N-TrashInvoke", json!([invoke("trash")])), event, counter]);
    let mut st = table_in(&g);
    let hand_actor = unit(&mut st, 0, "N-HandInvoke");
    let trash_actor = unit(&mut st, 0, "N-TrashInvoke");
    let plan = hand(&mut st, 0, "N-Plan");
    let _counter = hand(&mut st, 0, "N-Reply");
    assert!(!can_play(&st, plan));
    activate(&mut st, hand_actor);
    assert_eq!(card_options(&st), vec![plan]);
    assert_no_hidden_card_stated(&st, 1);
    choose(&mut st, plan);
    assert_eq!(where_is(&st, plan), Some((0, TRASH)));
    assert_eq!(n(&st, 0, HAND), 3);
    assert_eq!(n(&st, 0, COST), 0);
    activate(&mut st, trash_actor);
    choose(&mut st, plan);
    assert_eq!(where_is(&st, plan), Some((0, TRASH)));
    assert_eq!(n(&st, 0, HAND), 4);
}

#[test]
fn a_revealed_hand_trigger_resolves_in_its_hand_and_can_be_absent() {
    // 8-4-1-2, 10-1-5-3 (the usual relocation applies on taking damage), 11-2-2.
    let reveal = json!({"block": "reveal", "filter": {"side": "self", "zone": "hand"}, "chooser": "self", "pick": {"min": 0, "max": 1}});
    let g = with(&[actor("N-Invoker", json!([reveal, {"block": "invoke", "taken": true}])),
        test_card("N-Vault", "character", 3, json!([{"trigger": "on-taken", "actions": [{"block": "draw", "count": 1}]}]))]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "N-Invoker");
    let chosen = hand(&mut st, 0, "N-Vault");
    let other = hand(&mut st, 0, "TC-R01");
    activate(&mut st, a);
    choose(&mut st, chosen);
    assert_eq!(where_is(&st, chosen), Some((0, HAND)));
    assert_eq!(n(&st, 0, HAND), 3);
    assert!(!inst(&st, chosen).face_up);
    assert_eq!(st.players[0].turn_log.last().unwrap().kind, MarkKind::Revealed);
    activate(&mut st, a);
    choose(&mut st, other);
    assert_eq!(n(&st, 0, HAND), 3);
    assert_no_hidden_card_stated(&st, 1);
}

#[test]
fn face_down_life_placement_reports_only_the_revealed_card() {
    // 3-10-2, 11-2-1, 11-2-2: the opponent learns what went into Life, never the other cards looked at.
    let g = with(&[actor("N-Life", json!([{"block": "look-top", "count": 3, "take": 1, "to": "life",
        "top": true, "reveal_taken": true, "order_rest": true}]))]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "N-Life");
    let first = st.players[0].zones[DECK][0].handle;
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::TakeTop));
    choose(&mut st, first);
    assert_eq!(st.players[0].zones[LIFE][0].handle, first);
    assert!(!st.players[0].zones[LIFE][0].face_up);
    assert_eq!(st.view(1).players[0].turn_log.last().unwrap().kind, "revealed");
    assert!(st.view(1).prompt.is_none());
    assert!(st.observe(1).exposed[0][DECK].is_empty());
    assert_no_hidden_card_stated(&st, 1);
}

#[test]
fn the_controller_gives_a_card_from_the_receiving_units_own_pool() {
    // 4-4-2, 6-5-5. The effect controller chooses the unit and state, neither card changes owner.
    let give = json!({"block": "give-resource", "count": 1, "any_state": true,
        "filter": {"side": "any", "zones": ["leader", "character"]}, "chooser": "self", "pick": {"min": 0, "max": 1}});
    let g = with(&[actor("N-Donate", json!([give]))]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "N-Donate");
    let theirs = leader(&st, 1);
    dons(&mut st, 0, 1);
    dons(&mut st, 1, 2);
    st.players[1].zones[COST][0].rested = true;
    let tired = st.players[1].zones[COST][0].handle;
    activate(&mut st, a);
    assert!(options(&st).contains(&Opt::No));
    choose(&mut st, theirs);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    assert_eq!(st.prompt.as_ref().unwrap().player, 0);
    choose(&mut st, tired);
    assert_eq!(inst(&st, theirs).attached[0].handle, tired);
    assert!(!inst(&st, theirs).attached[0].rested);
    assert_eq!(n(&st, 0, COST), 1);
    assert_eq!(n(&st, 1, COST), 1);
}

#[test]
fn a_condition_uses_the_current_cost_and_counts_only_friendly_characters() {
    // 2-7-6, 3-1-2-1, 8-4-6. Include the source's own earlier cost change.
    let test = json!({"cond": "compare", "left": {"cards": {"side": "self", "zone": "character",
        "stats": [{"stat": "cost", "op": ">=", "value": 10}]}}, "op": "==", "right": {"cards": {"side": "self", "zone": "character"}}});
    let mut high = test_card("N-Machine", "character", 1, json!([]));
    high["continuous"] = json!([{"stat": "cost", "amount": 9}, {"stat": "power", "amount": 1700,
        "after_continuous": true, "conditions": [test]}]);
    let g = with(&[high]);
    let mut st = table_in(&g);
    let h = unit(&mut st, 0, "N-Machine");
    unit(&mut st, 1, "TC-R01");
    assert_eq!(power(&st, h), 7700);
    unit(&mut st, 0, "TC-R01");
    assert_eq!(power(&st, h), 6000);
}

#[test]
fn group_play_checks_distinct_names_and_total_before_any_card_enters() {
    // 8-4-4, 8-4-6, 3-7-5. The first play must not change the second pick's cost.
    let block = json!({"block": "play", "together": true, "filter": {"side": "self", "zone": "hand", "kind": "character"},
        "pick": {"min": 0, "max": 2, "distinct_names": true, "total": {"stat": "cost", "max": 5}}});
    let mut rebate = test_card("N-Rebate", "character", 2, json!([]));
    rebate["continuous"] = json!([{"cost": -2, "filter": {"side": "self", "zone": "hand"}}]);
    let g = with(&[actor("N-Pair", json!([block])), rebate, test_card("N-Light", "character", 3, json!([])),
        test_card("N-Heavy", "character", 5, json!([]))]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "N-Pair");
    let rebate = hand(&mut st, 0, "N-Rebate");
    let again = hand(&mut st, 0, "N-Rebate");
    let light = hand(&mut st, 0, "N-Light");
    let heavy = hand(&mut st, 0, "N-Heavy");
    activate(&mut st, a);
    choose(&mut st, rebate);
    assert_eq!(where_is(&st, rebate), Some((0, HAND)));
    assert_eq!(card_options(&st), vec![light]);
    assert!(st.observe(1).picked.is_empty());
    choose(&mut st, light);
    assert_eq!(where_is(&st, rebate), Some((0, CHAR)));
    assert_eq!(where_is(&st, light), Some((0, CHAR)));
    assert_eq!(where_is(&st, again), Some((0, HAND)));
    assert_eq!(where_is(&st, heavy), Some((0, HAND)));
}

fn round_trip_files() -> Vec<(String, String)> {
    let mut files = op_files();
    let moves = [ordered_hand_move("self", true), ordered_hand_move("self", false), ordered_hand_move("opponent", false)];
    let mut ids: Vec<String> = Vec::new();
    for (index, mov) in moves.into_iter().enumerate() {
        let id = format!("N-Order-{index}");
        let card = test_card(&id, "character", 0, json!([{"trigger": "on-play", "actions": [mov]}]));
        files.push((format!("cards/test/{id}.json"), card.to_string()));
        ids.push(id);
    }
    ids.extend(["TC-R01", "TC-R02", "TC-R03", "TC-R04", "TC-R05", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11"].into_iter().map(str::to_string));
    let mut deck = vec![json!({"id": "TC-L01", "count": 1}), json!({"id": "TC-DON", "count": 10})];
    for (i, id) in ids.into_iter().enumerate() {
        deck.push(json!({"id": id, "count": if i == 12 {2} else {4}}));
    }
    files.push(("decks/w3n-roundtrip.json".into(), json!({"id": "w3n-roundtrip", "name": "Ordering",
        "format": "cr-1.2.1", "cards": deck}).to_string()));
    files
}

#[test]
fn private_order_round_trips_through_save_replay_and_sample() {
    // 3-1-7, 3-1-8. Use legal 50-card decks so every pending state can be restored and replayed from its seed.
    let g = Arc::new(Game::load(&round_trip_files()).unwrap());
    let mut seen = [false; 2];
    for seed in 0..12 {
        let mut st = State::new(g.clone(), seed, &["w3n-roundtrip", "w3n-roundtrip"]).unwrap();
        let mut rng = crate::Rng::new(seed + 100);
        for _ in 0..350 {
            if st.is_over() {
                break;
            }
            if let Some(p) = st.prompt.as_ref().filter(|p| matches!(p.purpose, Purpose::TopOrder | Purpose::BottomOrder)) {
                seen[usize::from(p.purpose == Purpose::BottomOrder)] = true;
                let back = State::load_save_str(g.clone(), &st.save_string()).unwrap();
                assert_eq!(back.state_hash(), st.state_hash());
                assert_eq!(back.legal_choices(), st.legal_choices());
                let observation = st.observe(p.player);
                let sample = observation.sample(g.clone(), 17).unwrap_or_else(|e| panic!("{e}, prompt = {p:?}, stack = {:?}", st.stack));
                assert_eq!(sample.view(p.player), observation.view);
                assert_no_hidden_card_stated(&st, 1 - p.player);
            }
            let legal = st.legal_choices();
            let c = legal[rng.below(legal.len() as u64) as usize];
            st.apply(c).unwrap();
        }
        assert_eq!(st.replay().run(g.clone()).unwrap().state_hash(), st.state_hash());
        if seen == [true, true] {
            break;
        }
    }
    assert_eq!(seen, [true, true]);
}

#[test]
fn arrange_then_blind_pick_reveals_only_after_both_slots_are_chosen() {
    let mut files = round_trip_files();
    let id = "N-Order-0";
    let actions = json!([
        {"block": "blind-hand", "count": 2, "reorder": true},
        {"block": "choose-number", "min": 1, "max": 2}
    ]);
    files.iter_mut().find(|(name, _)| name.ends_with(&format!("/{id}.json"))).unwrap().1 =
        test_card(id, "character", 0, json!([{"trigger": "on-play", "actions": actions}])).to_string();
    let game = Arc::new(Game::load(&files).unwrap());
    let (mut state, actor) = (0..20).find_map(|seed| {
        let mut state = State::new(game.clone(), seed, &["w3n-roundtrip", "w3n-roundtrip"]).unwrap();
        state.apply(Choice::Seat { seat: 0 }).unwrap();
        while purpose(&state) == Some(Purpose::Mulligan) { say(&mut state, false); }
        state.players[0].zones[HAND].iter().find(|card| card.def == game.card_index[id]).map(|card| card.handle).map(|actor| (state, actor))
    }).expect("one of the seeded opening hands has the test card");
    play(&mut state, actor);
    assert_eq!(purpose(&state), Some(Purpose::ArrangeHand));
    assert!(state.view(0).prompt.is_none());
    let hand = &state.players[1].zones[HAND];
    let moved = hand.last().unwrap().handle;
    let other = hand[0].handle;
    choose(&mut state, moved);
    say(&mut state, false);
    assert_eq!(purpose(&state), Some(Purpose::BlindHand));
    let pick_slot = |state: &mut State, index| state.apply(Choice::Mode { index }).unwrap();
    pick_slot(&mut state, 0);
    assert_eq!(purpose(&state), Some(Purpose::BlindHand));
    assert!(state.view(0).players[1].zones[HAND].face_up.is_empty());
    assert!(state.legal_choices().iter().all(|choice| matches!(choice, Choice::Mode { index } if *index > 0)));
    assert_no_hidden_card_stated(&state, 0);
    for viewer in 0..2 {
        let obs = state.observe(viewer);
        let mut sample = obs.sample(game.clone(), 4).unwrap();
        assert_eq!(sample.view(viewer), obs.view);
        pick_slot(&mut sample, 1);
        assert_eq!(sample.view(0).players[1].zones[HAND].face_up.len(), 2);
    }
    let mut restored = State::load_save_str(game.clone(), &state.save_string()).unwrap();
    for branch in [&mut state, &mut restored] {
        pick_slot(branch, 1);
        let revealed = &branch.view(0).players[1].zones[HAND].face_up;
        assert_eq!(revealed.iter().map(|slot| slot.card.handle).collect::<Vec<_>>(), vec![moved, other]);
        pick_slot(branch, 1);
        assert!(branch.view(0).players[1].zones[HAND].face_up.is_empty());
    }
    assert_eq!(state.state_hash(), restored.state_hash());
    assert_eq!(state.replay().run(game).unwrap().state_hash(), state.state_hash());
}

#[test]
fn a_blind_discard_can_be_chosen_by_the_other_player() {
    let game = with(&[actor("N-Blind", json!([{"block": "blind-hand", "count": 2, "self_owns": true, "discard": true}]))]);
    let mut state = table_in(&game);
    let source = unit(&mut state, 0, "N-Blind");
    let keep = hand(&mut state, 0, "TC-R01");
    let first = hand(&mut state, 0, "TC-R02");
    let second = hand(&mut state, 0, "TC-R03");
    activate(&mut state, source);
    assert_eq!(state.prompt.as_ref().unwrap().player, 1);
    state.apply(Choice::Mode { index: 2 }).unwrap();
    assert_eq!(where_is(&state, second), Some((0, HAND)));
    state.apply(Choice::Mode { index: 1 }).unwrap();
    assert_eq!(where_is(&state, keep), Some((0, HAND)));
    assert_eq!(where_is(&state, first), Some((0, TRASH)));
    assert_eq!(where_is(&state, second), Some((0, TRASH)));
}

#[test]
fn all_resources_rested_requires_one_and_fails_when_one_is_given() {
    // 3-1-2, 4-4-2, 6-5-5: an attached resource is on the field without being rested.
    let rested = json!({"cards": {"side": "self", "zone": "cost-area", "rested": true}});
    let all = json!({"sum": [{"cards": {"side": "self", "zone": "cost-area"}},
        {"attached": {"side": "self", "zones": ["leader", "character"]}}]});
    let mut card = actor("N-Rested", json!([{"block": "draw", "count": 1}]));
    card["effects"][0]["conditions"] = json!([
        {"cond": "compare", "left": rested, "op": ">", "right": {"value": 0}},
        {"cond": "compare", "left": rested, "op": "==", "right": all}
    ]);
    let g = with(&[card]);
    let mut st = table_in(&g);
    let source = unit(&mut st, 0, "N-Rested");
    let activate = Choice::Activate { card: source, effect: 0 };
    assert!(!st.legal_choices().contains(&activate));
    dons(&mut st, 0, 2);
    assert!(!st.legal_choices().contains(&activate));
    st.players[0].zones[COST].iter_mut().for_each(|c| c.rested = true);
    assert!(st.legal_choices().contains(&activate));
    let attached = st.players[0].zones[COST].pop().unwrap();
    st.players[0].zones[CHAR][0].attached.push(attached);
    assert!(!st.legal_choices().contains(&activate));
}

#[test]
fn an_opponents_battle_win_can_be_replaced_but_your_own_effect_cannot() {
    // 8-1-3-4, 10-2-1-1: the wider removal wording reaches both opponent causes.
    let mut body = test_card("N-Watcher", "character", 3, json!([{"trigger": "instead-of-leave", "by": "opponent",
        "or": {"trigger": "instead-of-ko-in-battle"}, "when": {"kind": "character"},
        "cost": {"life": {"count": 1, "to": "hand"}}, "actions": []}]));
    body["stats"]["power"] = json!(1000);
    let remove = |side| json!({"block": "remove", "filter": {"side": side, "zone": "character"},
        "chooser": "self", "pick": {"min": 0, "max": 1}});
    let g = with(&[body, actor("N-Own", json!([remove("self")])), actor("N-Theirs", json!([remove("opponent")]))]);
    let mut st = table_in(&g);
    let guarded = unit(&mut st, 1, "N-Watcher");
    st.players[1].zones[CHAR][0].rested = true;
    let opponent = unit(&mut st, 0, "N-Theirs");
    activate(&mut st, opponent);
    choose(&mut st, guarded);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    assert_eq!(n(&st, 1, LIFE), 4);
    attack_unit(&mut st, opponent, guarded);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceMay));
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, guarded), Some((1, CHAR)));
    assert_eq!(n(&st, 1, LIFE), 3);

    let mine = unit(&mut st, 0, "N-Watcher");
    let remover = unit(&mut st, 0, "N-Own");
    activate(&mut st, remover);
    choose(&mut st, mine);
    assert_ne!(purpose(&st), Some(Purpose::ReplaceMay));
    assert_eq!(where_is(&st, mine), Some((0, TRASH)));
}

#[test]
fn giving_an_opponents_rested_resource_as_a_cost_can_distinguish_statuses() {
    // 4-4-2, 6-5-5, 8-3-1: giving the rested resource clears its status and pays the cost only after it is attached.
    let mut source = actor("N-Cost", json!([{"block": "draw", "count": 1}]));
    source["effects"][0]["cost"] = json!({"choose": [{"block": "give-resource", "rested_only": true,
        "count": 1, "each": 1, "filter": {"side": "opponent", "zone": "character"}}]});
    let g = with(&[source]);
    let mut st = table_in(&g);
    let source = unit(&mut st, 0, "N-Cost");
    let target = unit(&mut st, 1, "TC-R01");
    dons(&mut st, 1, 3);
    let status = g.ruleset.flags.iter().position(|f| f.name == "stays-rested").unwrap();
    let pool = &mut st.players[1].zones[COST];
    pool[0].rested = true;
    pool[1].rested = true;
    pool[1].grants.push((status, false));
    let locked = pool[1].handle;
    activate(&mut st, source);
    // The sole target can be selected automatically. Two rested resources differ by status.
    if card_options(&st) == vec![target] {
        choose(&mut st, target);
    }
    assert_eq!(purpose(&st), Some(Purpose::CostPick));
    assert_eq!(card_options(&st).len(), 2);
    assert_eq!(n(&st, 0, HAND), 0);
    choose(&mut st, locked);
    let attached = &inst(&st, target).attached[0];
    assert_eq!(attached.handle, locked);
    assert!(attached.grants.is_empty());
    assert_eq!(n(&st, 0, HAND), 1);
}

#[test]
fn resource_added_at_end_of_turn_is_active_when_it_arrives() {
    // 6-4-1-2, 6-6-1-2. Neither addition nor a separate readying happens in Main.
    let card = actor("N-Timer", json!([{"block": "delayed", "actions": [
        {"block": "add-resources", "count": 1, "up_to": true}
    ]}]));
    let g = with(&[card]);
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "N-Timer");
    let pool = g.ruleset.roles.resource_deck.unwrap();
    let added = put(&mut st, 0, pool, "TC-DON");
    activate(&mut st, a);
    assert_eq!(where_is(&st, added), Some((0, pool)));
    for _ in 0..5 {
        if st.prompt.is_some() {
            break;
        }
        end_phase(&mut st);
    }
    assert_eq!(purpose(&st), Some(Purpose::HowMany));
    st.apply(Choice::Mode { index: 1 }).unwrap();
    assert_eq!(where_is(&st, added), Some((0, COST)));
    assert!(!inst(&st, added).rested);
}

#[test]
fn negation_and_attack_restriction_share_the_same_target_and_expiry() {
    // 6-2-1, 8-1-4-2, 8-2. Both statuses last through the affected player's next turn.
    let g = with(&[actor("N-Warden", json!([{"block": "grant-flag", "flag": "effects-negated", "also": ["cannot-attack"],
        "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1},
        "duration": "end-of-opponent-next-turn"}]))]);
    let mut st = table_in(&g);
    let warden = unit(&mut st, 0, "N-Warden");
    let restricted = unit(&mut st, 1, "TC-R01");
    let other = unit(&mut st, 1, "TC-R02");
    activate(&mut st, warden);
    choose(&mut st, restricted);
    assert!(has_flag(&st, restricted, "effects-negated"));
    assert!(has_flag(&st, restricted, "cannot-attack"));
    assert!(!has_flag(&st, other, "effects-negated"));
    for _ in 0..12 {
        if st.active == 1 && st.phase_name() == "main" {
            break;
        }
        end_phase(&mut st);
    }
    assert_eq!(st.active, 1);
    assert!(has_flag(&st, restricted, "effects-negated"));
    assert!(has_flag(&st, restricted, "cannot-attack"));
    for _ in 0..12 {
        if st.active == 0 && st.phase_name() == "main" {
            break;
        }
        end_phase(&mut st);
    }
    assert_eq!(st.active, 0);
    assert!(!has_flag(&st, restricted, "effects-negated"));
    assert!(!has_flag(&st, restricted, "cannot-attack"));
}
