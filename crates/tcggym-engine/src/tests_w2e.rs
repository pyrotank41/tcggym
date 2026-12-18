//! rules fixes (damage one point at a time, effects kept for the end of the turn, replacement and
//! negated effects, protections that test the opposing card) and the remaining engine features, proven on **original** test
//! cards (inline JSON, shaped like real ones). Each test cites the comprehensive-rules numbers (version 1.2.1) it checks; no
//! rules text is copied.

use super::tests_m7::*;
use crate::catalog::Game;
use crate::state::*;
use std::sync::Arc;

// zones of the One Piece ruleset, in declaration order
const DECK: usize = 0;
const HAND: usize = 1;
const TRASH: usize = 2;
const LIFE: usize = 3;
#[allow(dead_code)]
const LEADER: usize = 4;
const CHAR: usize = 5;
#[allow(dead_code)]
const COST: usize = 8;

fn game(cards: &[String]) -> Arc<Game> {
    let refs: Vec<&str> = cards.iter().map(|s| s.as_str()).collect();
    with_cards(&refs)
}

/// The One Piece pack with extra cards and an edited ruleset.
fn game_edited(cards: &[String], edit: impl FnOnce(&mut serde_json::Value)) -> Arc<Game> {
    let mut files = op_files();
    let file = files.iter_mut().find(|(p, _)| p == "ruleset/ruleset.json").unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&file.1).unwrap();
    edit(&mut v);
    file.1 = serde_json::to_string(&v).unwrap();
    for t in cards {
        let v: serde_json::Value = serde_json::from_str(t).unwrap();
        let id = v["id"].as_str().unwrap().to_string();
        files.push((format!("cards/test/{id}.json"), t.clone()));
    }
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

/// A character with the given effects (JSON list text).
fn ch(id: &str, effects: &str) -> String {
    ch_stats(id, 2, 3000, effects)
}

fn ch_stats(id: &str, cost: i64, power: i64, effects: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "character", "stats": {{"cost": {cost}, "power": {power}, "counter": 1000}}, "colors": ["red"], "traits": ["Crew"], "effects": {effects}, "text": "test"}}"#)
}

/// A character with an `activate` ability running the given actions (JSON list text).
#[allow(dead_code)]
fn act(id: &str, actions: &str) -> String {
    ch(id, &format!(r#"[{{"trigger": "activate", "actions": {actions}}}]"#))
}

#[allow(dead_code)]
fn activate(st: &mut State, card: Handle) {
    st.apply(Choice::Activate { card, effect: 0 }).unwrap_or_else(|e| panic!("activate {card:?}: {e}"));
}

fn deck_top(st: &State, p: usize, k: usize) -> Handle {
    st.players[p].zones[DECK][k].handle
}

fn life(st: &State, p: usize, k: usize) -> Handle {
    st.players[p].zones[LIFE][k].handle
}

/// Put `card` on top of seat `p`'s Life.
fn life_top(st: &mut State, p: usize, card: &str) -> Handle {
    let h = put(st, p, LIFE, card);
    let last = st.players[p].zones[LIFE].pop().unwrap();
    st.players[p].zones[LIFE].insert(0, last);
    h
}

/// Check that no viewer is shown a hidden card (saves and samples are checked in the random games at the end, since the
/// hand-built tables here do not hold the cards of a deck list).
fn check_round_trip(_g: &Arc<Game>, st: &State) {
    for viewer in 0..2 {
        assert_no_hidden_card_stated(st, viewer);
    }
}

// ---------------------------------------------------------------------------------------------
// Open question 52: damage of 2 or more is dealt one point at a time (rules 4-6-2-2, 7-1-4-1-1-3, 8-6-2-1).

/// [Trigger] add the top card of your deck to the top of your Life; a [Trigger] play this card, with [On Play] draw 1.
fn trigger_cards() -> Vec<String> {
    vec![
        ch("TX-E01", r#"[{"trigger": "on-taken", "actions": [{"block": "add-to-damage", "from": "deck", "count": 1}]}]"#),
        ch("TX-E02", r#"[{"trigger": "on-taken", "actions": [{"block": "play", "source": "self"}]}, {"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Double Attack], 6000 power
        r#"{"id": "TX-E03", "name": "Test TX-E03", "kind": "character", "stats": {"cost": 4, "power": 6000, "counter": 0}, "colors": ["red"], "flags": ["double-attack"], "text": "test"}"#.to_string(),
    ]
}

#[test]
fn a_double_hit_takes_the_second_life_card_only_after_the_first_cards_trigger_has_resolved() {
    // 7-1-4-1-1-3 repeats 7-1-4-1-1-2 once per point; 8-6-2-1: the damage processing is suspended while the [Trigger] resolves.
    // The first card's [Trigger] puts a deck card on top of the Life, so the second point takes that card.
    let g = game(&trigger_cards());
    let mut st = table_in(&g);
    let first = life_top(&mut st, 1, "TX-E01");
    let second = life(&st, 1, 1);
    let d = deck_top(&st, 1, 0);
    let a = unit(&mut st, 0, "TX-E03");
    let l = leader(&st, 1);
    attack_unit(&mut st, a, l);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    assert_eq!(where_is(&st, second), Some((1, LIFE)), "the second card is not taken before the first card's question");
    assert!(st.stack.iter().any(|t| matches!(t, Task::Damage { left: 1, .. })), "one point waits");
    check_round_trip(&g, &st);
    say(&mut st, true);
    assert_eq!(where_is(&st, first), Some((1, TRASH)), "the [Trigger] card is trashed after its effect (10-1-5-3)");
    assert_eq!(purpose(&st), Some(Purpose::Taken), "the second point's question");
    assert_eq!(where_is(&st, d), Some((1, 10)), "the second point checks the card the [Trigger] added");
    assert_eq!(where_is(&st, second), Some((1, LIFE)));
    check_round_trip(&g, &st);
    say(&mut st, false);
    assert_eq!(n(&st, 1, LIFE), 5);
    assert!(st.prompt.is_none());
}

#[test]
fn what_a_trigger_sets_off_during_the_damage_waits_until_all_the_damage_is_dealt() {
    // 8-6-2: an effect whose timing is met during damage processing activates after all of it. The first card plays itself
    // ([Trigger]); its [On Play] (draw 1) resolves only after the second point's question.
    let g = game(&trigger_cards());
    let mut st = table_in(&g);
    let first = life_top(&mut st, 1, "TX-E02");
    let second = life(&st, 1, 1);
    let d = deck_top(&st, 1, 0);
    let a = unit(&mut st, 0, "TX-E03");
    let l = leader(&st, 1);
    let hand0 = n(&st, 1, HAND);
    attack_unit(&mut st, a, l);
    pass_all(&mut st);
    say(&mut st, true);
    settle(&mut st);
    assert_eq!(where_is(&st, first), Some((1, CHAR)), "played by its [Trigger]");
    assert_eq!(purpose(&st), Some(Purpose::Taken), "the second point comes before the [On Play]");
    assert_eq!(where_is(&st, second), Some((1, 10)), "the second card is being checked");
    assert_eq!(where_is(&st, d), Some((1, DECK)), "nothing drawn yet");
    check_round_trip(&g, &st);
    say(&mut st, false);
    settle(&mut st);
    assert_eq!(n(&st, 1, HAND), hand0 + 2, "the second Life card, then the [On Play] draw");
    assert!(st.prompt.is_none());
}

#[test]
fn without_the_ruleset_flag_every_damage_card_is_taken_first() {
    // Older rulesets keep their behaviour (`damage_one_at_a_time` defaults to off).
    let g = game_edited(&trigger_cards(), |v| {
        v["damage_one_at_a_time"] = serde_json::json!(false);
        v["zones"][LIFE]["damage_zone"].as_object_mut().unwrap().remove("check_in");
    });
    let mut st = table_in(&g);
    let _first = life_top(&mut st, 1, "TX-E01");
    let second = life(&st, 1, 1);
    let a = unit(&mut st, 0, "TX-E03");
    let l = leader(&st, 1);
    attack_unit(&mut st, a, l);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Taken));
    assert_eq!(where_is(&st, second), Some((1, HAND)), "both cards were taken at once");
}

#[test]
fn the_opponent_sees_the_damage_waiting_but_not_the_taken_card() {
    // 3-4-3 / 4-6: the hand is secret; the number of points still to deal is open.
    let g = game(&trigger_cards());
    let mut st = table_in(&g);
    life_top(&mut st, 1, "TX-E01");
    let a = unit(&mut st, 0, "TX-E03");
    let l = leader(&st, 1);
    attack_unit(&mut st, a, l);
    pass_all(&mut st);
    let obs = st.observe(0);
    assert!(obs.pending.iter().any(|p| matches!(p, crate::observation::PendingObs::Damage { player: 1, left: 1, .. })));
    assert!(obs.pending.iter().any(|p| matches!(p, crate::observation::PendingObs::Taken { source: None, card: None, .. })));
    assert_no_hidden_card_stated(&st, 0);
}

// ---------------------------------------------------------------------------------------------
// Rule 6-6-1-2: effects kept for the end of the turn ("at the end of this turn, ..."); open question 53.

fn delayed_cards() -> Vec<String> {
    vec![
        // activated: +1000 power for the turn, and the card goes to the trash when the turn ends
        act("TX-E10", r#"[{"block": "bonus", "stat": "power", "amount": 1000, "target": "self"}, {"block": "delayed", "actions": [{"block": "move", "target": "self", "to": "trash"}]}]"#),
        // [Activate: Main] at the end of this turn, draw 1 card
        act("TX-E11", r#"[{"block": "delayed", "actions": [{"block": "draw", "count": 1}]}]"#),
        // [Activate: Main] at the end of this turn, trash 1 card from the top of your deck
        act("TX-E12", r#"[{"block": "delayed", "actions": [{"block": "mill", "count": 1}]}]"#),
        // [Activate: Main] return up to 1 of your Characters to the owner's hand
        act("TX-E13", r#"[{"block": "move", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "hand"}]"#),
        // [Activate: Main] play up to 1 Character card from your hand; then place the Character played by this effect at the bottom
        // of the owner's deck at the end of this turn
        act("TX-E14", r#"[{"block": "play", "filter": {"side": "self", "zone": "hand", "kind": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}, {"block": "delayed", "actions": [{"block": "move", "target": "that-card", "to": "deck"}]}]"#),
        // When your opponent attacks: at the end of this turn, this Character gains +1000 power during this turn; draw 1 card
        ch("TX-E15", r#"[{"trigger": "on-opponent-attack", "actions": [{"block": "delayed", "actions": [{"block": "bonus", "stat": "power", "amount": 1000, "target": "self"}, {"block": "draw", "count": 1}]}]}]"#),
        // [Activate: Main] at the end of this turn, K.O. all of your opponent's Characters
        act("TX-E16", r#"[{"block": "delayed", "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "all"}]}]"#),
        // [On Play] at the end of this turn, draw 1 card
        ch("TX-E17", r#"[{"trigger": "on-play", "actions": [{"block": "delayed", "actions": [{"block": "draw", "count": 1}]}]}]"#),
    ]
}

/// End the turn of seat 0 and stop at the first question (or at seat 1's main phase).
fn end_turn(st: &mut State) {
    end_phase(st);
    while st.prompt.is_none() && st.active == 0 {
        end_phase(st);
    }
}

#[test]
fn an_effect_kept_for_the_end_of_the_turn_runs_then_and_not_before() {
    // 6-6-1-2: "at the end of this turn" is processed after the end-of-turn auto effects, before the turn ends.
    let g = game(&delayed_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-E10");
    activate(&mut st, a);
    assert_eq!(power(&st, a), 4000);
    assert_eq!(where_is(&st, a), Some((0, CHAR)), "still on the field during the turn");
    assert_eq!(st.players[0].delayed.len(), 1);
    assert_eq!(st.observe(1).view.players[0].delayed.len(), 1, "public: it resolved in the open");
    end_turn(&mut st);
    assert_eq!(where_is(&st, a), Some((0, TRASH)), "trashed at the end of the turn");
    assert!(st.players[0].delayed.is_empty());
    assert_eq!(st.active, 1);
}

#[test]
fn several_kept_effects_of_a_player_run_in_the_order_that_player_chooses() {
    // 6-6-1-2 (1): "if there are multiple such processes, the turn player may process them in any order".
    let g = game(&delayed_cards());
    for first_mill in [false, true] {
        let mut st = table_in(&g);
        let a = unit(&mut st, 0, "TX-E11");
        let b = unit(&mut st, 0, "TX-E12");
        let (d0, d1) = (deck_top(&st, 0, 0), deck_top(&st, 0, 1));
        activate(&mut st, a);
        activate(&mut st, b);
        end_turn(&mut st);
        assert_eq!(purpose(&st), Some(Purpose::DelayedOrder));
        assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1)], "one option per kept effect, in the order they were made");
        st.apply(Choice::Mode { index: if first_mill { 1 } else { 0 } }).unwrap();
        assert_eq!(purpose(&st), None, "the last one needs no question");
        if first_mill {
            assert_eq!((where_is(&st, d0), where_is(&st, d1)), (Some((0, TRASH)), Some((0, HAND))));
        } else {
            assert_eq!((where_is(&st, d0), where_is(&st, d1)), (Some((0, HAND)), Some((0, TRASH))));
        }
        assert_eq!(st.active, 1);
    }
}

#[test]
fn the_turn_players_kept_effects_run_before_the_other_players_and_a_card_that_moved_forgets_its_own() {
    // 6-6-1-2 (1) then (2); 3-1-6: the non-turn player's effect about "this Character" is forgotten once that Character is K.O.'d.
    let g = game(&delayed_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-E16");
    let w = unit(&mut st, 1, "TX-E15");
    let attacker = unit(&mut st, 0, "TC-R01");
    activate(&mut st, k);
    let l = leader(&st, 1);
    attack_unit(&mut st, attacker, l);
    settle(&mut st);
    pass_all(&mut st);
    if purpose(&st) == Some(Purpose::Taken) {
        say(&mut st, false);
    }
    assert_eq!(st.players[1].delayed.len(), 1, "kept by the opponent's attack trigger");
    let hand1 = n(&st, 1, HAND);
    end_turn(&mut st);
    assert_eq!(where_is(&st, w), Some((1, TRASH)), "the turn player's kept K.O. ran first");
    assert!(st.players[1].delayed.is_empty(), "the other player's kept effect about that Character was forgotten (3-1-6)");
    assert_eq!(n(&st, 1, HAND), hand1 + 1, "only seat 1's normal draw of its new turn");
}

#[test]
fn a_kept_effect_about_its_own_card_is_forgotten_when_the_card_leaves_and_returns() {
    // 3-1-6: the card that comes back is a new card.
    let g = game(&delayed_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-E10");
    let r = unit(&mut st, 0, "TX-E13");
    activate(&mut st, a);
    activate(&mut st, r);
    choose(&mut st, a);
    assert_eq!(where_is(&st, a), Some((0, HAND)));
    assert!(st.players[0].delayed.is_empty());
    dons(&mut st, 0, 2);
    play(&mut st, a);
    settle(&mut st);
    end_turn(&mut st);
    assert_eq!(where_is(&st, a), Some((0, CHAR)), "not trashed: it is a new card");
}

#[test]
fn a_kept_effect_acts_on_the_card_an_earlier_step_played() {
    // 6-6-1-2 with "the Character played by this effect" (that card, kept with the effect).
    let g = game(&delayed_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-E14");
    let x = hand(&mut st, 0, "TC-R01");
    activate(&mut st, a);
    choose(&mut st, x);
    settle(&mut st);
    assert_eq!(where_is(&st, x), Some((0, CHAR)));
    assert_eq!(st.players[0].delayed[0].chosen, Some(x));
    end_turn(&mut st);
    assert_eq!(where_is(&st, x), Some((0, DECK)));
    assert_eq!(st.players[0].zones[DECK].last().map(|c| c.handle), Some(x), "at the bottom");
}

#[test]
fn a_kept_effect_whose_card_went_to_the_hand_does_not_show_that_card_to_the_opponent() {
    // 3-4-3: the hand is secret. The kept effect (draw 1) does not act on its own card, so it is kept, but the opponent is not told
    // which hand card made it.
    let g = game(&delayed_cards());
    let mut st = table_in(&g);
    let x = hand(&mut st, 0, "TX-E17");
    dons(&mut st, 0, 2);
    play(&mut st, x);
    settle(&mut st);
    let r = unit(&mut st, 0, "TX-E13");
    activate(&mut st, r);
    choose(&mut st, x);
    assert_eq!(where_is(&st, x), Some((0, HAND)));
    assert_eq!(st.players[0].delayed.len(), 1);
    let theirs = &st.observe(1).view.players[0].delayed[0];
    assert_eq!((theirs.source, theirs.hidden), (None, true));
    let mine = &st.observe(0).view.players[0].delayed[0];
    assert_eq!(mine.source, Some(x));
    assert_no_hidden_card_stated(&st, 1);
    let h = n(&st, 0, HAND);
    end_turn(&mut st);
    assert_eq!(n(&st, 0, HAND), h + 1);
}

// ---------------------------------------------------------------------------------------------
// Rule 8-1-3-4: replacement effects ("would be K.O.'d / removed from the field ... instead"); open question 54.

fn replacement_cards() -> Vec<String> {
    vec![
        // [Once Per Turn] If this Character would be removed from the field, you may trash 1 card from your hand instead.
        // [On K.O.] draw 1 card.
        ch("TX-E20", r#"[{"trigger": "instead-of-leave", "once_per_turn": "card", "actions": [{"block": "discard", "count": 1}]}, {"trigger": "on-destroyed", "actions": [{"block": "draw", "count": 1}]}]"#),
        // a counter Event: for the rest of the turn, a discard may replace any battle K.O. of its owner's Characters
        format!(r#"{{"id": "TX-E21", "name": "Test TX-E21", "kind": "event", "stats": {{"cost": 0}}, "colors": ["red"], "text": "test", "effects": [{{"trigger": "on-response", "window": "counter", "actions": [{{"block": "player-rule", "rule": "replace", "instead_of": "instead-of-ko-in-battle", "filter": {{"kind": "character"}}, "discard": 1}}]}}]}}"#),
        // [Activate: Main] K.O. up to 1 of your opponent's Characters; [Activate: Main] return up to 1 of your opponent's Characters to the owner's hand
        ch("TX-E22", r#"[{"trigger": "activate", "actions": [{"block": "remove", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]},
                        {"trigger": "activate", "actions": [{"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "hand"}]}]"#),
        // If this Character would be K.O.'d, you may trash 1 card from your hand instead (no limit).
        ch("TX-E23", r#"[{"trigger": "instead-of-ko", "actions": [{"block": "discard", "count": 1}]}]"#),
        // [Activate: Main] your Characters: the rule of TX-E21 for this turn (to test it outside a battle window)
        act("TX-E24", r#"[{"block": "player-rule", "rule": "replace", "instead_of": "instead-of-ko-in-battle", "filter": {"kind": "character"}, "discard": 1}]"#),
    ]
}

fn ko_with(st: &mut State, user: Handle, victim: Handle) {
    st.apply(Choice::Activate { card: user, effect: 0 }).unwrap();
    choose(st, victim);
}

#[test]
fn a_card_that_would_be_removed_may_trash_a_hand_card_instead_once_per_turn() {
    // 8-1-3-4, 8-1-3-4-1 (may decline), 10-2-13 (once per turn), 10-2-1-3 / 3-1-6 ([On K.O.] only when it really leaves).
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-E22");
    let v = unit(&mut st, 1, "TX-E20");
    let h1 = hand(&mut st, 1, "TC-R01");
    let h2 = hand(&mut st, 1, "TC-R01");
    ko_with(&mut st, k, v);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceInstead));
    assert_eq!(st.prompt.as_ref().unwrap().player, 1, "the owner of the replacement effect decides");
    assert_eq!(options(&st), vec![Opt::Card(h1), Opt::Card(h2), Opt::No]);
    assert_no_hidden_card_stated(&st, 0);
    choose(&mut st, h1);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, CHAR)), "replaced: it stays");
    assert_eq!(where_is(&st, h1), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), 1, "no [On K.O.] draw");
    // once per turn: the second K.O. this turn is not replaced
    let k2 = unit(&mut st, 0, "TX-E22");
    ko_with(&mut st, k2, v);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), 2, "[On K.O.] drew a card");
}

#[test]
fn declining_the_replacement_lets_the_card_leave_and_an_empty_hand_cannot_replace() {
    // 8-1-3-4-1; 8-1-3-4-5: a replacement that cannot be carried out cannot be applied.
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-E22");
    let v = unit(&mut st, 1, "TX-E23");
    hand(&mut st, 1, "TC-R01");
    ko_with(&mut st, k, v);
    say(&mut st, false);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-E22");
    let v = unit(&mut st, 1, "TX-E23");
    ko_with(&mut st, k, v);
    assert_eq!(purpose(&st), None, "nothing to trash: no question");
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
}

#[test]
fn a_ko_replacement_does_not_cover_a_return_to_the_hand_but_a_removal_replacement_does() {
    // 8-1-3-4: the replacement names what it replaces; being returned to the hand is a removal from the field, not a K.O.
    let g = game(&replacement_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-E22");
    let a = unit(&mut st, 1, "TX-E23");
    let b = unit(&mut st, 1, "TX-E20");
    hand(&mut st, 1, "TC-R01");
    st.apply(Choice::Activate { card: k, effect: 1 }).unwrap();
    choose(&mut st, a);
    assert_eq!(where_is(&st, a), Some((1, HAND)), "a K.O. replacement does not apply");
    let mut st2 = table_in(&g);
    let k = unit(&mut st2, 0, "TX-E22");
    let b2 = unit(&mut st2, 1, "TX-E20");
    let h = hand(&mut st2, 1, "TC-R01");
    let _ = b;
    st2.apply(Choice::Activate { card: k, effect: 1 }).unwrap();
    choose(&mut st2, b2);
    assert_eq!(purpose(&st2), Some(Purpose::ReplaceInstead));
    choose(&mut st2, h);
    assert_eq!(where_is(&st2, b2), Some((1, CHAR)));
}

#[test]
fn a_replacement_rule_for_the_turn_covers_battle_kos_of_any_of_the_players_characters_only() {
    // 8-1-3-4, 8-1-4-2 (a rule for the turn also covers cards that arrive later), 7-1-4-1-2 (K.O. in battle).
    let mut cards = replacement_cards();
    cards.extend(trigger_cards());
    let g = game(&cards);
    let mut st = table_in(&g);
    let r = unit(&mut st, 1, "TX-E24");
    // seat 1 sets up the rule on its own turn: make seat 1 the active player for the activation, then hand the turn back
    st.active = 1;
    st.apply(Choice::Activate { card: r, effect: 0 }).unwrap();
    st.active = 0;
    assert_eq!(st.players[1].rules.len(), 1);
    let late = unit(&mut st, 1, "TC-R01");
    st.players[1].zones[CHAR].iter_mut().for_each(|c| c.rested = true);
    let h = hand(&mut st, 1, "TC-R01");
    let a = unit(&mut st, 0, "TX-E03");
    attack_unit(&mut st, a, late);
    pass_all(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::ReplaceInstead), "a battle K.O. of a Character that arrived after the rule");
    choose(&mut st, h);
    settle(&mut st);
    assert_eq!(where_is(&st, late), Some((1, CHAR)));
    // an effect K.O. is not covered
    hand(&mut st, 1, "TC-R01");
    let k = unit(&mut st, 0, "TX-E22");
    ko_with(&mut st, k, late);
    assert_eq!(where_is(&st, late), Some((1, TRASH)));
}

// ---------------------------------------------------------------------------------------------
// Rule 8-2: negated effects.

fn negate_cards() -> Vec<String> {
    vec![
        // [Blocker]; your other Characters gain +1000 power; [Activate: Main] draw 1; [On K.O.] draw 1; [When Attacking] draw 1
        format!(r#"{{"id": "TX-E30", "name": "Test TX-E30", "kind": "character", "stats": {{"cost": 3, "power": 4000, "counter": 1000}}, "colors": ["red"], "flags": ["blocker"], "text": "test",
            "continuous": [{{"filter": {{"side": "self", "zone": "character", "other_than_source": true}}, "stat": "power", "amount": 1000}}],
            "effects": [{{"trigger": "activate", "actions": [{{"block": "draw", "count": 1}}]}}, {{"trigger": "on-destroyed", "actions": [{{"block": "draw", "count": 1}}]}}, {{"trigger": "on-attack", "actions": [{{"block": "draw", "count": 1}}]}}]}}"#),
        // [Activate: Main] negate the effect of up to 1 of your opponent's Characters during this turn; then, if that Character has
        // 4000 power or less, K.O. it
        act("TX-E31", r#"[{"block": "grant-flag", "flag": "effects-negated", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}},
                          {"block": "check", "conditions": [{"cond": "that-card", "filter": {"stats": [{"stat": "power", "op": "<=", "value": 4000}]}}]}, {"block": "remove", "target": "that-card"}]"#),
        // [Activate: Main] negate the effect of up to 1 of your Characters during this turn (for testing one's own card)
        act("TX-E32", r#"[{"block": "grant-flag", "flag": "effects-negated", "target": "chosen", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
        // [Activate: Main] up to 1 of your Characters gains [Blocker] during this turn
        act("TX-E33", r#"[{"block": "grant-flag", "flag": "blocker", "target": "chosen", "filter": {"side": "self", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]"#),
    ]
}

#[test]
fn a_negated_card_loses_its_printed_keywords_continuous_activated_and_triggered_effects_for_the_turn() {
    // 8-2-1-1: the invalid effect does not occur (keyword effects included, 10-1); 6-6-1-3: "during this turn" ends with the turn.
    let g = game(&negate_cards());
    let mut st = table_in(&g);
    let x = unit(&mut st, 0, "TX-E30");
    let buddy = unit(&mut st, 0, "TC-R01");
    let n0 = unit(&mut st, 0, "TX-E32");
    assert!(has_flag(&st, x, "blocker"));
    let p0 = power(&st, buddy);
    assert!(st.legal_choices().contains(&Choice::Activate { card: x, effect: 0 }));
    activate(&mut st, n0);
    choose(&mut st, x);
    assert!(has_flag(&st, x, "effects-negated"));
    assert!(!has_flag(&st, x, "blocker"), "its printed [Blocker] is invalid");
    assert_eq!(power(&st, buddy), p0 - 1000, "its continuous effect is invalid");
    assert!(!st.legal_choices().contains(&Choice::Activate { card: x, effect: 0 }), "its activated effect cannot be activated");
    // its [When Attacking] does not activate
    let h = n(&st, 0, HAND);
    let l = leader(&st, 1);
    attack_unit(&mut st, x, l);
    settle(&mut st);
    assert_eq!(n(&st, 0, HAND), h, "no [When Attacking] draw");
    pass_all(&mut st);
    if purpose(&st) == Some(Purpose::Taken) {
        say(&mut st, false);
    }
    // the next turn it is back
    end_phase(&mut st);
    while st.prompt.is_none() && st.active == 0 {
        end_phase(&mut st);
    }
    assert!(!has_flag(&st, x, "effects-negated"));
    assert!(has_flag(&st, x, "blocker"));
}

#[test]
fn a_flag_another_effect_gives_a_negated_card_stays() {
    // 8-2-4: a card whose effects are invalid that gains a new effect keeps it.
    let g = game(&negate_cards());
    let mut st = table_in(&g);
    let x = unit(&mut st, 0, "TC-R01");
    let n0 = unit(&mut st, 0, "TX-E32");
    let giver = unit(&mut st, 0, "TX-E33");
    activate(&mut st, n0);
    choose(&mut st, x);
    activate(&mut st, giver);
    choose(&mut st, x);
    assert!(has_flag(&st, x, "blocker"), "given by another effect after the negation");
}

#[test]
fn a_negated_character_kod_by_the_same_effect_does_not_activate_its_on_ko() {
    // 8-2-1-1 with "Then, if that Character has 4000 power or less, K.O. it" (the card read as it is now, on the field).
    let g = game(&negate_cards());
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-E31");
    let v = unit(&mut st, 1, "TX-E30");
    let h = n(&st, 1, HAND);
    activate(&mut st, k);
    choose(&mut st, v);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, TRASH)));
    assert_eq!(n(&st, 1, HAND), h, "no [On K.O.] draw");
    // a bigger one is negated but stays
    let mut st = table_in(&g);
    let k = unit(&mut st, 0, "TX-E31");
    let v = unit(&mut st, 1, "TX-E30");
    st.players[1].zones[CHAR][0].mods.push((1, 1000));
    activate(&mut st, k);
    choose(&mut st, v);
    assert_eq!(where_is(&st, v), Some((1, CHAR)), "5000 power now: not K.O.'d");
    assert!(has_flag(&st, v, "effects-negated"));
}

// ---------------------------------------------------------------------------------------------
// Rules 1-3-3, 7-1-4-1-2, 10-2-1-3: protections that test the opposing card (open question 55).

fn vs_cards() -> Vec<String> {
    let attr = |id: &str, a: &str, power: i64| format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "character", "stats": {{"cost": 3, "power": {power}, "counter": 1000}}, "colors": ["red"], "attributes": ["{a}"], "text": "test", "effects": [{{"trigger": "activate", "actions": [{{"block": "remove", "filter": {{"side": "opponent", "zone": "character"}}, "chooser": "self", "pick": {{"min": 0, "max": 1}}}}]}}]}}"#);
    vec![
        // safe in battle from cards of one attribute
        r#"{"id": "TX-E40", "name": "Test TX-E40", "kind": "character", "stats": {"cost": 3, "power": 3000, "counter": 1000}, "colors": ["red"], "text": "test",
            "continuous": [{"flag": "cannot-be-koed-in-battle", "vs": {"attributes": {"any": ["Slash"]}}}]}"#.to_string(),
        // safe in battle from Leaders
        r#"{"id": "TX-E41", "name": "Test TX-E41", "kind": "character", "stats": {"cost": 3, "power": 3000, "counter": 1000}, "colors": ["red"], "text": "test",
            "continuous": [{"flag": "cannot-be-koed-in-battle", "vs": {"kind": "leader"}}]}"#.to_string(),
        // This Character cannot be K.O.'d by effects of Characters without the <Slash> attribute.
        r#"{"id": "TX-E42", "name": "Test TX-E42", "kind": "character", "stats": {"cost": 3, "power": 3000, "counter": 1000}, "colors": ["red"], "text": "test",
            "continuous": [{"flag": "cannot-be-koed-by-effects", "vs": {"kind": "character", "attributes": {"not": ["Slash"]}}}]}"#.to_string(),
        attr("TX-E43", "Slash", 6000),
        attr("TX-E44", "Strike", 6000),
    ]
}

#[test]
fn a_protection_against_an_attribute_holds_only_against_cards_with_it() {
    // 7-1-4-1-2: the attacked Character loses the battle; 1-3-3: its protection against <Slash> cards wins over the K.O.
    let g = game(&vs_cards());
    for (attacker, kod) in [("TX-E43", false), ("TX-E44", true)] {
        let mut st = table_in(&g);
        let v = unit(&mut st, 1, "TX-E40");
        st.players[1].zones[CHAR][0].rested = true;
        let a = unit(&mut st, 0, attacker);
        attack_unit(&mut st, a, v);
        pass_all(&mut st);
        settle(&mut st);
        assert_eq!(where_is(&st, v).map(|x| x.1) == Some(TRASH), kod, "{attacker}");
        assert!(!has_flag(&st, v, "cannot-be-koed-in-battle") || !kod, "a protection against some cards is not a flag the card simply has");
    }
}

#[test]
fn a_protection_against_leaders_holds_against_a_leader_only() {
    let g = game(&vs_cards());
    let mut st = table_in(&g);
    let v = unit(&mut st, 1, "TX-E41");
    st.players[1].zones[CHAR][0].rested = true;
    let l = leader(&st, 0);
    st.players[0].zones[LEADER][0].mods.push((1, 5000));
    attack_unit(&mut st, l, v);
    pass_all(&mut st);
    settle(&mut st);
    assert_eq!(where_is(&st, v), Some((1, CHAR)), "not K.O.'d by a Leader");
}

#[test]
fn a_protection_against_effects_of_some_characters_tests_the_card_whose_effect_acts() {
    let g = game(&vs_cards());
    let mut st = table_in(&g);
    let v = unit(&mut st, 1, "TX-E42");
    let strike = unit(&mut st, 0, "TX-E44");
    let slash = unit(&mut st, 0, "TX-E43");
    activate(&mut st, strike);
    choose(&mut st, v);
    assert_eq!(where_is(&st, v), Some((1, CHAR)));
    activate(&mut st, slash);
    choose(&mut st, v);
    assert_eq!(where_is(&st, v), Some((1, TRASH)), "a <Slash> Character's effect may K.O. it");
}

// ---------------------------------------------------------------------------------------------
// Rule 8-4-4-1 ("up to N"): a bonus given to several picked cards, each picked at most once.

fn several_cards() -> Vec<String> {
    vec![
        // [Activate: Main] give up to 2 of your opponent's Characters -2000 power during this turn
        act("TX-E50", r#"[{"block": "bonus", "stat": "power", "amount": -2000, "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 2}}]"#),
    ]
}

#[test]
fn a_bonus_to_up_to_two_cards_never_picks_one_card_twice() {
    let g = game(&several_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-E50");
    let x = unit(&mut st, 1, "TC-R01");
    let y = unit(&mut st, 1, "TC-R01");
    let (px, py) = (power(&st, x), power(&st, y));
    activate(&mut st, a);
    assert_eq!(card_options(&st), vec![x, y]);
    choose(&mut st, x);
    assert_eq!(st.picked, vec![x]);
    assert_eq!(card_options(&st), vec![y], "the first pick is not offered again");
    assert!(options(&st).contains(&Opt::No), "up to: may stop");
    choose(&mut st, y);
    assert_eq!((power(&st, x), power(&st, y)), (px - 2000, py - 2000));
    assert!(st.picked.is_empty(), "forgotten once the selection is over");
    // with one card only: it is picked once, then the question ends
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-E50");
    let x = unit(&mut st, 1, "TC-R01");
    activate(&mut st, a);
    choose(&mut st, x);
    assert_eq!(purpose(&st), None);
    assert_eq!(power(&st, x), px - 2000);
}

// ---------------------------------------------------------------------------------------------
// "If this Character was played on this turn" (rule 8-3-3: a condition of the effect).

#[test]
fn a_condition_on_the_card_having_been_played_this_turn() {
    let c = ch("TX-E60", r#"[{"trigger": "activate", "conditions": [{"cond": "played-this-turn"}], "actions": [{"block": "draw", "count": 1}]}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    let old = unit(&mut st, 0, "TX-E60");
    st.players[0].zones[CHAR][0].entered = st.turn - 1;
    assert!(!st.legal_choices().contains(&Choice::Activate { card: old, effect: 0 }), "played on an earlier turn");
    let x = hand(&mut st, 0, "TX-E60");
    dons(&mut st, 0, 2);
    play(&mut st, x);
    settle(&mut st);
    assert!(st.legal_choices().contains(&Choice::Activate { card: x, effect: 0 }), "played this turn");
}

// ---------------------------------------------------------------------------------------------
// Looking at a Life card and placing it at the top or bottom (rules 3-10, 1-3-2).

fn look_life_cards() -> Vec<String> {
    vec![act("TX-E70", r#"[{"block": "look-life", "whose": "either"}]"#), act("TX-E72", r#"[{"block": "arrange-life", "to_deck": 1}]"#)]
}

#[test]
fn looking_at_the_top_life_card_of_either_player_shows_it_to_the_looker_only() {
    let g = game(&look_life_cards());
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TX-E70");
    let top = life_top(&mut st, 1, "TC-R04");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::LookBuffer));
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(1), Opt::Mode(2)], "none (up to), yours, your opponent's");
    st.apply(Choice::Mode { index: 2 }).unwrap();
    assert_eq!(purpose(&st), Some(Purpose::BufferPlace));
    assert_eq!(options(&st), vec![Opt::Card(top), Opt::No]);
    // the looker sees the card in the question; its owner does not
    let mine = st.observe(0).view.prompt.expect("asked");
    assert!(mine.options.iter().any(|o| matches!(o, crate::view::OptionView::Card { id: Some(_), .. })));
    assert!(st.observe(1).view.prompt.is_none());
    assert_no_hidden_card_stated(&st, 1);
    say(&mut st, false);
    assert_eq!(st.players[1].zones[LIFE].last().map(|c| c.handle), Some(top), "placed at the bottom");
    // with no Life of one's own only the opponent's may be chosen; choosing none looks at nothing
    let mut st = table_in(&g);
    st.players[0].zones[LIFE].clear();
    let a = unit(&mut st, 0, "TX-E70");
    activate(&mut st, a);
    assert_eq!(options(&st), vec![Opt::Mode(0), Opt::Mode(2)]);
    st.apply(Choice::Mode { index: 0 }).unwrap();
    assert_eq!(purpose(&st), None);
}

#[test]
fn looking_at_all_life_cards_places_one_on_the_deck_and_the_rest_back_in_the_chosen_order() {
    // 3-1-7: the player decides the order of cards placed together; the Life area stays secret to the other player
    let c = act("TX-E71", r#"[{"block": "arrange-life", "to_deck": 1}]"#);
    let g = game(&[c]);
    let mut st = table_in(&g);
    st.players[0].zones[LIFE].clear();
    let l1 = put(&mut st, 0, LIFE, "TC-R01");
    let l2 = put(&mut st, 0, LIFE, "TC-R02");
    let l3 = put(&mut st, 0, LIFE, "TC-R03");
    let a = unit(&mut st, 0, "TX-E71");
    activate(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::BufferToLibrary));
    assert_eq!(card_options(&st), vec![l1, l2, l3]);
    assert_no_hidden_card_stated(&st, 1);
    choose(&mut st, l2);
    assert_eq!(st.players[0].zones[DECK][0].handle, l2, "on top of the deck");
    assert_eq!(purpose(&st), Some(Purpose::BufferOrder));
    choose(&mut st, l3);
    assert_eq!(purpose(&st), None, "the last one needs no question");
    let order: Vec<Handle> = st.players[0].zones[LIFE].iter().map(|c| c.handle).collect();
    assert_eq!(order, vec![l3, l1]);
}

// ---------------------------------------------------------------------------------------------
// every new feature in random games: they finish, replay, save and load, sample, and never show a hidden card

fn feature_cards() -> Vec<String> {
    let mut v = trigger_cards();
    v.extend(feature_cards_more());
    v
}

fn feature_game() -> Arc<Game> {
    let mut files = op_files();
    let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string(), r#"{"id": "TC-E02", "count": 4}"#.to_string()];
    let feats = feature_cards();
    let per = (46 / feats.len().max(1) as u32).clamp(1, 4);
    assert!(feats.len() <= 46, "too many feature cards for one deck");
    for c in feats.iter() {
        let v: serde_json::Value = serde_json::from_str(c).unwrap_or_else(|e| panic!("{e}: {c}"));
        let id = v["id"].as_str().unwrap().to_string();
        entries.push(format!(r#"{{"id": "{id}", "count": {per}}}"#));
        files.push((format!("cards/test/{id}.json"), c.clone()));
    }
    // fill up to exactly 50 cards with red cards of the test pack
    let mut total: u32 = 4 + per * feats.len() as u32;
    for id in ["TC-R04", "TC-R01", "TC-R03", "TC-R02", "TC-R05", "TC-E01", "TC-E03", "TC-R06", "TC-R07", "TC-R08", "TC-R09", "TC-R11", "TC-R12", "TC-S01"] {
        if total >= 50 {
            break;
        }
        let k = (50 - total).min(4);
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
        total += k;
    }
    assert_eq!(total, 50, "the feature deck needs 50 cards");
    files.push(("decks/w2e-red.json".to_string(), format!(r#"{{"id": "w2e-red", "name": "Wave 2 E", "format": "cr-1.2.1", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn random_games_with_the_new_features_finish_replay_save_sample_and_hide_what_they_must() {
    let g = feature_game();
    let _ = crate::cov::take();
    let mut finished = 0;
    for seed in 0..16u64 {
        let decks = if seed % 2 == 0 { ["w2e-red", "w2e-red"] } else { ["test-green", "w2e-red"] };
        let mut st = State::new(g.clone(), seed, &decks).unwrap_or_else(|e| panic!("{e}"));
        let mut rng = crate::Rng::new(seed * 71 + 5);
        for step in 0..20000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            for viewer in 0..2 {
                assert_no_hidden_card_stated(&st, viewer);
            }
            let interesting = st.stack.iter().any(|t| matches!(t, Task::Damage { .. })) || interesting_more(&st);
            if step % 5 == 0 || interesting {
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}\nprompt {:?}\nstack {:?}", st.prompt, st.stack));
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
    assert_eq!(finished, 16);
    let hits = crate::cov::take();
    for m in feature_marks() {
        assert!(hits.get(m).copied().unwrap_or(0) > 0, "{m} never ran: {hits:?}");
    }
}

/// Cards of the later features of this group (added as they are built).
fn feature_cards_more() -> Vec<String> {
    let mut v = Vec::new();
    v.extend(delayed_cards().into_iter().filter(|c| !c.contains("TX-E13") && !c.contains("TX-E16")));
    v.extend(replacement_cards().into_iter().filter(|c| c.contains("TX-E20") || c.contains("TX-E21") || c.contains("TX-E23")));
    v.extend(negate_cards().into_iter().filter(|c| c.contains("TX-E30") || c.contains("TX-E31")));
    v.extend(several_cards());
    v.extend(look_life_cards());
    v
}

/// A position worth a save and a sample at every step.
fn interesting_more(st: &State) -> bool {
    st.players.iter().any(|p| !p.delayed.is_empty()) || st.stack.iter().any(|t| matches!(t, Task::Replace { .. })) || !st.picked.is_empty()
}

/// Coverage marks every feature must hit in the random games.
fn feature_marks() -> Vec<&'static str> {
    vec!["damage-one-at-a-time", "delayed-kept", "delayed-ran", "delayed-order-asked", "replacement-asked", "replacement-applied", "replacement-declined", "negated-on-ko", "negated-continuous", "remove-that-card", "look-life", "arrange-life"]
}
