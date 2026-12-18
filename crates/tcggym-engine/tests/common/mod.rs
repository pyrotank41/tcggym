//! Test helpers: read the example pack from disk (tests may use files; the core may not).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use tcggym_engine::{Game, Rng, State};

pub fn example_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/pebble-duel")
}

pub fn read_files(root: &Path) -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "json") {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

pub fn example_files() -> Vec<(String, String)> {
    read_files(&example_dir())
}

pub fn example_game() -> Arc<Game> {
    Arc::new(Game::load(&example_files()).expect("example pack loads"))
}

/// Replace a file's text (or add it) in a file list.
pub fn with_file(mut files: Vec<(String, String)>, path: &str, text: &str) -> Vec<(String, String)> {
    match files.iter_mut().find(|(p, _)| p == path) {
        Some(f) => f.1 = text.to_string(),
        None => files.push((path.to_string(), text.to_string())),
    }
    files
}

/// Apply a text substitution to one file.
pub fn patched(files: &[(String, String)], path: &str, from: &str, to: &str) -> Vec<(String, String)> {
    let text = &files.iter().find(|(p, _)| p == path).unwrap_or_else(|| panic!("no file {path}")).1;
    assert!(text.contains(from), "`{from}` not found in {path}");
    with_file(files.to_vec(), path, &text.replacen(from, to, 1))
}

/// Play one random game; `choice_seed` drives the players' choices, `seed` the game.
pub fn random_game(game: &Arc<Game>, seed: u64, decks: [&str; 2]) -> State {
    let mut st = State::new(game.clone(), seed, &decks).unwrap();
    let mut choice_rng = Rng::new(seed.wrapping_mul(31).wrapping_add(7));
    let mut n = 0;
    while !st.is_over() {
        let legal = st.legal_choices();
        assert!(!legal.is_empty(), "game not over but no legal choices");
        st.apply(legal[choice_rng.below(legal.len() as u64) as usize]).unwrap();
        n += 1;
        assert!(n < 5000, "game did not finish");
    }
    st
}

/// The tiny three-player test pack (`tests/packs/trio`).
pub fn trio_game() -> Arc<Game> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/packs/trio");
    Arc::new(Game::load(&read_files(&dir)).expect("trio pack loads"))
}

/// The three-player test pack with a response window after attacks (`tests/packs/trio-window`).
pub fn trio_window_game() -> Arc<Game> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/packs/trio-window");
    Arc::new(Game::load(&read_files(&dir)).expect("trio-window pack loads"))
}
