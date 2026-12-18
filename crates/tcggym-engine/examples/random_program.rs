//! The smallest possible program: play random games on any pack folder and count who wins.
//!
//!   cargo run --release -p tcggym-engine --example random_program -- docs/examples/pebble-duel 200
//!
//! Arguments: pack folder (default `docs/examples/pebble-duel`), number of games (default 100). See `docs/PROGRAM_EXAMPLE.md`.

use std::path::Path;
use std::sync::Arc;
use tcggym_engine::{Game, Rng, State};

/// The engine never touches files, so the caller reads the pack folder: a list of (relative path, text).
fn read_pack(root: &Path) -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).expect("readable folder").map(|e| e.unwrap().path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "json") {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, std::fs::read_to_string(&p).expect("readable file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().unwrap_or_else(|| "docs/examples/pebble-duel".into());
    let games: u64 = args.next().and_then(|n| n.parse().ok()).unwrap_or(100);

    let game = match Game::load(&read_pack(Path::new(&dir))) {
        Ok(g) => Arc::new(g),
        Err(e) => {
            eprintln!("cannot load pack `{dir}`: {e}");
            std::process::exit(1);
        }
    };
    // One deck id per seat: the pack's first decks in order (a real program would let the user choose).
    let decks: Vec<&str> = (0..game.ruleset.players).map(|seat| game.decks[seat % game.decks.len()].id.as_str()).collect();

    let mut wins = vec![0u32; game.ruleset.players];
    let mut other = 0u32;
    for seed in 0..games {
        let mut state = State::new(game.clone(), seed, &decks).expect("decks are legal");
        let mut chooser = Rng::new(seed ^ 0xB07); // the program's own randomness, separate from the game's
        while !state.is_over() {
            let who = state.decision_maker().expect("a running game always has someone to decide");
            // What this seat may know: its own hand, public zones, counts for hidden ones. A program must read only this.
            let _what_i_may_see = state.observe(who);
            let legal = state.legal_choices(); // never empty while the game is running
            let pick = legal[chooser.below(legal.len() as u64) as usize];
            state.apply(pick).expect("a legal choice is accepted");
        }
        match state.result().and_then(|r| r.winner) {
            Some(seat) => wins[seat] += 1,
            None => other += 1,
        }
    }
    println!("{games} games on `{dir}`: wins per seat {wins:?}, draws or no winner {other}");
}
