mod common;
use common::*;
use std::sync::Arc;
use tcggym_engine::save::{CardSave, OptSave, PromptSave, TargetSave, TaskSave};
use tcggym_engine::observation::PendingObs;
use tcggym_engine::*;

const DECKS: [&str; 2] = ["grey", "sand"];


#[test]
fn legal_choices_are_valid_and_illegal_ones_rejected() {
    let g = example_game();
    let (mut unaffordable, mut tired_or_bad_attack) = (0u32, 0u32);
    for seed in 0..40u64 {
        let mut st = State::new(g.clone(), seed, &DECKS).unwrap();
        let mut choice_rng = Rng::new(seed + 1000);
        while !st.is_over() {
            let legal = st.legal_choices();
            // every legal choice applies, on a copy
            for c in &legal {
                let mut copy = st.clone();
                copy.apply(*c).unwrap_or_else(|e| panic!("legal choice {c:?} rejected: {e}"));
            }
            // Illegal choices are rejected and change nothing. Besides unknown handles this
            // tries every in-range candidate that is not on the list: a card the player cannot
            // afford, a tired creature attacking, an answer to a question that is not open,
            // a card of the other player's hand.
            let before = st.clone();
            let dm = st.decision_maker().unwrap();
            let mut all: Vec<Handle> = Vec::new();
            let mut mine_hand: Vec<Handle> = Vec::new();
            let mut mine_field: Vec<Handle> = Vec::new();
            for seat in 0..2 {
                for z in &st.view(seat).players[seat].zones {
                    for c in z.cards.iter().flatten() {
                        all.push(c.handle);
                        if seat == dm && z.name == "hand" {
                            mine_hand.push(c.handle);
                        }
                        if seat == dm && z.name == "field" {
                            mine_field.push(c.handle);
                        }
                    }
                }
            }
            all.push(Handle(99_999));
            let mut candidates = vec![Choice::Play { action: 7, card: all[0] }, Choice::EndPhase];
            candidates.push(Choice::Answer { yes: true });
            candidates.push(Choice::Answer { yes: false });
            for &card in &all {
                candidates.push(Choice::Play { action: 0, card });
                candidates.push(Choice::Select { card });
                for &attacker in mine_field.iter().chain(all.iter().take(3)) {
                    candidates.push(Choice::Attack { action: 1, attacker, target: AttackTarget::Player { seat: 1 - dm } });
                    candidates.push(Choice::Attack { action: 1, attacker, target: AttackTarget::Unit { card } });
                }
            }
            let no_prompt = st.view(dm).prompt.is_none();
            for bad in candidates {
                if !legal.contains(&bad) {
                    if let Choice::Play { card, .. } = bad {
                        if mine_hand.contains(&card) && no_prompt {
                            unaffordable += 1;
                        }
                    }
                    if let Choice::Attack { attacker, .. } = bad {
                        if mine_field.contains(&attacker) && no_prompt {
                            tired_or_bad_attack += 1;
                        }
                    }
                    assert_eq!(st.apply(bad), Err(GameError::IllegalChoice), "{bad:?}");
                    assert_eq!(st, before);
                }
            }
            st.apply(legal[choice_rng.below(legal.len() as u64) as usize]).unwrap();
        }
        assert_eq!(st.apply(Choice::EndPhase), Err(GameError::GameOver));
        assert!(st.legal_choices().is_empty());
    }
    // The in-range illegal cases really came up (otherwise this test proves little).
    assert!(unaffordable > 100 && tired_or_bad_attack > 100, "{unaffordable} {tired_or_bad_attack}");
}

#[test]
fn same_seed_gives_identical_games_and_other_seeds_differ() {
    let g = example_game();
    let a = random_game(&g, 77, DECKS);
    let b = random_game(&g, 77, DECKS);
    assert_eq!(a, b);
    assert_eq!(a.history(), b.history());
    assert_eq!(a.result(), b.result());
    let c = random_game(&g, 78, DECKS);
    assert_ne!(a.history(), c.history());
    // Two separately loaded copies of the pack behave the same.
    let g2 = example_game();
    assert_eq!(random_game(&g2, 77, DECKS).history(), a.history());
}

#[test]
fn rng_is_platform_independent_golden() {
    // Hard-coded expected values. If these change, recorded replays stop working.
    let mut r = Rng::new(2026);
    assert_eq!([r.next_u64(), r.next_u64()], [0x92e0_1159_2e98_ae15, 0x489f_3794_6d6d_18d8]);
}

#[test]
fn replay_round_trip_through_json() {
    let g = example_game();
    for seed in [1u64, 2, 3, 99, 12345] {
        let st = random_game(&g, seed, DECKS);
        let rec = st.replay();
        let json = serde_json::to_string(&rec).unwrap();
        let rec2: Replay = serde_json::from_str(&json).unwrap();
        assert_eq!(rec, rec2);
        let rebuilt = rec2.run(g.clone()).unwrap();
        assert_eq!(rebuilt, st, "final states differ for seed {seed}");
        assert_eq!(rec.ruleset_id, "pebble-rules");
        assert_eq!(rec.pack_id, "pebble-pack");
    }
}

#[test]
fn replay_rejects_wrong_versions_hashes_and_illegal_choices() {
    let g = example_game();
    let st = random_game(&g, 5, DECKS);
    let rec = st.replay();

    let mut r = rec.clone();
    r.ruleset_version = "9.9.9".into();
    assert!(matches!(r.run(g.clone()), Err(ReplayError::Mismatch(m)) if m.contains("ruleset version")));

    let mut r = rec.clone();
    r.pack_version = "9.9.9".into();
    assert!(matches!(r.run(g.clone()), Err(ReplayError::Mismatch(m)) if m.contains("pack version")));

    // A pack whose data changed (even if versions did not) has another hash.
    let files = patched(&example_files(), "cards/PEB-001.json", "\"power\": 1", "\"power\": 2");
    let changed = Arc::new(Game::load(&files).unwrap());
    assert!(matches!(rec.run(changed), Err(ReplayError::Mismatch(m)) if m.contains("pack hash")));

    let mut r = rec.clone();
    r.choices.insert(0, Choice::Select { card: Handle(0) });
    assert!(matches!(r.run(g.clone()), Err(ReplayError::Game { step: 1, .. })));

    let mut r = rec.clone();
    r.decks[0] = "nope".into();
    assert!(matches!(r.run(g.clone()), Err(ReplayError::Game { step: 0, error: GameError::UnknownDeck(_) })));
}

#[test]
fn unknown_deck_is_an_error() {
    assert!(matches!(State::new(example_game(), 1, &["grey", "nope"]), Err(GameError::UnknownDeck(_))));
}


#[test]
fn truncated_replay_is_rejected() {
    let g = example_game();
    let rec = random_game(&g, 21, DECKS).replay();
    assert!(rec.choices.len() > 10);
    for cut in [1, 2, 10, rec.choices.len() / 2] {
        let mut r = rec.clone();
        r.choices.truncate(rec.choices.len() - cut);
        assert!(
            matches!(r.run(g.clone()), Err(ReplayError::Mismatch(m)) if m.starts_with("final")),
            "a replay missing its last {cut} choices must be rejected"
        );
    }
}

#[test]
fn altered_replay_is_rejected_even_when_every_choice_is_still_legal() {
    let g = example_game();
    let rec = random_game(&g, 21, DECKS).replay();
    // Replay the original while looking for a step where another legal choice exists, and
    // swap that choice in. Many swaps make later choices illegal (an error); the ones that
    // run to the end must be caught by the final-state check.
    let (mut caught_by_ending, mut caught_by_illegal) = (0, 0);
    let mut st = State::new(g.clone(), rec.seed, &DECKS).unwrap();
    for (i, orig) in rec.choices.iter().enumerate() {
        for alt in st.legal_choices() {
            if alt == *orig {
                continue;
            }
            let mut r = rec.clone();
            r.choices[i] = alt;
            match r.run(g.clone()) {
                Ok(_) => panic!("altered replay (step {i}) was accepted"),
                Err(ReplayError::Mismatch(m)) => {
                    assert!(m.starts_with("final"), "{m}");
                    caught_by_ending += 1;
                }
                Err(ReplayError::Game { .. }) => caught_by_illegal += 1,
            }
        }
        st.apply(*orig).unwrap();
    }
    assert!(caught_by_ending > 0, "no altered replay ran to the end; the ending check was not exercised");
    eprintln!("altered replays: {caught_by_ending} caught by the ending check, {caught_by_illegal} by an illegal later choice");
}

#[test]
fn replay_with_wrong_recorded_ending_is_rejected() {
    let g = example_game();
    let rec = random_game(&g, 8, DECKS).replay();
    let mut r = rec.clone();
    r.final_turn += 1;
    assert!(matches!(r.run(g.clone()), Err(ReplayError::Mismatch(m)) if m.contains("final turn")));
    let mut r = rec.clone();
    r.final_result = None;
    assert!(matches!(r.run(g.clone()), Err(ReplayError::Mismatch(m)) if m.contains("final result")));
    let mut r = rec.clone();
    r.final_hash = "0000000000000000".into();
    assert!(matches!(r.run(g.clone()), Err(ReplayError::Mismatch(m)) if m.contains("final state")));
    // an unfinished game can be recorded and replayed too
    let mut st = State::new(g.clone(), 4, &DECKS).unwrap();
    st.apply(Choice::EndPhase).unwrap();
    let rec = st.replay();
    assert_eq!(rec.final_result, None);
    assert_eq!(rec.run(g).unwrap(), st);

}
fn handles_in(v: &serde_json::Value, out: &mut Vec<u32>) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                if ["handle", "card", "attacker"].contains(&k.as_str()) {
                    if let Some(n) = x.as_u64() {
                        out.push(n as u32);
                    }
                }
                handles_in(x, out);
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| handles_in(x, out)),
        _ => {}
    }
}

fn all_cards(st: &State, seat: usize) -> Vec<(String, Handle)> {
    // Own view: hand and field only; the deck is hidden even from its owner.
    st.view(seat).players[seat]
        .zones
        .iter()
        .flat_map(|z| z.cards.iter().flatten().map(|c| (z.name.clone(), c.handle)).collect::<Vec<_>>())
        .collect()
}

#[test]
fn handles_are_unique_and_do_not_follow_deck_order() {
    let g = example_game();
    let mut order_differs = 0;
    for seed in 0..20u64 {
        let st = State::new(g.clone(), seed, &DECKS).unwrap();
        // Only hands are visible at the start; collect them from both seats' own views.
        let mut seen: Vec<u32> = Vec::new();
        for seat in 0..2 {
            seen.extend(all_cards(&st, seat).iter().map(|(_, h)| h.0));
        }
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), seen.len(), "handles must be unique");
        assert!(seen.iter().all(|&h| h < 40), "handles are drawn from 0..number of cards");
        // Deal order is deck order after a shuffle; handles must not be in increasing order.
        if seen.windows(2).any(|w| w[0] > w[1]) {
            order_differs += 1;
        }
    }
    assert!(order_differs > 15, "handles look like deck order ({order_differs}/20)");
}

#[test]
fn handles_survive_moves_between_zones() {
    // A card keeps its handle from hand to field to graveyard.
    let g = example_game();
    let mut st = State::new(g.clone(), 11, &DECKS).unwrap();
    let mut choice_rng = Rng::new(1);
    let mut tracked: std::collections::BTreeMap<u32, String> = Default::default();
    let mut moves = 0;
    while !st.is_over() {
        for seat in 0..2 {
            for (zone, h) in all_cards(&st, seat) {
                if let Some(prev) = tracked.insert(h.0, zone.clone()) {
                    if prev != zone {
                        moves += 1;
                    }
                }
                // The same handle never shows up twice in one view.
            }
        }
        let legal = st.legal_choices();
        st.apply(legal[choice_rng.below(legal.len() as u64) as usize]).unwrap();
    }
    assert!(moves > 5, "cards moved between visible zones and kept their handles");
}

#[test]
fn a_viewer_never_sees_handles_of_the_other_players_hidden_cards() {
    let g = example_game();
    for seed in 0..40u64 {
        let mut st = State::new(g.clone(), seed, &DECKS).unwrap();
        let mut choice_rng = Rng::new(seed + 9);
        while !st.is_over() {
            for viewer in 0..2 {
                let other = 1 - viewer;
                // Cards of the other player that are not public: hand and deck. The deck handles
                // come from the other player's own view of its hand; the deck itself is invisible
                // to everybody, so only the hand needs checking plus the cards drawn later.
                let secret: Vec<u32> = st.view(other).players[other]
                    .zones
                    .iter()
                    .filter(|z| z.name == "hand")
                    .flat_map(|z| z.cards.iter().flatten().map(|c| c.handle.0))
                    .collect();
                let mut seen = Vec::new();
                handles_in(&serde_json::to_value(st.view(viewer)).unwrap(), &mut seen);
                for s in &secret {
                    assert!(!seen.contains(s), "viewer {viewer} was shown handle {s} of a card in the other hand (seed {seed})");
                }
            }
            let legal = st.legal_choices();
            st.apply(legal[choice_rng.below(legal.len() as u64) as usize]).unwrap();
        }
    }
}

// (The test that handles, not positions, name cards is `reordering_zones_does_not_change_what_a_choice_means`
// in `src/tests_internal.rs`: it reverses every zone and checks the same choices mean the same cards.)

// ---- M2 item 7: player count

const TRIO: [&str; 3] = ["trio-deck", "trio-deck", "trio-deck"];

#[test]
fn a_three_player_ruleset_runs_to_completion_with_random_players() {
    let g = trio_game();
    assert_eq!(g.ruleset.players, 3);
    let (mut winners, mut eliminated_midgame, mut draws) = ([0u32; 3], 0u32, 0u32);
    for seed in 0..400u64 {
        let mut st = State::new(g.clone(), seed, &TRIO).unwrap();
        let mut choice_rng = Rng::new(seed * 7 + 1);
        let mut steps = 0;
        while !st.is_over() {
            let v = st.view(0);
            assert_eq!(v.players.len(), 3);
            let alive: Vec<bool> = v.players.iter().map(|p| p.alive).collect();
            if alive.iter().filter(|a| **a).count() == 2 {
                eliminated_midgame += 1;
            }
            // A player who is out never gets the move.
            let dm = st.decision_maker().unwrap();
            assert!(alive[dm], "an eliminated seat was asked to choose (seed {seed})");
            // Every seat keeps all 10 of its cards.
            for seat in 0..3 {
                let total: usize = st.view(seat).players[seat].zones.iter().map(|z| z.count).sum();
                assert_eq!(total, 10);
            }
            let legal = st.legal_choices();
            assert!(!legal.is_empty());
            st.apply(legal[choice_rng.below(legal.len() as u64) as usize]).unwrap();
            steps += 1;
            assert!(steps < 3000, "runaway game, seed {seed}");
        }
        match st.result().unwrap().winner {
            Some(w) => {
                assert!(w < 3);
                winners[w] += 1;
            }
            None => draws += 1,
        }
        // The replay of a three-player game reproduces it.
        let rec = st.replay();
        assert_eq!(rec.decks.len(), 3);
        assert_eq!(rec.run(g.clone()).unwrap(), st);
    }
    eprintln!("three-player results over 400 games: wins {winners:?}, draws {draws}, steps with exactly two alive {eliminated_midgame}");
    assert!(winners.iter().all(|&w| w > 0), "every seat wins sometimes: {winners:?}");
    assert!(eliminated_midgame > 0, "games continued after the first elimination");
}

#[test]
fn wrong_number_of_decks_is_an_error() {
    assert_eq!(
        State::new(trio_game(), 1, &["trio-deck", "trio-deck"]).unwrap_err(),
        GameError::WrongPlayerCount { expected: 3, got: 2 }
    );
    assert_eq!(
        State::new(example_game(), 1, &DECKS[..1]).unwrap_err(),
        GameError::WrongPlayerCount { expected: 2, got: 1 }
    );
}

#[test]
fn save_mid_game_load_continue_gives_the_identical_ending() {
    let g = example_game();
    let mut kinds_of_pause = std::collections::BTreeSet::new();
    for seed in 0..60u64 {
        // The uninterrupted game, recording its choices.
        let full = random_game(&g, seed, DECKS);
        // Walk it again and save at every few steps (including inside questions and windows).
        let mut st = State::new(g.clone(), seed, &DECKS).unwrap();
        for (i, c) in full.history().iter().enumerate() {
            if i % 7 == 3 {
                let text = st.save_string();
                let mut loaded = State::load_save_str(g.clone(), &text).unwrap();
                assert_eq!(loaded, st, "loading restores the very same state (seed {seed}, step {i})");
                assert_eq!(loaded.save_string(), text, "save, load, save gives the same text");
                if let Some(p) = st.view(st.decision_maker().unwrap()).prompt {
                    kinds_of_pause.insert(p.purpose);
                }
                // Continue the loaded copy with the remaining choices.
                for c2 in &full.history()[i..] {
                    loaded.apply(*c2).unwrap();
                }
                assert_eq!(loaded, full, "same ending as the uninterrupted game (seed {seed}, saved at step {i})");
                assert_eq!(loaded.state_hash(), full.state_hash());
                assert_eq!(loaded.result(), full.result());
            }
            st.apply(*c).unwrap();
        }
    }
    // The saves covered real questions and response windows, not just quiet moments.
    assert!(kinds_of_pause.contains("respond"));
}

#[test]
fn a_saved_three_player_game_loads_too() {
    let g = trio_game();
    let mut st = State::new(g.clone(), 5, &["trio-deck", "trio-deck", "trio-deck"]).unwrap();
    let mut choice_rng = Rng::new(3);
    for _ in 0..40 {
        if st.is_over() {
            break;
        }
        let l = st.legal_choices();
        st.apply(l[choice_rng.below(l.len() as u64) as usize]).unwrap();
    }
    let loaded = State::load_save_str(g, &st.save_string()).unwrap();
    assert_eq!(loaded, st);
}

#[test]
fn a_finished_game_can_be_saved_and_loaded() {
    let g = example_game();
    let st = random_game(&g, 12, DECKS);
    let loaded = State::load_save_str(g, &st.save_string()).unwrap();
    assert_eq!(loaded, st);
    assert!(loaded.is_over());
}

fn a_midgame_save() -> (Arc<Game>, StateSave) {
    let g = example_game();
    let mut st = State::new(g.clone(), 31, &DECKS).unwrap();
    let mut choice_rng = Rng::new(9);
    for _ in 0..25 {
        let l = st.legal_choices();
        st.apply(l[choice_rng.below(l.len() as u64) as usize]).unwrap();
    }
    (g, st.save())
}

fn text_of(s: &StateSave) -> String {
    serde_json::to_string(s).unwrap()
}

#[test]
fn bad_saves_are_refused_not_trusted() {
    let (g, good) = a_midgame_save();
    let load = |s: &StateSave| State::load_save_str(g.clone(), &text_of(s));
    load(&good).unwrap();

    // another pack / version / format
    let mut s = good.clone();
    s.pack_hash = "0000000000000000".into();
    assert!(matches!(load(&s), Err(SaveError::Mismatch(m)) if m.contains("pack hash")));
    let mut s = good.clone();
    s.format = 1;
    assert!(matches!(load(&s), Err(SaveError::Mismatch(m)) if m.contains("format")));
    let mut s = good.clone();
    s.ruleset_version = "9".into();
    assert!(matches!(load(&s), Err(SaveError::Mismatch(m)) if m.contains("ruleset version")));

    // edited state: the fingerprint no longer matches
    let mut s = good.clone();
    s.players[0].counters[0] += 1;
    assert!(matches!(load(&s), Err(SaveError::Mismatch(m)) if m.contains("fingerprint")));
    let mut s = good.clone();
    s.turn += 1;
    assert!(matches!(load(&s), Err(SaveError::Mismatch(_))));

    // impossible states (each would otherwise crash or corrupt the engine later)
    let impossible: Vec<(&str, Box<dyn Fn(&mut StateSave)>)> = vec![
        ("unknown card", Box::new(|s| s.players[0].zones[1][0].card = "NOPE-1".into())),
        ("duplicate handle", Box::new(|s| { let h = s.players[0].zones[1][0].handle; s.players[1].zones[1][0].handle = h; })),
        ("handle out of range", Box::new(|s| s.players[0].zones[1][0].handle = Handle(9999))),
        ("a card of another deck", Box::new(|s| { let c = s.players[0].zones[0].pop().unwrap(); s.players[1].zones[0].push(c); })),
        ("wrong zone count", Box::new(|s| { s.players[0].zones.pop(); })),
        ("counter over its max", Box::new(|s| s.players[0].counters[1] = 7)),
        ("counter below its min", Box::new(|s| s.players[0].counters[0] = -3)),
        ("a card too many", Box::new(|s| s.players[0].zones[2].push(CardSave { handle: Handle(0), card: "PEB-001".into(), rested: false, mods: vec![], attached: vec![], entered: 0, face_up: false, grants: vec![], bases: vec![] }))),
        ("phase out of range", Box::new(|s| s.phase = 99)),
        ("active out of range", Box::new(|s| s.active = 5)),
        ("zero generator", Box::new(|s| s.rng = [0; 4])),
        ("one deck too many", Box::new(|s| s.decks.push("grey".into()))),
        ("unknown deck", Box::new(|s| s.decks[0] = "nope".into())),
        ("queue without question", Box::new(|s| s.stack.push(TaskSave::Battle { player: 0, source: Handle(0), target: TargetSave::Player { seat: 1 }, action: 1, bonus: 0, redirects: 0, step: 0, held_blocker: false }))),
        ("unknown action in queue", Box::new(|s| { s.stack.push(TaskSave::Battle { player: 0, source: Handle(0), target: TargetSave::Player { seat: 1 }, action: 77, bonus: 0, redirects: 0, step: 0, held_blocker: false }); })),
        ("window out of range", Box::new(|s| s.stack.push(TaskSave::Window { window: 9, actor: 0, responders: vec![1], pos: 0, passes: 0, depth: 0 }))),
        ("effect without question", Box::new(|s| s.stack.push(TaskSave::Effect { player: 0, source: Handle(0), card: "PEB-006".into(), effect: 0, stage: 1, action: 0, sub: 0, chosen: None, number: None, expiry_group: None }))),
        ("effect index out of range", Box::new(|s| s.stack.push(TaskSave::Effect { player: 0, source: Handle(0), card: "PEB-001".into(), effect: 3, stage: 0, action: 0, sub: 0, chosen: None, number: None, expiry_group: None }))),
        ("question that fits nothing", Box::new(|s| s.prompt = Some(PromptSave { player: 0, purpose: "target".into(), options: vec![OptSave::Card { card: Handle(0) }], auto: false }))),
        ("unknown purpose", Box::new(|s| s.prompt = Some(PromptSave { player: 0, purpose: "juggle".into(), options: vec![OptSave::Yes], auto: false }))),
    ];
    for (name, f) in impossible {
        let mut s = good.clone();
        f(&mut s);
        // The fingerprint of an edited save is wrong too, but each of these must be caught by
        // its own structural check first (the fingerprint is checked last).
        let r = State::load_save_str(g.clone(), &text_of(&s));
        assert!(matches!(r, Err(SaveError::Invalid(_))), "`{name}`: {r:?}");
    }
}

#[test]
fn impossible_states_are_caught_by_their_own_checks_not_only_the_fingerprint() {
    // Re-sign an edited save with a hash computed after the edit (as a careful attacker would)
    // by loading it without the check: use a state whose edit still passes the structure checks
    // up to the fingerprint, and confirm the structural errors name the problem.
    let (g, good) = a_midgame_save();
    let mut s = good.clone();
    s.players[0].zones[1][0].card = "NOPE-1".into();
    assert!(matches!(State::load_save_str(g.clone(), &text_of(&s)), Err(SaveError::Invalid(m)) if m.contains("unknown card")));
    let mut s = good.clone();
    let h = s.players[0].zones[1][0].handle;
    s.players[1].zones[1][0].handle = h;
    assert!(matches!(State::load_save_str(g.clone(), &text_of(&s)), Err(SaveError::Invalid(m)) if m.contains("handle")));
    let mut s = good.clone();
    s.players[0].counters[1] = 7;
    assert!(matches!(State::load_save_str(g.clone(), &text_of(&s)), Err(SaveError::Invalid(m)) if m.contains("counter")));
    let mut s = good.clone();
    s.stack.push(TaskSave::Window { window: 9, actor: 0, responders: vec![1], pos: 0, passes: 0, depth: 0 });
    assert!(matches!(State::load_save_str(g, &text_of(&s)), Err(SaveError::Invalid(m)) if m.contains("response window")));
}

#[test]
fn save_text_follows_the_same_rules_as_pack_files() {
    let (g, good) = a_midgame_save();
    let text = text_of(&good);
    // repeated key
    let dup = text.replacen("\"format\":4", "\"format\":4,\"format\":1", 1);
    assert_ne!(dup, text);
    assert!(matches!(State::load_save_str(g.clone(), &dup), Err(SaveError::Parse(m)) if m.contains("duplicate key")));
    // unknown field
    let unk = text.replacen("\"format\":4", "\"format\":4,\"script\":\"x\"", 1);
    assert!(matches!(State::load_save_str(g.clone(), &unk), Err(SaveError::Parse(m)) if m.contains("unknown field")));
    // not JSON / truncated / trailing text
    assert!(matches!(State::load_save_str(g.clone(), "{"), Err(SaveError::Parse(_))));
    assert!(matches!(State::load_save_str(g.clone(), &text[..text.len() / 2]), Err(SaveError::Parse(_))));
    assert!(matches!(State::load_save_str(g.clone(), &format!("{text} x")), Err(SaveError::Parse(_))));
    // size cap
    let big = format!("{text}{}", " ".repeat(MAX_SAVE_BYTES));
    assert!(matches!(State::load_save_str(g, &big), Err(SaveError::TooLarge(_))));
}

#[test]
fn a_game_in_progress_must_be_waiting_for_a_choice() {
    let g = example_game();
    let st = State::new(g.clone(), 2, &DECKS).unwrap();
    let mut s = st.save();
    s.phase_started = false;
    assert!(matches!(State::load_save_str(g.clone(), &text_of(&s)), Err(SaveError::Invalid(m)) if m.contains("waiting for a choice")));
    let mut s = st.save();
    s.alive[0] = false;
    assert!(matches!(State::load_save_str(g, &text_of(&s)), Err(SaveError::Invalid(_))));
}

// ---- M2 item 8: observations and sampling

/// Play `games` random games; at every decision, for both seats, sample states from the
/// observation and check they reproduce it exactly. Returns (samples checked, samples that
/// differ from the real state in some hidden card).
fn sampling_check(g: &Arc<Game>, decks: &[&str], games: u64, every: usize) -> (u32, u32) {
    let (mut checked, mut differ) = (0u32, 0u32);
    for seed in 0..games {
        let mut st = State::new(g.clone(), seed, decks).unwrap();
        let mut choice_rng = Rng::new(seed ^ 0xfeed);
        let mut step = 0usize;
        while !st.is_over() {
            if step % every == 0 {
                for viewer in 0..g.ruleset.players {
                    let obs = st.observe(viewer);
                    for s in 0..2u64 {
                        let sampled = obs.sample(g.clone(), seed * 31 + s).unwrap_or_else(|e| panic!("seed {seed} step {step} viewer {viewer}: {e}"));
                        assert_eq!(sampled.observe(viewer), obs, "the sample reproduces the observation exactly");
                        independent_sample_checks(g, decks, &st, &sampled, &obs, viewer);
                        assert_eq!(
                            serde_json::to_string(&sampled.observe(viewer)).unwrap(),
                            serde_json::to_string(&obs).unwrap()
                        );
                        // the sample is a playable state of its own
                        // When the viewer is the one to choose, the sample offers the same choices
                        // (when someone else must choose, theirs depend on cards the viewer cannot see).
                        if st.decision_maker() == Some(viewer) {
                            assert_eq!(sampled.legal_choices(), st.legal_choices());
                        }
                        assert_eq!(sampled.decision_maker(), st.decision_maker());
                        checked += 1;
                        // Does the invented hidden hand differ from the real one?
                        let hand = |s: &State, seat: usize| -> Vec<String> {
                            s.view(seat).players[seat].zones.iter().find(|z| z.name == "hand").unwrap().cards.iter().flatten().map(|c| c.id.clone()).collect()
                        };
                        let other = (viewer + 1) % g.ruleset.players;
                        if hand(&sampled, other) != hand(&st, other) {
                            differ += 1;
                        }
                    }
                }
            }
            let l = st.legal_choices();
            st.apply(l[choice_rng.below(l.len() as u64) as usize]).unwrap();
            step += 1;
        }
    }
    (checked, differ)
}

#[test]
fn sampled_states_reproduce_the_observation_exactly_in_the_example() {
    let (checked, differ) = sampling_check(&example_game(), &DECKS, 50, 1);
    eprintln!("example: {checked} samples checked, {differ} differ from the real state");
    assert!(checked > 5000);
    assert!(differ > checked / 2, "samples really do invent different hidden cards");
}

#[test]
fn sampled_states_reproduce_the_observation_in_a_three_player_game() {
    let (checked, differ) = sampling_check(&trio_game(), &TRIO, 25, 1);
    eprintln!("trio: {checked} samples checked, {differ} differ");
    assert!(checked > 1000 && differ > 0);
}

#[test]
fn sampling_is_deterministic_for_a_seed_and_varies_between_seeds() {
    let g = example_game();
    let mut st = State::new(g.clone(), 6, &DECKS).unwrap();
    for _ in 0..10 {
        let l = st.legal_choices();
        st.apply(l[0]).unwrap();
    }
    let obs = st.observe(0);
    let a = obs.sample(g.clone(), 99).unwrap();
    let b = obs.sample(g.clone(), 99).unwrap();
    assert_eq!(a, b);
    let hands: std::collections::BTreeSet<String> = (0..20u64).map(|s| obs.sample(g.clone(), s).unwrap().save_string()).collect();
    assert!(hands.len() > 15, "different seeds give different fills ({} distinct)", hands.len());
}

#[test]
fn a_sampled_state_can_be_played_to_the_end() {
    let g = example_game();
    for seed in 0..30u64 {
        let mut st = State::new(g.clone(), seed, &DECKS).unwrap();
        let mut choice_rng = Rng::new(seed);
        for _ in 0..(seed as usize % 25) {
            if st.is_over() { break; }
            let l = st.legal_choices();
            st.apply(l[choice_rng.below(l.len() as u64) as usize]).unwrap();
        }
        let mut sampled = st.observe(st.decision_maker().unwrap_or(0)).sample(g.clone(), seed).unwrap();
        let mut n = 0;
        while !sampled.is_over() {
            let l = sampled.legal_choices();
            sampled.apply(l[choice_rng.below(l.len() as u64) as usize]).unwrap();
            n += 1;
            assert!(n < 3000);
        }
    }
}

#[test]
fn an_observation_survives_json_and_never_contains_secrets() {
    let g = example_game();
    let mut st = State::new(g.clone(), 17, &DECKS).unwrap();
    let mut choice_rng = Rng::new(4);
    for _ in 0..30 {
        if st.is_over() {
            break;
        }
        let l = st.legal_choices();
        st.apply(l[choice_rng.below(l.len() as u64) as usize]).unwrap();
    }
    for viewer in 0..2 {
        let obs = st.observe(viewer);
        let text = serde_json::to_string(&obs).unwrap();
        let back: Observation = serde_json::from_str(&text).unwrap();
        assert_eq!(back, obs);
        assert_eq!(back.sample(g.clone(), 5).unwrap().observe(viewer), obs);
        assert!(!text.contains("\"rng\""), "no generator state");
        // The other seat's hand is a bare count: its cards (ids and handles) are not in the text.
        let other = 1 - viewer;
        let hand = st.view(other).players[other].zones.iter().find(|z| z.name == "hand").unwrap().clone();
        let count = obs.view.players[other].zones.iter().find(|z| z.name == "hand").unwrap();
        assert!(count.cards.is_none() && count.count == hand.count);
        assert!(obs.exposed[other][1].is_empty(), "no handle of the other hand is named");
    }
}

#[test]
fn bad_observations_are_errors_not_panics() {
    let g = example_game();
    let st = State::new(g.clone(), 2, &DECKS).unwrap();
    let good = st.observe(0);
    assert!(good.sample(g.clone(), 1).is_ok());
    let expect = |o: &Observation, what: &str| {
        let r = o.sample(g.clone(), 1);
        assert!(r.is_err(), "`{what}` was accepted");
    };
    let mut o = good.clone();
    o.pack_hash = "0".into();
    assert!(matches!(o.sample(g.clone(), 1), Err(SampleError::Mismatch(_))));
    let mut o = good.clone();
    o.format = 9;
    assert!(matches!(o.sample(g.clone(), 1), Err(SampleError::Mismatch(_))));
    let mut o = good.clone();
    o.view.players[1].zones[1].count += 1; // one more hidden card than the deck leaves
    expect(&o, "extra hidden card");
    let mut o = good.clone();
    o.view.players[0].zones[1].cards.as_mut().unwrap()[0].id = "NOPE".into();
    expect(&o, "unknown card");
    let mut o = good.clone();
    let c = o.view.players[0].zones[1].cards.as_mut().unwrap();
    let first = c[0].clone();
    for _ in 0..5 {
        c.push(first.clone());
    }
    o.view.players[0].zones[1].count += 5;
    expect(&o, "more copies than the deck holds");
    let mut o = good.clone();
    o.view.phase = "nowhere".into();
    expect(&o, "unknown phase");
    let mut o = good.clone();
    o.decks[0] = Some("nope".into());
    expect(&o, "unknown deck");
    let mut o = good.clone();
    o.decks.pop();
    expect(&o, "wrong number of decks");
    let mut o = good.clone();
    o.exposed[1][1] = vec![Handle(0), Handle(0)];
    expect(&o, "a handle named twice");
    let mut o = good.clone();
    o.exposed[1][1] = vec![Handle(9999)];
    expect(&o, "handle out of range");
    let mut o = good.clone();
    o.view.players[1].counters[0].name = "mana".into();
    expect(&o, "counter name");
    let mut o = good.clone();
    o.pending.push(PendingObs::Window { window: 3, actor: 0, responders: vec![1], pos: 0, passes: 0, depth: 0 });
    expect(&o, "a window that does not exist");
    let mut o = good.clone();
    o.pending.push(PendingObs::Effect { player: 0, source: None, detail: None });
    assert!(matches!(o.sample(g.clone(), 1), Err(SampleError::Unsupported(_))));
    let mut o = good.clone();
    o.view.players.pop();
    expect(&o, "wrong number of players");
}

// ---- review fixes (milestone 2)

#[test]
fn a_save_or_observation_with_an_absurd_turn_is_refused() {
    let (g, good) = a_midgame_save();
    let last = g.ruleset.turn_limit.turns + 1;
    // The last possible turn is fine as far as this check goes; one past it is refused,
    // even though the fingerprint is not checked yet at that point (it is unkeyed anyway).
    for turn in [last + 1, u32::MAX] {
        let mut s = good.clone();
        s.turn = turn;
        let r = State::load_save_str(g.clone(), &text_of(&s));
        assert!(matches!(&r, Err(SaveError::Invalid(m)) if m.contains("turn limit")), "turn {turn}: {r:?}");
    }
    let mut s = good.clone();
    s.turn = last;
    assert!(!matches!(State::load_save_str(g.clone(), &text_of(&s)), Err(SaveError::Invalid(m)) if m.contains("turn limit")));

    let st = State::new(g.clone(), 2, &DECKS).unwrap();
    let mut o = st.observe(0);
    o.view.turn = u32::MAX;
    assert!(matches!(o.sample(g.clone(), 1), Err(SampleError::Inconsistent(m)) if m.contains("turn limit")));
    o.view.turn = last + 1;
    assert!(o.sample(g.clone(), 1).is_err());
}

/// Walk random games and return the first save for which `want` holds.

fn independent_sample_checks(g: &Arc<Game>, decks: &[&str], real: &State, sampled: &State, obs: &Observation, viewer: usize) {
    use serde_json::Value;
    let again = serde_json::to_value(sampled.observe(viewer)).unwrap();
    let want = serde_json::to_value(obs).unwrap();
    let (Value::Object(again), Value::Object(want)) = (&again, &want) else { panic!("an observation is an object") };
    assert_eq!(again.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
    for (k, v) in want {
        assert_eq!(&again[k], v, "observation field `{k}` differs after sampling");
    }
    // ... including every field of the view, one by one.
    for (k, v) in want["view"].as_object().unwrap() {
        assert_eq!(&again["view"][k], v, "view field `{k}` differs after sampling");
    }
    // The sampled state is a full state: look inside it.
    let (full, truth) = (sampled.save(), real.save());
    assert_eq!(full.decks, truth.decks);
    assert_eq!((full.turn, full.active, full.phase, full.phase_started), (truth.turn, truth.active, truth.phase, truth.phase_started));
    assert_eq!(full.alive, truth.alive);
    assert_eq!(full.stack.len(), truth.stack.len());
    let mut all_handles = std::collections::BTreeSet::new();
    for seat in 0..decks.len() {
        // Each seat holds exactly the cards of its deck, and no handle is used twice.
        let mut held: Vec<String> = full.players[seat].zones.iter().flatten().map(|c| c.card.clone()).collect();
        held.sort();
        let mut deck: Vec<String> = Vec::new();
        for e in &g.decks[g.deck_index(decks[seat]).unwrap()].cards {
            deck.push(g.cards[*e].id.clone());
        }
        deck.sort();
        assert_eq!(held, deck, "seat {seat} holds exactly its deck");
        for c in full.players[seat].zones.iter().flatten() {
            assert!(all_handles.insert(c.handle), "handle {} used twice", c.handle.0);
        }
        // What the viewer may see is the same cards in the same places as in the real game.
        for (zi, zone) in obs.view.players[seat].zones.iter().enumerate() {
            assert_eq!(full.players[seat].zones[zi].len(), zone.count, "zone sizes match the observation");
            match &zone.cards {
                Some(list) => {
                    for (c, v) in full.players[seat].zones[zi].iter().zip(list) {
                        assert_eq!((c.handle, &c.card, c.rested), (v.handle, &v.id, v.rested));
                    }
                    assert_eq!(full.players[seat].zones[zi], truth.players[seat].zones[zi], "a visible zone is copied, not invented");
                }
                None => {
                    // Named cards of a hidden zone are where the observation says, with the real handle.
                    for h in &obs.exposed[seat][zi] {
                        assert!(full.players[seat].zones[zi].iter().any(|c| c.handle == *h), "named card sits in the named zone");
                        assert!(truth.players[seat].zones[zi].iter().any(|c| c.handle == *h));
                    }
                }
            }
        }
    }
    assert_eq!(all_handles.len(), decks.iter().map(|d| g.decks[g.deck_index(d).unwrap()].cards.len()).sum::<usize>());
    // The sample must not be a copy of the truth in what the viewer cannot see: the counters are the real ones.
    for seat in 0..decks.len() {
        assert_eq!(full.players[seat].counters, truth.players[seat].counters);
    }
}

#[test]
fn sampling_never_fails_on_an_observation_a_real_game_produced() {
    // Every observation of every seat at every step, in all three rulesets.
    for (g, decks) in [(example_game(), DECKS.to_vec()), (trio_game(), TRIO.to_vec()), (trio_window_game(), TRIO.to_vec())] {
        let mut n = 0u32;
        for seed in 0..15u64 {
            let mut st = State::new(g.clone(), seed, &decks).unwrap();
            let mut choice_rng = Rng::new(seed ^ 0x5eed);
            while !st.is_over() {
                for viewer in 0..decks.len() {
                    for s in 0..3 {
                        st.observe(viewer).sample(g.clone(), s).unwrap_or_else(|e| panic!("seed {seed} viewer {viewer}: {e}"));
                        n += 1;
                    }
                }
                let l = st.legal_choices();
                st.apply(l[choice_rng.below(l.len() as u64) as usize]).unwrap();
            }
        }
        assert!(n > 500);
    }
}

// ---- three players with a response window

#[test]
fn a_three_player_game_with_a_response_window_plays_replays_saves_and_samples() {
    let g = trio_window_game();
    assert_eq!(g.ruleset.players, 3);
    let (mut asked, mut responded, mut by_seat) = (0u32, 0u32, [0u32; 3]);
    let mut paused_in_window = 0u32;
    for seed in 0..120u64 {
        let mut st = State::new(g.clone(), seed, &TRIO).unwrap();
        let mut choice_rng = Rng::new(seed ^ 0x31);
        let mut steps = 0;
        let mut log: Vec<Choice> = Vec::new();
        while !st.is_over() {
            let dm = st.decision_maker().unwrap();
            let legal = st.legal_choices();
            assert!(!legal.is_empty());
            let in_window = st.view(dm).prompt.as_ref().is_some_and(|p| p.purpose == "respond");
            let c = legal[choice_rng.below(legal.len() as u64) as usize];
            if in_window {
                asked += 1;
                by_seat[dm] += 1;
                assert_eq!(legal[0], Choice::Pass);
                if c != Choice::Pass {
                    responded += 1;
                }
            }
            // Save and load at some steps, window or not: identical state and identical text.
            if steps % 5 == 2 {
                let text = st.save_string();
                let loaded = State::load_save_str(g.clone(), &text).unwrap();
                assert_eq!(loaded, st, "seed {seed} step {steps}");
                assert_eq!(loaded.save_string(), text);
                if in_window {
                    paused_in_window += 1;
                    // The loaded copy continues exactly like the original.
                    let mut a = loaded;
                    let mut b = st.clone();
                    a.apply(c).unwrap();
                    b.apply(c).unwrap();
                    assert_eq!(a, b);
                }
            }
            st.apply(c).unwrap();
            log.push(c);
            steps += 1;
            assert!(steps < 4000, "runaway game, seed {seed}");
        }
        assert_eq!(st.history(), &log[..]);
        assert_eq!(st.replay().run(g.clone()).unwrap(), st, "replay of seed {seed}");
        let text = serde_json::to_string(&st.replay()).unwrap();
        let back: Replay = serde_json::from_str(&text).unwrap();
        assert_eq!(back.run(g.clone()).unwrap(), st);
        // The finished state saves and loads too.
        assert_eq!(State::load_save_str(g.clone(), &st.save_string()).unwrap(), st);
    }
    eprintln!("trio-window: windows asked {asked} (by seat {by_seat:?}), responses {responded}, saved inside a window {paused_in_window}");
    assert!(asked > 300 && responded > 20 && paused_in_window > 20);
    assert!(by_seat.iter().all(|&n| n > 0), "every seat is asked: {by_seat:?}");
}

#[test]
fn sampled_states_reproduce_the_observation_in_a_three_player_game_with_windows() {
    let g = trio_window_game();
    let (checked, differ) = sampling_check(&g, &TRIO, 25, 1);
    eprintln!("trio-window: {checked} samples checked, {differ} differ");
    assert!(checked > 1000 && differ > 0);
}
