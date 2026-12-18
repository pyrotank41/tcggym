//! Rule 8-2 (invalid effects): a card whose effects are negated offers and resolves none of them, including a triggered effect
//! that was queued before the negation and had not started yet. Original test cards shaped like the ones seen in play
//! (a defender's [On Your Opponent's Attack] trash-a-card pump, a [When Attacking]/[On Your Opponent's Attack] shrink, a leader-
//! watching [On Your Opponent's Attack]-like pump, and an attacker whose [When Attacking] negates a Character). Rule numbers
//! refer to Comprehensive Rules 1.2.1.

use crate::catalog::Game;
use crate::state::*;
use crate::tests_m7::*;
use std::sync::Arc;

const HAND: usize = 1;
const TRASH: usize = 2;
const LEADER: usize = 4;

/// [When Attacking] negate the effect of up to 1 of your opponent's Characters during this turn.
const ALVIDA: &str = r#"{"id": "NG-Alvida", "name": "Test Alvida", "kind": "character", "stats": {"cost": 9, "power": 7000, "counter": 1000}, "colors": ["red"], "traits": ["Crew"], "text": "test",
    "effects": [{"trigger": "on-attack", "actions": [{"block": "grant-flag", "flag": "effects-negated", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": 1}}]}]}"#;

/// [On Your Opponent's Attack] [Once Per Turn] You may trash 1 card from your hand: your Leader or 1 Character gets +1000 power
/// during this battle.
const LINLIN: &str = r#"{"id": "NG-Linlin", "name": "Test Linlin", "kind": "character", "stats": {"cost": 5, "power": 7000, "counter": 0}, "colors": ["red"], "traits": ["Crew"], "text": "test",
    "effects": [{"trigger": "on-opponent-attack", "once_per_turn": "card", "cost": {"discard": {"count": 1}}, "actions": [
        {"block": "bonus", "stat": "power", "amount": 1000, "duration": "until-end-of-battle", "target": "chosen", "chooser": "self", "filter": {"side": "self", "zones": ["character", "leader"]}, "pick": {"min": 0, "max": 1}}]}]}"#;

/// [Rush]; [When Attacking]/[On Your Opponent's Attack] [Once Per Turn] You may trash 1 Rocks Pirates card from your hand:
/// give up to 1 of your opponent's Characters -3000 power during this turn.
const SHIKI: &str = r#"{"id": "NG-Shiki", "name": "Test Shiki", "kind": "character", "stats": {"cost": 7, "power": 9000, "counter": 0}, "colors": ["red"], "traits": ["Crew"], "flags": ["rush-character"], "text": "test",
    "effects": [
        {"trigger": "on-attack", "once_per_turn": "card", "cost": {"discard": {"count": 1, "filter": {"trait_contains": ["Rocks Pirates"]}}}, "actions": [
            {"block": "bonus", "stat": "power", "amount": -3000, "target": "chosen", "chooser": "self", "filter": {"side": "opponent", "zone": "character"}, "pick": {"min": 0, "max": 1}}]},
        {"trigger": "on-opponent-attack", "once_per_turn": "card", "cost": {"discard": {"count": 1, "filter": {"trait_contains": ["Rocks Pirates"]}}}, "actions": [
            {"block": "bonus", "stat": "power", "amount": -3000, "target": "chosen", "chooser": "self", "filter": {"side": "opponent", "zone": "character"}, "pick": {"min": 0, "max": 1}}]}]}"#;

/// While your Leader is a Rocks Pirates card and is attacked: trash 1 card from your hand to give the Leader +3000 power during this
/// battle (the [On Your Opponent's Attack] shape of Newgate: it reacts to an attack on the Leader).
const NEWGATE: &str = r#"{"id": "NG-Newgate", "name": "Test Newgate", "kind": "character", "stats": {"cost": 6, "power": 8000, "counter": 0}, "colors": ["red"], "traits": ["Crew"], "text": "test",
    "effects": [{"trigger": "on-attacked", "once_per_turn": "card", "when": {"kind": "leader", "side": "self", "trait_contains": ["Rocks Pirates"]}, "cost": {"discard": {"count": 1}}, "actions": [
        {"block": "bonus", "stat": "power", "amount": 3000, "duration": "until-end-of-battle", "target": "chosen", "chooser": "self", "filter": {"side": "self", "zone": "leader"}, "pick": {"min": 0, "max": 1}}]}]}"#;

/// A Leader with the trait Newgate watches for.
const ROCKS_LEADER: &str = r#"{"id": "NG-Leader", "name": "Test Rocks Leader", "kind": "leader", "stats": {"life": 5, "power": 5000}, "colors": ["red"], "traits": ["Rocks Pirates"], "text": "test"}"#;

/// A card with the trait Shiki asks for.
const ROCKS_CARD: &str = r#"{"id": "NG-Rocks", "name": "Test Rocks Card", "kind": "character", "stats": {"cost": 2, "power": 3000, "counter": 1000}, "colors": ["red"], "traits": ["Rocks Pirates"], "text": "test"}"#;

/// [When Attacking] your opponent's [On Your Opponent's Attack] effects are negated for a while (a rule on the player, not on a card).
const HUSH: &str = r#"{"id": "NG-Hush", "name": "Test Hush", "kind": "character", "stats": {"cost": 1, "power": 6000, "counter": 0}, "colors": ["red"], "traits": [], "text": "test",
    "effects": [{"trigger": "on-attack", "actions": [{"block": "player-rule", "rule": "negate-triggers", "triggers": ["on-opponent-attack"], "who": "opponent", "duration": "end-of-opponent-next-turn"}]}]}"#;

/// [Blocker] 4000, no other effect.
const BLOCKER: &str = r#"{"id": "NG-Blocker", "name": "Test Blocker", "kind": "character", "stats": {"cost": 3, "power": 4000, "counter": 1000}, "colors": ["red"], "traits": [], "flags": ["blocker"], "text": "test"}"#;

fn game() -> Arc<Game> {
    with_cards(&[ALVIDA, LINLIN, SHIKI, NEWGATE, ROCKS_LEADER, ROCKS_CARD, HUSH, BLOCKER])
}

fn rocks_leader(st: &mut State, seat: usize) {
    st.players[seat].zones[LEADER].clear();
    put(st, seat, LEADER, "NG-Leader");
}

fn negated(st: &State, h: Handle) -> bool {
    has_flag(st, h, "effects-negated")
}

/// Seat 0's Alvida attacks seat 1's Leader; seat 0 negates `victim` with its [When Attacking]. Returns Alvida.
fn alvida_attacks_and_negates(st: &mut State, victim: Handle) -> Handle {
    let alvida = unit(st, 0, "NG-Alvida");
    let target = leader(st, 1);
    attack_unit(st, alvida, target);
    settle(st);
    // the attacker's own [When Attacking] resolves first (its owner is the turn player)
    assert_eq!(purpose(st), Some(Purpose::Pick), "Alvida asks which Character to negate: {:?}", st.prompt);
    assert_eq!(st.prompt.as_ref().unwrap().player, 0);
    choose(st, victim);
    alvida
}

/// Is any question open that belongs to the card `card` of the trigger-ordering or cost kind?
fn offers_to(st: &State, seat: usize) -> bool {
    st.prompt.as_ref().is_some_and(|p| p.player == seat && matches!(p.purpose, Purpose::PayCost | Purpose::Order))
}

fn effect_waiting_for(st: &State, card: Handle) -> bool {
    st.stack.iter().any(|t| matches!(t, Task::Effect(e) if e.source == card))
}

// ---------------------------------------------------------------------------------------------

#[test]
fn control_an_unnegated_linlin_is_offered_its_ability_and_it_resolves() {
    let g = game();
    let mut st = table_in(&g);
    let linlin = unit(&mut st, 1, "NG-Linlin");
    let card = hand(&mut st, 1, "TC-R01");
    let a = unit(&mut st, 0, "TC-R23");
    let l = leader(&st, 1);
    let l_power = power(&st, l);
    attack_unit(&mut st, a, l);
    settle(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::PayCost), "the defender is asked about the trash-a-card cost");
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    say(&mut st, true);
    choose(&mut st, card);
    assert_eq!(where_is(&st, card), Some((1, TRASH)), "the cost was paid");
    choose(&mut st, linlin);
    assert_eq!(power(&st, linlin), 8000, "+1000 during this battle");
    assert_eq!(power(&st, l), l_power);
}

#[test]
fn a_linlin_negated_before_the_attack_is_declared_offers_nothing() {
    // 8-2-1-1: negated earlier in the turn, a later attack does not queue its [On Your Opponent's Attack] at all.
    let g = game();
    let mut st = table_in(&g);
    let linlin = unit(&mut st, 1, "NG-Linlin");
    let card = hand(&mut st, 1, "TC-R01");
    alvida_attacks_and_negates(&mut st, linlin);
    pass_all(&mut st);
    if purpose(&st) == Some(Purpose::Taken) {
        say(&mut st, false);
    }
    assert!(negated(&st, linlin));
    assert!(st.prompt.is_none(), "{:?}", st.prompt);
    let a = unit(&mut st, 0, "TC-R23");
    let l = leader(&st, 1);
    attack_unit(&mut st, a, l);
    settle(&mut st);
    assert!(!effect_waiting_for(&st, linlin));
    assert!(!offers_to(&st, 1), "{:?}", st.prompt);
    pass_all(&mut st);
    assert_eq!(where_is(&st, card), Some((1, HAND)), "nothing was trashed");
}

#[test]
fn a_linlin_negated_after_its_trigger_was_queued_fizzles_instead_of_resolving() {
    // The bug seen in play (game 8): the attack queues the defender's [On Your Opponent's Attack] and the attacker's [When Attacking];
    // the attacker's resolves first and negates the defender, whose queued effect then must do nothing (8-2-1-1).
    let g = game();
    let mut st = table_in(&g);
    let linlin = unit(&mut st, 1, "NG-Linlin");
    let card = hand(&mut st, 1, "TC-R01");
    let l = leader(&st, 1);
    let l_power = power(&st, l);
    let alvida = unit(&mut st, 0, "NG-Alvida");
    attack_unit(&mut st, alvida, l);
    // both effects are queued; Linlin's waits below Alvida's
    assert!(effect_waiting_for(&st, linlin), "the defender's trigger is on the stack before the negation");
    settle(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::Pick));
    choose(&mut st, linlin);
    assert!(negated(&st, linlin));
    assert!(!offers_to(&st, 1), "the queued effect is not offered: {:?}", st.prompt);
    assert!(!effect_waiting_for(&st, linlin), "it fizzled");
    assert_eq!(purpose(&st), Some(Purpose::Respond), "the battle goes on to the block/counter step");
    assert_eq!(where_is(&st, card), Some((1, HAND)), "nothing was trashed for the cost");
    assert_eq!(power(&st, linlin), 7000);
    assert_eq!(power(&st, l), l_power);
    pass_all(&mut st);
    assert_eq!(where_is(&st, card), Some((1, HAND)));
    assert_eq!(power(&st, linlin), 7000, "no +1000 after the battle step either");
}

#[test]
fn a_negated_linlin_that_is_the_battle_target_stays_at_its_printed_power() {
    // The game 8 outcome: Linlin 7000 attacked by a 7000 Alvida. Un-negated, the +1000 would win the battle; negated, it must not.
    let g = game();
    let mut st = table_in(&g);
    let linlin = unit(&mut st, 1, "NG-Linlin");
    st.players[1].zones[5][0].rested = true; // only a rested Character can be attacked
    let card = hand(&mut st, 1, "TC-R01");
    let alvida = unit(&mut st, 0, "NG-Alvida");
    attack_unit(&mut st, alvida, linlin);
    settle(&mut st);
    choose(&mut st, linlin);
    assert!(negated(&st, linlin));
    assert!(!offers_to(&st, 1));
    pass_all(&mut st);
    assert_eq!(where_is(&st, linlin), Some((1, TRASH)), "7000 vs 7000: the attacker wins ties, and Linlin got no +1000");
    assert_eq!(where_is(&st, card), Some((1, HAND)));
}

#[test]
fn a_shiki_negated_after_its_trigger_was_queued_is_not_offered_and_does_not_resolve() {
    // Game 5: Shiki and Linlin both wait for the attack; the order question must not list the negated Shiki.
    let g = game();
    let mut st = table_in(&g);
    let shiki = unit(&mut st, 1, "NG-Shiki");
    let linlin = unit(&mut st, 1, "NG-Linlin");
    let linlin2 = unit(&mut st, 1, "NG-Linlin");
    let rocks = hand(&mut st, 1, "NG-Rocks");
    let victim = unit(&mut st, 0, "TC-R02");
    let v_power = power(&st, victim);
    alvida_attacks_and_negates(&mut st, shiki);
    assert!(negated(&st, shiki));
    // the two Linlin copies still ask to be ordered; Shiki is not among the options
    assert_eq!(purpose(&st), Some(Purpose::Order), "{:?}", st.prompt);
    let listed = options(&st);
    assert!(listed.iter().all(|o| !matches!(o, Opt::Trigger { card, .. } if *card == shiki)), "negated Shiki offered: {listed:?}");
    assert!(listed.iter().any(|o| matches!(o, Opt::Trigger { card, .. } if *card == linlin)));
    assert!(listed.iter().any(|o| matches!(o, Opt::Trigger { card, .. } if *card == linlin2)));
    // answer everything that is left: decline each Linlin; Shiki's -3000 never lands
    for _ in 0..8 {
        match purpose(&st) {
            Some(Purpose::Order) => {
                let c = options(&st)[0].choice();
                st.apply(c).unwrap();
            }
            Some(Purpose::PayCost) => {
                assert!(!effect_waiting_for(&st, shiki));
                say(&mut st, false);
            }
            _ => break,
        }
    }
    assert!(!effect_waiting_for(&st, shiki));
    assert_eq!(where_is(&st, rocks), Some((1, HAND)), "no Rocks Pirates card was trashed for Shiki");
    assert_eq!(power(&st, victim), v_power, "no -3000");
}

#[test]
fn control_an_unnegated_shiki_is_offered_its_ability() {
    let g = game();
    let mut st = table_in(&g);
    let shiki = unit(&mut st, 1, "NG-Shiki");
    let rocks = hand(&mut st, 1, "NG-Rocks");
    let a = unit(&mut st, 0, "TC-R23");
    let l = leader(&st, 1);
    attack_unit(&mut st, a, l);
    settle(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::PayCost));
    say(&mut st, true);
    choose(&mut st, rocks);
    assert_eq!(where_is(&st, rocks), Some((1, TRASH)));
    choose(&mut st, a);
    assert_eq!(power(&st, a), 6000 - 3000);
    let _ = shiki;
}

#[test]
fn a_newgate_negated_after_the_attack_on_the_leader_was_declared_does_nothing() {
    // The leader-watching reaction (on-attacked with a `when` on the Leader) is queued at the declaration like any other.
    let g = game();
    // control
    let mut st = table_in(&g);
    rocks_leader(&mut st, 1);
    let newgate = unit(&mut st, 1, "NG-Newgate");
    let card = hand(&mut st, 1, "TC-R01");
    let a = unit(&mut st, 0, "TC-R23");
    let l = leader(&st, 1);
    attack_unit(&mut st, a, l);
    settle(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::PayCost), "control: Newgate is offered its trash cost");
    say(&mut st, true);
    choose(&mut st, card);
    choose(&mut st, l);
    assert_eq!(power(&st, l), 5000 + 3000);
    // negated by the attacker's [When Attacking]
    let mut st = table_in(&g);
    rocks_leader(&mut st, 1);
    let newgate = unit(&mut st, 1, "NG-Newgate");
    let card = hand(&mut st, 1, "TC-R01");
    let l = leader(&st, 1);
    let alvida = unit(&mut st, 0, "NG-Alvida");
    attack_unit(&mut st, alvida, l);
    assert!(effect_waiting_for(&st, newgate), "queued before the negation");
    settle(&mut st);
    choose(&mut st, newgate);
    assert!(negated(&st, newgate));
    assert!(!offers_to(&st, 1), "{:?}", st.prompt);
    assert!(!effect_waiting_for(&st, newgate));
    pass_all(&mut st);
    assert_eq!(where_is(&st, card), Some((1, HAND)));
    assert_eq!(power(&st, l), 5000, "no +3000");
    let _ = alvida;
}

#[test]
fn a_negated_blocker_cannot_block_and_a_control_blocker_can() {
    // 8-2-1-1 with keyword effects included: the printed [Blocker] is invalid while negated (the engine already reads flags that way;
    // this checks that the block step really stops offering it).
    let g = game();
    let mut st = table_in(&g);
    let b = unit(&mut st, 1, "NG-Blocker");
    let a = unit(&mut st, 0, "TC-R23");
    let l = leader(&st, 1);
    attack_unit(&mut st, a, l);
    assert!(options(&st).contains(&Opt::Redirect(b)), "control: an unnegated [Blocker] is offered");
    let mut st = table_in(&g);
    let b = unit(&mut st, 1, "NG-Blocker");
    let alvida = unit(&mut st, 0, "NG-Alvida");
    let l = leader(&st, 1);
    attack_unit(&mut st, alvida, l);
    settle(&mut st);
    choose(&mut st, b);
    assert!(negated(&st, b));
    assert!(!has_flag(&st, b, "blocker"));
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    assert!(!options(&st).iter().any(|o| matches!(o, Opt::Redirect(h) if *h == b)), "a negated [Blocker] is not offered: {:?}", options(&st));
}

#[test]
fn negation_lasts_only_for_the_turn_and_the_ability_is_back_next_turn() {
    // 6-6-1-3-style duration: "during this turn" ends with the turn; on seat 0's next turn Linlin is offered again.
    let g = game();
    let mut st = table_in(&g);
    let linlin = unit(&mut st, 1, "NG-Linlin");
    let card = hand(&mut st, 1, "TC-R01");
    let alvida = alvida_attacks_and_negates(&mut st, linlin);
    assert!(negated(&st, linlin));
    pass_all(&mut st);
    if purpose(&st) == Some(Purpose::Taken) {
        say(&mut st, false);
    }
    // seat 0's turn goes on and ends; seat 1 plays its turn; seat 0 is back
    let mut guard = 0;
    while !(st.active == 0 && st.turn > 5 && st.prompt.is_none() && st.phase_name() == "main") {
        if let Some(p) = st.prompt.as_ref() {
            panic!("a question is open while passing turns: {p:?}");
        }
        assert!(!negated(&st, linlin) || st.active == 0 && st.turn == 5, "the negation must be gone once the turn is over");
        end_phase(&mut st);
        guard += 1;
        assert!(guard < 80, "never came back to seat 0's main phase");
    }
    assert!(!negated(&st, linlin), "negation ended with the turn");
    // seat 1 still has the hand card (turn draws aside) and attacks are answered again
    let hand_before = n(&st, 1, HAND);
    assert!(where_is(&st, card).is_some());
    let l = leader(&st, 1);
    let l_power = power(&st, l);
    // Alvida may be rested/readied; use a fresh attacker
    let a = unit(&mut st, 0, "TC-R23");
    attack_unit(&mut st, a, l);
    settle(&mut st);
    assert_eq!(purpose(&st), Some(Purpose::PayCost), "the un-negated Linlin is offered again on the next attack");
    assert_eq!(st.prompt.as_ref().unwrap().player, 1);
    say(&mut st, false);
    assert_eq!(n(&st, 1, HAND), hand_before);
    assert_eq!(power(&st, l), l_power);
    let _ = alvida;
}

#[test]
fn a_rule_that_negates_a_trigger_while_it_waits_also_stops_it() {
    // Negation by a rule on the player ("your opponent's [On Your Opponent's Attack] effects are negated") that resolves between the
    // declaration and the defender's effect is the same case with another cause: the queued effect does nothing.
    let g = game();
    let mut st = table_in(&g);
    let linlin = unit(&mut st, 1, "NG-Linlin");
    let card = hand(&mut st, 1, "TC-R01");
    let hush = unit(&mut st, 0, "NG-Hush");
    let l = leader(&st, 1);
    attack_unit(&mut st, hush, l);
    settle(&mut st);
    assert!(!offers_to(&st, 1), "{:?}", st.prompt);
    assert!(!effect_waiting_for(&st, linlin));
    assert_eq!(purpose(&st), Some(Purpose::Respond));
    pass_all(&mut st);
    assert_eq!(where_is(&st, card), Some((1, HAND)));
}
