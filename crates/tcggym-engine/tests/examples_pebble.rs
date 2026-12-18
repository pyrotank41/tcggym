//! The example game in `docs/examples/pebble-duel` and the program loop documented in `docs/PROGRAM_EXAMPLE.md` keep working.

mod common;

use common::read_files;
use std::path::Path;
use std::sync::Arc;
use tcggym_engine::{Game, Observation, Rng, State};

fn pebble() -> Arc<Game> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/pebble-duel");
    Arc::new(Game::load(&read_files(&dir)).expect("the Pebble Duel example loads"))
}

#[test]
fn random_games_on_pebble_duel_end_and_both_seats_can_win() {
    let game = pebble();
    let mut wins = [0u32; 2];
    for seed in 0..60u64 {
        let mut st = State::new(game.clone(), seed, &["grey", "sand"]).unwrap();
        let mut program = Rng::new(seed ^ 0xB07);
        let mut steps = 0;
        while !st.is_over() {
            let legal = st.legal_choices();
            assert!(!legal.is_empty());
            st.apply(legal[program.below(legal.len() as u64) as usize]).unwrap();
            steps += 1;
            assert!(steps < 5000, "game did not end");
        }
        if let Some(w) = st.result().unwrap().winner {
            wins[w] += 1;
        }
    }
    assert!(wins[0] > 0 && wins[1] > 0, "{wins:?}");
}

/// The claims of docs/PROGRAM_EXAMPLE.md: an observation hides the opponent's hand, round-trips through JSON, can be sampled, and a save round-trips.
#[test]
fn the_program_api_promises_hold_on_the_example_game() {
    let game = pebble();
    let mut st = State::new(game.clone(), 3, &["grey", "sand"]).unwrap();
    let mut program = Rng::new(5);
    for _ in 0..6 {
        let legal = st.legal_choices();
        st.apply(legal[program.below(legal.len() as u64) as usize]).unwrap();
    }
    let who = st.decision_maker().unwrap();
    let obs = st.observe(who);
    let theirs = &obs.view.players[1 - who];
    let hand = theirs.zones.iter().find(|z| z.name == "hand").unwrap();
    assert!(hand.count > 0 && hand.cards.is_none(), "the opponent's hand is only a count");
    let back: Observation = serde_json::from_str(&serde_json::to_string(&obs).unwrap()).unwrap();
    assert_eq!(back, obs);
    let sampled = obs.sample(game.clone(), 99).expect("a consistent world can be sampled");
    assert!(!sampled.legal_choices().is_empty());
    let loaded = State::load_save_str(game, &st.save_string()).unwrap();
    assert_eq!(loaded.state_hash(), st.state_hash());
}
