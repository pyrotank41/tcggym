//! The private One Piece suite: random two-deck games on a PRIVATE pack (not part of this repository).
//!
//! These tests are `#[ignore]`d: they run only when asked for (`cargo test --release --test private_op -- --ignored`) and
//! with the private pack present (otherwise they FAIL with a message: an ignored run is a request to run them). The pack, the card facts it was built from and
//! the results never enter the repository. The suite uses the engine's public interface only.
//!
//! Per game: it must finish with no engine error; at every 3rd step nothing the viewer may not see is in its observation;
//! at every 5th step a save loads back to an identical state; at every 10th step an observation is sampled and the sample
//! reproduces it; at the end the recorded game replays to the same state.

mod common;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tcggym_engine::*;

// Select a local two-deck test pack explicitly. Never guess a player's pack name.
fn deck_pair(game: &Game, seed: u64) -> [&str; 2] {
    let i = (seed % 2) as usize;
    [&game.decks[i].id, &game.decks[1 - i].id]
}

/// Where the private packs live: `TCGGYM_PRIVATE_PACKS`, else `private-packs` in the desktop app's data folder.
fn packs_folder() -> PathBuf {
    if let Some(p) = std::env::var_os("TCGGYM_PRIVATE_PACKS").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let data = if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support").join("org.tcggym.desktop")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or(home).join("org.tcggym.desktop")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local").join("share")).join("org.tcggym.desktop")
    };
    data.join("private-packs")
}

/// The private pack. An ignored run is a request to run it, so a missing pack is a failure with the way to fix it, never a pass.
fn pack() -> Arc<Game> {
    let name = std::env::var_os("TCGGYM_TEST_PACK").expect("Set TCGGYM_TEST_PACK to a two-deck fixture");
    pack_at(&packs_folder().join(name))
}

fn pack_at(dir: &Path) -> Arc<Game> {
    assert!(
        dir.is_dir(),
        "the test pack was not found at {}. It is private and not part of this repository; point \
         TCGGYM_PRIVATE_PACKS at the folder that holds it (default: `private-packs` in the app's data folder).",
        dir.display()
    );
    Arc::new(Game::load(&common::read_files(dir)).unwrap_or_else(|e| panic!("{e}")))
}

/// Not ignored (it needs no private file): a missing pack must make the private suite fail loudly, not pass silently.
#[test]
#[should_panic(expected = "was not found")]
fn a_missing_private_pack_fails_with_a_clear_message() {
    pack_at(&std::env::temp_dir().join("tcggym-no-such-private-pack-folder"));
}

/// Hidden-information check, by handle: a face-down card of a zone the viewer cannot see must not have its handle stated together
/// with a card id anywhere in the viewer's observation, unless the observation names it (the `exposed` list). Comparing handles
/// instead of ids means a card whose id is visible on another (duplicate) card cannot hide a leak.
fn stated_cards(obs: &Observation) -> BTreeMap<u64, BTreeSet<String>> {
    fn walk(v: &serde_json::Value, out: &mut BTreeMap<u64, BTreeSet<String>>) {
        match v {
            serde_json::Value::Object(m) => {
                let handle = ["handle", "card", "source"].iter().find_map(|k| m.get(*k).and_then(|x| x.as_u64()));
                let id = ["id", "card"].iter().find_map(|k| m.get(*k).and_then(|x| x.as_str()));
                if let (Some(h), Some(id)) = (handle, id) {
                    out.entry(h).or_default().insert(id.to_string());
                }
                m.values().for_each(|x| walk(x, out));
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = BTreeMap::new();
    walk(&serde_json::to_value(obs).unwrap(), &mut out);
    out
}

fn check_no_leak(st: &State, viewer: usize) {
    let obs = st.observe(viewer);
    let stated = stated_cards(&obs);
    let save = st.save();
    for (seat, ps) in save.players.iter().enumerate() {
        if seat == viewer {
            continue;
        }
        for (zi, z) in ps.zones.iter().enumerate() {
            if obs.view.players[seat].zones[zi].cards.is_some() {
                continue; // the viewer sees this whole zone
            }
            for (pos, c) in z.iter().enumerate() {
                if c.face_up || obs.exposed[seat][zi].contains(&c.handle) {
                    continue;
                }
                assert!(
                    !stated.contains_key(&(c.handle.0 as u64)),
                    "the hidden card {} ({}) at position {pos} of zone {zi} of seat {seat} is stated to viewer {viewer}: {:?}",
                    c.handle.0,
                    c.card,
                    stated[&(c.handle.0 as u64)]
                );
            }
        }
    }
}

/// The id of a card of `seat`'s own that `viewer` can see (used to name the card of a block choice).
fn own_card_id(st: &State, seat: usize, handle: Handle) -> Option<String> {
    st.view(seat).players[seat].zones.iter().filter_map(|z| z.cards.as_ref()).flatten().find(|c| c.handle == handle).map(|c| c.id.clone())
}

#[test]
#[ignore = "needs the private pack (not in this repository); run with --ignored"]
fn five_hundred_random_two_deck_games_finish_and_pass_every_check() {
    let g = pack();
    let report = support_report(&g);
    let needs_block = report.iter().filter(|e| e.status == SupportStatus::NeedsBlock).count();
    // The two starter decks, in both seat orders.
    coverage::set_enabled(true);
    let mut blocks_used: BTreeSet<String> = BTreeSet::new();
    let (mut finished, mut sampled, mut sample_tried, mut sample_unsupported) = (0usize, 0usize, 0usize, 0usize);
    let mut ended: BTreeMap<String, usize> = BTreeMap::new();
    let mut winners = [0usize; 2];
    let mut steps_total = 0usize;
    for seed in 0..500u64 {
        let decks = deck_pair(&g, seed);
        let mut st = State::new(g.clone(), seed + 1, &decks).unwrap();
        let mut rng = Rng::new(seed.wrapping_mul(7919) + 17);
        let mut step = 0usize;
        while !st.is_over() {
            let legal = st.legal_choices();
            assert!(!legal.is_empty(), "seed {seed}: no legal choice in a game that is not over");
            let dm = st.decision_maker().expect("a decision maker");
            assert_eq!(st.view(dm).legal_choices, legal, "seed {seed}: the decision maker's view lists the legal choices");
            if step % 3 == 0 {
                check_no_leak(&st, 0);
                check_no_leak(&st, 1);
            }
            if step % 5 == 0 {
                let text = st.save_string();
                let loaded = State::load_save_str(g.clone(), &text).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}"));
                assert_eq!(loaded.state_hash(), st.state_hash(), "seed {seed} step {step}: saved and loaded states differ");
                assert_eq!(loaded.legal_choices(), legal);
            }
            if step % 10 == 0 {
                for viewer in 0..2 {
                    let obs = st.observe(viewer);
                    sample_tried += 1;
                    match obs.sample(g.clone(), step as u64 + seed) {
                        Ok(s) => {
                            sampled += 1;
                            assert_eq!(s.observe(viewer), obs, "seed {seed} step {step}: the sample does not reproduce the observation");
                        }
                        Err(SampleError::Unsupported(_)) => sample_unsupported += 1,
                        Err(e) => panic!("seed {seed} step {step} viewer {viewer}: {e}"),
                    }
                }
            }
            let c = legal[rng.below(legal.len() as u64) as usize];
            if let Choice::Redirect { card } = c {
                // a keyword that only ever shows as a choice: the block
                if let Some(id) = own_card_id(&st, dm, card) {
                    blocks_used.insert(id);
                }
            }
            st.apply(c).unwrap_or_else(|e| panic!("seed {seed} step {step}: engine error on legal choice {c:?}: {e}"));
            step += 1;
            assert!(step < 30000, "seed {seed}: the game did not finish");
        }
        finished += 1;
        steps_total += step;
        let r = st.result().unwrap();
        *ended.entry(format!("{:?}", r.reason)).or_insert(0) += 1;
        if let Some(w) = r.winner {
            winners[w] += 1;
        }
        // replay: the recorded game runs again to the same state
        let rec = st.replay();
        let back: Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        let again = back.run(g.clone()).unwrap_or_else(|e| panic!("seed {seed}: replay failed: {e}"));
        assert_eq!(again.state_hash(), st.state_hash(), "seed {seed}: the replay ends in another state");
    }
    eprintln!(
        "PRIVATE SUITE: {finished}/500 games finished; ended by {ended:?}; seat wins {winners:?}; {steps_total} choices; sampling {sampled} ok, {sample_unsupported} unsupported of {sample_tried}; cards that need a block: {needs_block}"
    );
    assert_eq!(finished, 500);

    // Coverage: every card number that has an effect fired one at least once; a card that only has the block keyword was used to block.
    coverage::set_enabled(false);
    let fired = coverage::take();
    let mut never: Vec<String> = Vec::new();
    let mut effect_gaps: Vec<String> = Vec::new();
    let mut by_card: BTreeMap<String, usize> = BTreeMap::new();
    for c in g.cards.iter() {
        if !c.needs.is_empty() {
            continue;
        }
        let kinds: Vec<String> = (0..c.effects.len()).map(|i| format!("{} effect {i} ", c.id)).chain((0..c.continuous.len()).map(|i| format!("{} continuous {i} ", c.id))).collect();
        if kinds.is_empty() {
            if !c.flags.is_empty() && !blocks_used.contains(&c.id) {
                never.push(format!("{} (keyword only, never used)", c.id));
            }
            continue;
        }
        let n: usize = fired.iter().filter(|(k, _)| kinds.iter().any(|p| k.starts_with(p.as_str()))).map(|(_, v)| *v as usize).sum();
        by_card.insert(c.id.clone(), n);
        if n == 0 {
            never.push(c.id.clone());
        }
        for k in &kinds {
            if !fired.keys().any(|f| f.starts_with(k.as_str())) {
                effect_gaps.push(k.trim().to_string());
            }
        }
    }
    eprintln!("COVERAGE: effects fired per card number {by_card:?}");
    eprintln!("COVERAGE: effects (by index) that never fired: {effect_gaps:?}");
    assert!(never.is_empty(), "card numbers whose effect never fired in 500 games: {never:?}");
    assert!(sampled * 100 >= sample_tried * 80, "only {sampled} of {sample_tried} observations could be sampled");
}

#[test]
#[ignore = "needs the private pack (not in this repository); run with --ignored"]
fn every_card_of_the_private_pack_is_expressed_and_both_starter_decks_are_legal() {
    let g = pack();
    assert!(g.cards.len() >= 35, "34 cards and the DON!! card");
    let report = support_report(&g);
    let blocked: Vec<_> = report.iter().filter(|e| e.status == SupportStatus::NeedsBlock).map(|e| (&e.id, &e.missing)).collect();
    eprintln!("cards that need an engine block: {} {blocked:?}", blocked.len());
    assert!(blocked.is_empty(), "{blocked:?}");
    assert_eq!(g.decks.len(), 2);
    for d in &g.decks {
        let ids: BTreeSet<usize> = d.cards.iter().copied().collect();
        let mut want: BTreeSet<usize> = g.cards.iter().enumerate().filter(|(_, c)| !c.id.starts_with("DON")).filter(|(_, c)| c.id.starts_with(&d.id.to_uppercase())).map(|(i, _)| i).collect();
        want.insert(g.card_index["DON"]);
        assert_eq!(ids, want, "deck {} holds every card number of its set", d.id);
    }
    for d in &g.decks {
        assert_eq!(d.cards.len(), 61, "deck {}", d.id);
    }
}

/// At the first decision of every main phase of
/// the first turns, in both seat orders, the legal Attach choices must name the Leader whenever the player has a ready DON.
#[test]
#[ignore = "needs the private pack (not in this repository); run with --ignored"]
fn leader_can_take_a_ready_don_in_every_early_main_phase() {
    let g = pack();
    let mut checked = 0usize;
    for seed in 0..60u64 {
        let decks = deck_pair(&g, seed);
        let mut st = State::new(g.clone(), seed + 1, &decks).unwrap();
        let mut rng = Rng::new(seed * 31 + 5);
        let mut steps = 0;
        while !st.is_over() && st.turn() <= 6 && steps < 5000 {
            steps += 1;
            let legal = st.legal_choices();
            let dm = st.decision_maker().unwrap();
            if st.phase_name() == "main" && dm == st.active_player() && legal.contains(&Choice::EndPhase) {
                let v = serde_json::to_value(st.view(dm)).unwrap();
                let me = v["players"].as_array().unwrap().iter().find(|p| p["seat"] == dm).unwrap().clone();
                let zones = me["zones"].as_array().unwrap();
                let pool = zones.iter().find(|z| z["name"] == "cost-area").unwrap();
                let ready = pool["cards"].as_array().map(|c| c.iter().filter(|x| x["rested"] != true).count()).unwrap_or(0);
                let leader = zones.iter().find(|z| z["name"] == "leader").unwrap()["cards"][0].clone();
                let lh = leader["handle"].as_u64().unwrap();
                let to_leader = legal.iter().filter(|c| matches!(c, Choice::Attach { target, .. } if target.0 as u64 == lh)).count();
                let attached = leader["attached"].as_array().map(|a| a.len()).unwrap_or(0);
                if st.turn() <= 3 { eprintln!("seed {seed} turn {} seat {dm} ready DON {ready} leader-attached {attached} attach-to-leader {to_leader}", st.turn()); }
                if ready > 0 && attached < 10 {
                    assert!(to_leader > 0, "seed {seed} turn {}: ready DON but no attach to the Leader. view leader={leader}", st.turn());
                }
                checked += 1;
            }
            // Prefer playing cards and attaching, so rested and attached DON show up.
            let pick: Vec<&Choice> = legal.iter().filter(|c| matches!(c, Choice::Play { .. } | Choice::Attach { .. })).collect();
            let c = if !pick.is_empty() && rng.below(3) != 0 { *pick[rng.below(pick.len() as u64) as usize] } else { legal[rng.below(legal.len() as u64) as usize] };
            st.apply(c).unwrap();
        }
    }
    assert!(checked > 1000);
}
