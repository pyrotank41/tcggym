//! Integration tests of the Gin Rummy pack (rules family `knock-rummy`): loading, whole matches played by
//! random and built-in players, invariants, replays, saves and hidden information.

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use tcggym_engine::{Choice, EndReason, Game, Replay, Rng, State, View, knock_rummy_program_choice};

fn pack_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/gin-rummy")
}

fn files() -> Vec<(String, String)> {
    common::read_files(&pack_dir())
}

fn game() -> Arc<Game> {
    Arc::new(Game::load(&files()).expect("the gin rummy pack loads"))
}

fn single_hand_game() -> Arc<Game> {
    let f = common::patched(&files(), "ruleset/ruleset.json", "\"target_score\": 100", "\"target_score\": null");
    Arc::new(Game::load(&f).unwrap())
}

const DECKS: [&str; 2] = ["standard", "standard"];

fn hand_count(v: &View) -> usize {
    v.players[v.viewer].zones[0].count
}

/// Cards of the current hand that are somewhere: hands, stock, discard pile, plus cards set aside by a knock
/// (the knock card and cards laid off) while the lay-off is on.
fn check_conservation(st: &State) {
    let v0 = st.view(0);
    let v1 = st.view(1);
    let stock = v0.table[0].count;
    let discard = v0.table[1].count;
    let mut aside = 0;
    if v0.phase == "lay-off" {
        let r = v0.round.as_ref().unwrap();
        aside = 1 + r.seats.iter().flat_map(|s| &s.melds).map(|m| m.laid_off.len()).sum::<usize>();
    }
    assert_eq!(hand_count(&v0) + hand_count(&v1) + stock + discard + aside, 52, "52 cards in play (phase {})", v0.phase);
    for v in [&v0, &v1] {
        let n = hand_count(v);
        assert!(n <= 11, "hand of {n}");
        let own = v.players[v.viewer].zones[0].cards.as_ref().unwrap();
        assert_eq!(own.len(), n);
        assert!(v.players[1 - v.viewer].zones[0].cards.is_none());
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        assert!(own.iter().all(|c| seen.insert(&c.id)), "no duplicate cards in a hand");
    }
    match v0.phase.as_str() {
        "offer-upcard" | "draw" => {
            assert_eq!(hand_count(&v0), 10);
            assert_eq!(hand_count(&v1), 10);
        }
        "discard" | "knock-discard" => {
            let a = v0.active;
            assert_eq!(hand_count(&st.view(a)), 11);
            assert_eq!(hand_count(&st.view(1 - a)), 10);
        }
        _ => {}
    }
}

#[derive(Default)]
struct Totals {
    hands: usize,
    matches: usize,
    knocks: usize,
    gins: usize,
    undercuts: usize,
    voids: usize,
}

/// Play one match to its end; `pick` chooses for the seat that must decide. Returns the final state.
fn play_match(g: &Arc<Game>, seed: u64, mut pick: impl FnMut(&State, &View) -> Choice, totals: &mut Totals, check_every: usize) -> State {
    let mut st = State::new(g.clone(), seed, &DECKS).unwrap();
    let mut last_hand = 0u32;
    let mut scores = [0i64; 2];
    let mut summed = [0i64; 2];
    let mut n = 0usize;
    while !st.is_over() {
        if n % check_every == 0 {
            check_conservation(&st);
        }
        n += 1;
        let who = st.decision_maker().unwrap();
        let view = st.view(who);
        assert_eq!(view.legal_choices, st.legal_choices());
        assert!(!view.legal_choices.is_empty());
        let c = pick(&st, &view);
        assert!(view.legal_choices.contains(&c), "{c:?} not legal in {}", view.phase);
        st.apply(c).unwrap();
        let after = st.view(0);
        if let Some(r) = &after.round {
            if r.hand != last_hand && r.status != tcggym_engine::knock_rummy::view::RoundStatus::LayingOff {
                last_hand = r.hand;
                totals.hands += 1;
                use tcggym_engine::knock_rummy::view::RoundStatus::*;
                match r.status {
                    Void => {
                        totals.voids += 1;
                        assert_eq!(r.points, 0);
                    }
                    Scored => {
                        totals.knocks += 1;
                        totals.gins += r.gin as usize;
                        let w = r.winner.unwrap();
                        summed[w] += r.points;
                        totals.undercuts += (r.lines.iter().any(|l| l.label == "undercut bonus")) as usize;
                        assert_eq!(r.points, r.lines.iter().map(|l| l.points).sum::<i64>());
                        if r.gin {
                            assert_eq!(r.seats[r.knocker.unwrap()].deadwood_points, 0);
                        }
                    }
                    LayingOff => {}
                }
                assert_eq!(r.scores, summed.to_vec(), "scores are the sum of the points awarded");
            }
        }
        let s: Vec<i64> = after.players.iter().map(|p| p.counters[0].value).collect();
        assert!(s[0] >= scores[0] && s[1] >= scores[1], "scores never fall");
        scores = [s[0], s[1]];
    }
    totals.matches += 1;
    let r = st.result().unwrap();
    assert_eq!(r.reason, EndReason::Score);
    let w = r.winner.unwrap();
    let v = st.view(0);
    assert!(v.players[w].counters[0].value >= 100);
    assert!(v.players[1 - w].counters[0].value < 100);
    let tally = v.tally.as_ref().unwrap();
    assert_eq!(tally.seats[w].game_bonus, if tally.shutout { 200 } else { 100 });
    assert_eq!(tally.seats[1 - w].game_bonus, 0);
    assert_eq!(tally.shutout, v.players[1 - w].counters[0].value == 0);
    for s in &tally.seats {
        assert_eq!(s.total, s.points + s.line_bonus + s.game_bonus);
        assert_eq!(s.line_bonus, 25 * i64::from(s.hands_won));
    }
    assert_eq!(st.view(0).tally, st.view(1).tally);
    st
}

#[test]
fn the_pack_loads_as_a_family_game() {
    let g = game();
    assert_eq!(g.family_name(), Some("knock-rummy"));
    assert_eq!(g.ruleset.players, 2);
    assert_eq!(g.cards.len(), 52);
    assert_eq!(g.decks.len(), 1);
    assert_eq!(g.decks[0].cards.len(), 52);
    let st = State::new(g, 1, &DECKS).unwrap();
    assert_eq!(st.family_name(), Some("knock-rummy"));
    assert_eq!(st.phase_name(), "offer-upcard");
    assert_eq!(st.turn(), 1);
    let d = st.view(0).deal.unwrap();
    assert_eq!((d.hand, d.target_score, d.knock_limit), (1, Some(100), 10));
    assert_eq!(st.deck_names(), vec!["standard", "standard"]);
}

#[test]
fn bad_family_packs_are_refused() {
    let f = files();
    let bad = |files: Vec<(String, String)>| Game::load(&files).expect_err("must fail").to_string();
    // a card whose rank disagrees with its id
    let m = bad(common::patched(&f, "cards/7H.json", "\"rank\": 7", "\"rank\": 8"));
    assert!(m.contains("rank"), "{m}");
    let m = bad(common::patched(&f, "cards/7H.json", "\"suit\": \"H\"", "\"suit\": \"S\""));
    assert!(m.contains("suit"), "{m}");
    // an unknown option and an unknown family
    let m = bad(common::patched(&f, "ruleset/ruleset.json", "\"hand_size\": 10", "\"hand_size\": 10, \"wild\": 1"));
    assert!(m.contains("wild"), "{m}");
    let m = bad(common::patched(&f, "ruleset/ruleset.json", "knock-rummy", "other-family"));
    assert!(m.contains("other-family"), "{m}");
    // other ruleset keys are not allowed next to a family
    let m = bad(common::patched(&f, "ruleset/ruleset.json", "\"players\": 2,", "\"players\": 2, \"zones\": [],"));
    assert!(m.contains("zones"), "{m}");
    // a missing card, and a deck that is not the whole deck
    let without: Vec<_> = f.iter().filter(|(p, _)| p != "cards/KC.json").cloned().collect();
    assert!(Game::load(&without).is_err());
    let m = bad(common::patched(&f, "decks/standard.json", "\"id\": \"KC\",\n      \"count\": 1", "\"id\": \"KC\",\n      \"count\": 2"));
    assert!(m.contains("once"), "{m}");
    // options are validated
    let m = bad(common::patched(&f, "ruleset/ruleset.json", "\"void_at_stock\": 2", "\"void_at_stock\": 0"));
    assert!(m.contains("void_at_stock"), "{m}");
}

#[test]
fn illegal_choices_are_rejected_and_change_nothing() {
    let g = game();
    let mut st = State::new(g, 3, &DECKS).unwrap();
    let before = st.state_hash();
    for bad in [Choice::EndPhase, Choice::Answer { yes: true }, Choice::Mode { index: 0 }, Choice::Select { card: tcggym_engine::Handle(0) }, Choice::Mode { index: 7 }] {
        assert!(st.apply(bad).is_err(), "{bad:?}");
    }
    assert_eq!(before, st.state_hash());
    assert!(st.history().is_empty());
    // the decision maker is the seat after the dealer; the other seat has no choices
    let dm = st.decision_maker().unwrap();
    assert!(st.view(1 - dm).legal_choices.is_empty());
    assert_eq!(st.view(dm).legal_choices.len(), 2);
}

#[test]
fn random_legal_choices_finish_thousands_of_hands() {
    let g = game();
    let mut totals = Totals::default();
    let mut seed = 0u64;
    while totals.hands < 2000 {
        let mut rng = Rng::new(seed ^ 0x5eed);
        play_match(&g, seed, |_, v| v.legal_choices[rng.below(v.legal_choices.len() as u64) as usize], &mut totals, 25);
        seed += 1;
    }
    eprintln!("random: {} hands in {} matches ({} scored, {} gin, {} undercut, {} void)", totals.hands, totals.matches, totals.knocks, totals.gins, totals.undercuts, totals.voids);
    assert!(totals.knocks > 20 && totals.voids > 20);
}

#[test]
fn program_against_program_finishes_thousands_of_hands() {
    let g = game();
    let mut totals = Totals::default();
    let mut seed = 1000u64;
    while totals.hands < 2000 {
        play_match(&g, seed, |_, v| knock_rummy_program_choice(v), &mut totals, 15);
        seed += 1;
    }
    eprintln!("program: {} hands in {} matches ({} scored, {} gin, {} undercut, {} void)", totals.hands, totals.matches, totals.knocks, totals.gins, totals.undercuts, totals.voids);
    assert!(totals.knocks > 1000, "programs knock: {}", totals.knocks);
    assert!(totals.gins > 20, "programs sometimes go gin: {}", totals.gins);
    assert!(totals.undercuts > 5);
}

#[test]
fn single_hand_games_end_after_one_scored_hand() {
    let g = single_hand_game();
    let mut hands = 0;
    for seed in 0..300u64 {
        let mut st = State::new(g.clone(), seed, &DECKS).unwrap();
        while !st.is_over() {
            let v = st.view(st.decision_maker().unwrap());
            st.apply(knock_rummy_program_choice(&v)).unwrap();
        }
        let v = st.view(0);
        let r = v.round.as_ref().unwrap();
        assert_eq!(r.status, tcggym_engine::knock_rummy::view::RoundStatus::Scored);
        assert_eq!(st.result().unwrap().winner, r.winner);
        assert!(v.tally.is_none());
        assert_eq!(v.phase, "match-over");
        hands += r.hand;
    }
    assert!(hands >= 300);
}

#[test]
fn replays_rebuild_the_final_state() {
    let g = game();
    for seed in [5u64, 6, 7] {
        let mut totals = Totals::default();
        let st = play_match(&g, seed, |_, v| knock_rummy_program_choice(v), &mut totals, 50);
        let rep = st.replay();
        let json = serde_json::to_string(&rep).unwrap();
        let rep: Replay = serde_json::from_str(&json).unwrap();
        let rebuilt = rep.run(g.clone()).expect("the replay runs");
        assert_eq!(rebuilt.state_hash(), st.state_hash());
        assert_eq!(rebuilt.result(), st.result());
        assert_eq!(serde_json::to_string(&rebuilt.view(0)).unwrap(), serde_json::to_string(&st.view(0)).unwrap());
        // a replay with an altered choice or a wrong final hash is refused
        let mut bad = rep.clone();
        bad.final_hash = "0000000000000000".into();
        assert!(bad.run(g.clone()).is_err());
        let mut bad = rep.clone();
        bad.choices.pop();
        assert!(bad.run(g.clone()).is_err());
    }
}

#[test]
fn rebuilding_from_seed_decks_and_choices_matches_at_every_step() {
    for g in [single_hand_game(), game()] {
        for seed in 40..44u64 {
            let mut live = State::new(g.clone(), seed, &DECKS).unwrap();
            let mut rng = Rng::new(seed);
            let mut steps = 0;
            while !live.is_over() && steps < 160 {
                // A prefix rebuilt from scratch equals the live state.
                let mut rebuilt = State::new(g.clone(), seed, &DECKS).unwrap();
                for c in live.history() {
                    rebuilt.apply(*c).unwrap();
                }
                assert_eq!(rebuilt.state_hash(), live.state_hash(), "step {steps}");
                assert_eq!(serde_json::to_string(&rebuilt.view(0)).unwrap(), serde_json::to_string(&live.view(0)).unwrap());
                assert_eq!(serde_json::to_string(&rebuilt.view(1)).unwrap(), serde_json::to_string(&live.view(1)).unwrap());
                let legal = live.legal_choices();
                let c = if steps % 3 == 0 { legal[rng.below(legal.len() as u64) as usize] } else { knock_rummy_program_choice(&live.view(live.decision_maker().unwrap())) };
                live.apply(c).unwrap();
                steps += 1;
            }
        }
    }
}

#[test]
fn saves_round_trip_and_reject_tampering() {
    let g = game();
    let mut st = State::new(g.clone(), 11, &DECKS).unwrap();
    let mut n = 0;
    while !st.is_over() && n < 400 {
        if n % 40 == 0 {
            let text = st.save_string();
            let back = State::load_save_str(g.clone(), &text).expect("the save loads");
            assert_eq!(back.state_hash(), st.state_hash());
            assert_eq!(back.legal_choices(), st.legal_choices());
            assert_eq!(back.history(), st.history());
            assert_eq!(serde_json::to_string(&back.view(1)).unwrap(), serde_json::to_string(&st.view(1)).unwrap());
            assert_eq!(back.turn(), st.turn());
        }
        let v = st.view(st.decision_maker().unwrap());
        st.apply(knock_rummy_program_choice(&v)).unwrap();
        n += 1;
    }
    let mut save = st.save();
    save.hash = "0000000000000000".into();
    assert!(State::from_save(g.clone(), save).is_err());
    let mut save = st.save();
    save.history.truncate(save.history.len() - 1);
    assert!(State::from_save(g.clone(), save).is_err());
    let mut save = st.save();
    if let Some(c) = save.history.last_mut() {
        *c = Choice::Mode { index: 9 };
    }
    assert!(State::from_save(g.clone(), save).is_err());
    // a save of this game does not load into an ordinary pack and the other way round
    assert!(State::load_save_str(common::example_game(), &st.save_string()).is_err());
}

#[test]
fn observations_hold_the_view_and_nothing_hidden() {
    let g = game();
    let mut st = State::new(g.clone(), 21, &DECKS).unwrap();
    let mut checked = 0;
    while !st.is_over() && checked < 300 {
        for viewer in 0..2 {
            let obs = st.observe(viewer);
            assert_eq!(obs.view, st.view(viewer));
            let json = serde_json::to_string(&obs).unwrap();
            // The opponent's own view lists their hand: those cards stay out unless they are public anyway.
            let opp = st.view(1 - viewer);
            let mine = st.view(viewer);
            let public: BTreeSet<u32> = mine.table[1].cards.iter().flatten().map(|c| c.handle.0).chain(mine.players[viewer].zones[0].cards.iter().flatten().map(|c| c.handle.0)).collect();
            let round_text = serde_json::to_string(&mine.round).unwrap();
            for c in opp.players[1 - viewer].zones[0].cards.as_ref().unwrap() {
                if public.contains(&c.handle.0) || round_text.contains(&format!("\"id\":\"{}\"", c.id)) {
                    continue;
                }
                assert!(!json.contains(&format!("\"handle\":{},", c.handle.0)), "hidden handle in the observation");
                assert!(!json.contains(&format!("\"id\":\"{}\"", c.id)), "hidden card in the observation");
            }
            assert!(obs.sample(g.clone(), 1).is_err(), "family games cannot be sampled");
        }
        let v = st.view(st.decision_maker().unwrap());
        st.apply(knock_rummy_program_choice(&v)).unwrap();
        checked += 1;
    }
}

#[test]
fn the_seed_decides_the_first_dealer_and_deal() {
    let g = game();
    let mut dealers = BTreeSet::new();
    for seed in 0..40u64 {
        let a = State::new(g.clone(), seed, &DECKS).unwrap();
        let b = State::new(g.clone(), seed, &DECKS).unwrap();
        assert_eq!(a.state_hash(), b.state_hash());
        dealers.insert(a.view(0).round.map(|r| r.dealer).unwrap_or(1 - a.decision_maker().unwrap()));
    }
    assert_eq!(dealers.len(), 2, "both seats deal first for some seeds");
    // card handles are not the card order of the deck
    let v = State::new(g, 9, &DECKS).unwrap().view(0);
    let hs: Vec<u32> = v.players[0].zones[0].cards.as_ref().unwrap().iter().map(|c| c.handle.0).collect();
    assert!(hs.windows(2).any(|w| w[0] > w[1]) && hs.iter().all(|&h| h < 52));
}
