//! tcggym command line: play random games, replay a recording, print the support list.
//!
//!   tcggym play   [--pack DIR] [--games N] [--seed S] [--deck-a ID] [--deck-b ID] [--decks A,B,..] [--record FILE]
//!   tcggym play   --seat N [--pack DIR] [--seed S] [--decks A,B,..] [--replay-out FILE]   (you play seat N; random seed unless given, shown at the end)
//!   tcggym replay FILE [--pack DIR]
//!   tcggym support [--pack DIR]

mod human;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use tcggym_engine::{EndReason, Game, Replay, Rng, State, SupportStatus, support_report};

/// Deepest folder nesting read inside a pack (the example pack needs 2).
const MAX_PACK_DEPTH: usize = 8;
/// Largest file the command line will read (packs, replays, saves): 5 MB.
const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

/// Read a regular file as text, refusing anything else (pipes, devices) and anything
/// larger than `MAX_FILE_BYTES`. The size is checked on the opened file and again while
/// reading, so a file that grows after the check is still cut off.
fn read_capped(p: &Path) -> Result<String, String> {
    use std::io::Read;
    let io = |e: std::io::Error| format!("cannot read `{}`: {e}", p.display());
    // Checked before opening: opening a pipe could block forever.
    if !std::fs::metadata(p).map_err(io)?.is_file() {
        return Err(format!("`{}` is not a regular file", p.display()));
    }
    let f = std::fs::File::open(p).map_err(io)?;
    let md = f.metadata().map_err(io)?;
    if md.len() > MAX_FILE_BYTES {
        return Err(format!("`{}` is larger than the {} MB limit", p.display(), MAX_FILE_BYTES / 1024 / 1024));
    }
    let mut text = String::new();
    f.take(MAX_FILE_BYTES + 1).read_to_string(&mut text).map_err(io)?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("`{}` is larger than the {} MB limit", p.display(), MAX_FILE_BYTES / 1024 / 1024));
    }
    Ok(text)
}

/// Read every file of a pack directory into memory (the engine itself never touches files).
/// Symbolic links inside the pack are refused (they could loop or point outside the pack),
/// and nesting deeper than `MAX_PACK_DEPTH` folders is an error.
fn read_pack_files(root: &Path) -> Result<Vec<(String, String)>, String> {
    fn walk(dir: &Path, root: &Path, depth: usize, out: &mut Vec<(String, String)>) -> Result<(), String> {
        if depth > MAX_PACK_DEPTH {
            return Err(format!("`{}` is nested deeper than {MAX_PACK_DEPTH} folders", dir.display()));
        }
        let io = |e: std::io::Error, p: &Path| format!("cannot read `{}`: {e}", p.display());
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map_err(|e| io(e, dir))?
            .collect::<Result<_, _>>()
            .map_err(|e| io(e, dir))?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            // `DirEntry::file_type` does not follow links.
            let ft = e.file_type().map_err(|e| io(e, &p))?;
            if ft.is_symlink() {
                return Err(format!("`{}` is a symbolic link; packs may not contain links", p.display()));
            }
            if ft.is_dir() {
                walk(&p, root, depth + 1, out)?;
            } else if !ft.is_file() {
                // Checked before opening: opening a pipe could block forever.
                return Err(format!("`{}` is not a regular file; packs may only contain files and folders", p.display()));
            } else if p.extension().is_some_and(|x| x == "json") {
                let rel = p.strip_prefix(root).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                out.push((rel, read_capped(&p)?));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, 0, &mut out)?;
    Ok(out)
}

struct Args {
    cmd: String,
    positional: Vec<String>,
    opts: BTreeMap<String, String>,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().ok_or("missing command (play, replay or support)")?;
    let mut positional = Vec::new();
    let mut opts = BTreeMap::new();
    while let Some(a) = it.next() {
        if let Some(name) = a.strip_prefix("--") {
            let v = it.next().ok_or(format!("--{name} needs a value"))?;
            opts.insert(name.to_string(), v);
        } else {
            positional.push(a);
        }
    }
    Ok(Args { cmd, positional, opts })
}

fn load_game(args: &Args) -> Result<Arc<Game>, String> {
    let dir = args.opts.get("pack").map(String::as_str).unwrap_or("docs/examples/pebble-duel");
    let files = read_pack_files(Path::new(dir)).map_err(|e| format!("pack directory `{dir}`: {e}"))?;
    Game::load(&files).map(Arc::new).map_err(|e| e.to_string())
}

/// The deck of each seat: `--decks a,b,c`, or `--deck-a` / `--deck-b` for two players, or the
/// pack's decks in order (repeating) for the rest.
fn pick_decks(game: &Game, args: &Args) -> Result<Vec<String>, String> {
    let n = game.ruleset.players;
    if game.decks.is_empty() {
        return Err("pack has no decks".into());
    }
    let mut decks: Vec<String> = (0..n).map(|i| game.decks[i % game.decks.len()].id.clone()).collect();
    if let Some(list) = args.opts.get("decks") {
        let given: Vec<String> = list.split(',').map(|s| s.trim().to_string()).collect();
        if given.len() != n {
            return Err(format!("--decks needs {n} deck ids (one per seat), found {}", given.len()));
        }
        decks = given;
    }
    if let Some(a) = args.opts.get("deck-a") {
        decks[0] = a.clone();
    }
    if let Some(b) = args.opts.get("deck-b") {
        decks[1] = b.clone();
    }
    Ok(decks)
}

fn num<T: std::str::FromStr>(args: &Args, name: &str, default: T) -> Result<T, String> {
    match args.opts.get(name) {
        None => Ok(default),
        Some(v) => v.parse().map_err(|_| format!("--{name}: `{v}` is not a valid number")),
    }
}

/// A seed nobody can guess: the operating system's random hash keys mixed with the clock.
/// Lives in the command line only; the engine core never reads clocks or system randomness.
fn fresh_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    h.write_u128(t);
    h.write_u32(std::process::id());
    h.finish()
}

/// Play one game with two random players (their own generator, separate from the game's).
fn play_random(game: &Arc<Game>, seed: u64, decks: &[String]) -> Result<State, String> {
    let mut st = State::new(game.clone(), seed, decks).map_err(|e| e.to_string())?;
    let mut choice_rng = Rng::new(seed ^ 0xa5a5_a5a5_5a5a_5a5a);
    while !st.is_over() {
        let legal = st.legal_choices();
        let c = legal[choice_rng.below(legal.len() as u64) as usize];
        st.apply(c).map_err(|e| e.to_string())?;
    }
    Ok(st)
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    match args.cmd.as_str() {
        "play" if args.opts.contains_key("seat") => {
            let game = load_game(&args)?;
            let seat: usize = num(&args, "seat", 0)?;
            if seat >= game.ruleset.players {
                return Err(format!("--seat {seat}: this pack has {} players (seats 0 to {})", game.ruleset.players, game.ruleset.players - 1));
            }
            // A game against programs uses a fresh random seed unless --seed is given: the seed
            // decides the opponent's hidden cards, so a fixed default would let a player
            // work them out. It is shown only after the game ends.
            let seed: u64 = num(&args, "seed", fresh_seed())?;
            let decks = pick_decks(&game, &args)?;
            let stdin = std::io::stdin();
            let st = human::run_human(&game, seat, &decks, seed, &mut stdin.lock(), &mut std::io::stdout())?;
            if let Some(path) = args.opts.get("replay-out") {
                let json = serde_json::to_string_pretty(&st.replay()).unwrap();
                std::fs::write(path, json).map_err(|e| format!("cannot write `{path}`: {e}"))?;
                println!("saved the game to {path} (tcggym replay {path})");
            }
            Ok(())
        }
        "play" => {
            let game = load_game(&args)?;
            let games: u64 = num(&args, "games", 100)?;
            let seed: u64 = num(&args, "seed", 1)?;
            let decks = pick_decks(&game, &args)?;
            let (mut wins, mut draws, mut turns, mut choices) = (vec![0u64; decks.len()], 0u64, 0u64, 0u64);
            let mut reasons: BTreeMap<String, u64> = BTreeMap::new();
            for i in 0..games {
                let st = play_random(&game, seed.wrapping_add(i), &decks)?;
                let r = st.result().unwrap();
                match r.winner {
                    Some(w) => wins[w] += 1,
                    None => draws += 1,
                }
                let reason = match &r.reason {
                    EndReason::CounterLoss { counter } => format!("{counter} reached its limit"),
                    EndReason::DeckOut => "deck-out".to_string(),
                    EndReason::TurnLimit => "turn limit".to_string(),
                    EndReason::DamageOut => "damage zone empty".to_string(),
                    EndReason::Effect => "a card's effect".to_string(),
                    EndReason::Loop => "loop (draw)".to_string(),
                    EndReason::Score => "target score reached".to_string(),
                };
                *reasons.entry(reason).or_default() += 1;
                turns += st.turn() as u64;
                choices += st.history().len() as u64;
                if i == 0 {
                    if let Some(path) = args.opts.get("record") {
                        let json = serde_json::to_string_pretty(&st.replay()).unwrap();
                        std::fs::write(path, json).map_err(|e| format!("cannot write `{path}`: {e}"))?;
                        println!("recorded game 1 to {path}");
                    }
                }
            }
            println!("pack {} {} (ruleset {} {}, hash {})", game.manifest.pack_id, game.manifest.pack_version, game.ruleset.id, game.ruleset.version, game.pack_hash);
            let seats: Vec<String> = decks.iter().enumerate().map(|(i, d)| format!("seat {i} deck `{d}`")).collect();
            println!("{games} random games, first seed {seed}, {}", seats.join(", "));
            let w: Vec<String> = wins.iter().enumerate().map(|(i, n)| format!("seat {i} wins: {n}")).collect();
            println!("{}   draws: {draws}", w.join("   "));
            println!("average turn at end: {:.1}   average choices: {:.1}", turns as f64 / games.max(1) as f64, choices as f64 / games.max(1) as f64);
            for (r, n) in reasons {
                println!("  ended by {r}: {n}");
            }
            Ok(())
        }
        "replay" => {
            let game = load_game(&args)?;
            let path = args.positional.first().ok_or("replay needs a file name")?;
            let text = read_capped(Path::new(path))?;
            let rep: Replay = serde_json::from_str(&text).map_err(|e| format!("`{path}`: {e}"))?;
            let st = rep.run(game).map_err(|e| e.to_string())?;
            println!("replayed {} choices; game over: {}; result: {:?}", rep.choices.len(), st.is_over(), st.result());
            Ok(())
        }
        "support" => {
            let dir = args.opts.get("pack").map(String::as_str).unwrap_or("docs/examples/pebble-duel");
            let files = read_pack_files(Path::new(dir)).map_err(|e| format!("pack directory `{dir}`: {e}"))?;
            let game = match Game::load(&files) {
                Ok(g) => g,
                Err(first) => {
                    // A deck that fails to load (a typo'd block name, for example) should not hide the card list: list the cards without the decks.
                    let without_decks: Vec<(String, String)> = files.iter().filter(|(path, _)| !path.starts_with("decks/")).cloned().collect();
                    match Game::load(&without_decks) {
                        Ok(g) => {
                            eprintln!("note: the pack did not load with its decks ({first}); listing the cards without the decks\n");
                            g
                        }
                        Err(_) => return Err(first.to_string()),
                    }
                }
            };
            println!("verified = tested against this ruleset version; unverified = no `verified` mark yet (not an error); needs-block = uses a building block the engine lacks\n");
            for e in support_report(&game) {
                let missing = if e.missing.is_empty() { String::new() } else { format!("  missing: {}", e.missing.join(", ")) };
                let status = match e.status {
                    SupportStatus::Verified => "verified",
                    SupportStatus::NeedsBlock => "needs-block",
                    SupportStatus::NotStarted => "unverified",
                };
                println!("{:<10} {}{}{}", e.id, status, if e.reopened { " (re-opened: verified under an older ruleset version)" } else { "" }, missing);
            }
            Ok(())
        }
        other => Err(format!("unknown command `{other}` (play, replay or support)")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh scratch folder under `target/` (inside the repository).
    fn scratch(name: &str) -> std::path::PathBuf {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/cli-test-scratch").join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn reads_the_example_pack() {
        let files = read_pack_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/pebble-duel")).unwrap();
        assert!(files.iter().any(|(p, _)| p == "ruleset/ruleset.json"));
        assert!(Game::load(&files).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_inside_a_pack_are_refused() {
        use std::os::unix::fs::symlink;
        // a link to a file
        let d = scratch("link-file");
        std::fs::write(d.join("real.json"), "{}").unwrap();
        symlink(d.join("real.json"), d.join("alias.json")).unwrap();
        let e = read_pack_files(&d).unwrap_err();
        assert!(e.contains("symbolic link") && e.contains("alias.json"), "{e}");
        // a link to a folder, including a loop back to the pack root
        let d = scratch("link-loop");
        std::fs::create_dir(d.join("cards")).unwrap();
        symlink(&d, d.join("cards").join("again")).unwrap();
        let e = read_pack_files(&d).unwrap_err();
        assert!(e.contains("symbolic link"), "{e}");
        // a link pointing outside the pack
        let d = scratch("link-outside");
        symlink(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"), d.join("manifest.json")).unwrap();
        assert!(read_pack_files(&d).unwrap_err().contains("symbolic link"));
    }

    #[test]
    fn files_over_the_size_cap_are_refused_before_reading() {
        let d = scratch("big");
        let f = std::fs::File::create(d.join("big.json")).unwrap();
        f.set_len(MAX_FILE_BYTES + 1).unwrap();
        drop(f);
        let e = read_pack_files(&d).unwrap_err();
        assert!(e.contains("larger than") && e.contains("big.json"), "{e}");
        // exactly at the cap is accepted by the size check
        let f = std::fs::File::create(d.join("big.json")).unwrap();
        f.set_len(MAX_FILE_BYTES).unwrap();
        drop(f);
        assert!(read_capped(&d.join("big.json")).is_ok());
        // a replay file goes through the same reader
        assert!(read_capped(&d.join("missing.json")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn pipes_and_other_non_regular_files_are_refused() {
        let d = scratch("fifo");
        let fifo = d.join("pipe.json");
        let ok = std::process::Command::new("mkfifo").arg(&fifo).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            eprintln!("mkfifo not available; skipping");
            return;
        }
        // must return an error at once instead of blocking on the pipe
        let e = read_pack_files(&d).unwrap_err();
        assert!(e.contains("not a regular file"), "{e}");
        assert!(read_capped(&fifo).unwrap_err().contains("not a regular file"));
    }

    fn example_game() -> Arc<Game> {
        let files = read_pack_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/pebble-duel")).unwrap();
        Arc::new(Game::load(&files).unwrap())
    }

    fn decks() -> Vec<String> {
        vec!["grey".to_string(), "sand".to_string()]
    }

    #[test]
    fn a_scripted_human_game_runs_to_the_end_and_replays() {
        let g = example_game();
        for seat in 0..2 {
            // Always choose option 1; the game must finish by itself within a bounded transcript.
            let input = "1\n".repeat(20_000);
            let mut out = Vec::new();
            let st = human::run_human(&g, seat, &decks(), 5, &mut input.as_bytes(), &mut out).unwrap();
            let text = String::from_utf8(out).unwrap();
            assert!(st.is_over() || text.contains("Input ended"), "seat {seat}");
            assert!(text.contains(&format!("You are seat {seat}")));
            // The game was recorded and replays exactly.
            let rec = st.replay();
            assert_eq!(rec.run(g.clone()).unwrap(), st);
            if st.is_over() {
                assert!(text.contains("win") || text.contains("draw"), "{text}");
            }
        }
    }

    #[test]
    fn the_terminal_shows_only_what_the_seat_may_see() {
        let g = example_game();
        // Quit at the first question: the first screen is all that is printed.
        let mut out = Vec::new();
        let st = human::run_human(&g, 0, &decks(), 3, &mut "q\n".as_bytes(), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("You left the game"));
        // Seat 1's hand and both decks are only counts.
        assert!(text.contains("hand: 3 card(s), hidden"), "{text}");
        assert!(text.contains("deck: 6 card(s), hidden") && text.contains("deck: 7 card(s), hidden"), "{text}");
        assert_eq!(text.matches("hand: 3 card(s), hidden").count(), 1, "only the opponent's hand is a bare count");
        // Your own hand is listed; list what seat 1 really holds and check none of it is named
        // unless you hold that very card too.
        let own: Vec<String> = st.view(0).players[0].zones.iter().find(|z| z.name == "hand").unwrap().cards.as_ref().unwrap().iter().map(|c| c.id.clone()).collect();
        let theirs: Vec<String> = st.view(1).players[1].zones.iter().find(|z| z.name == "hand").unwrap().cards.as_ref().unwrap().iter().map(|c| c.id.clone()).collect();
        for id in own.iter() {
            assert!(text.contains(id.as_str()), "own card {id} is shown");
        }
        let opp_section = text.split("Opponent (seat 1)").nth(1).unwrap();
        for id in theirs.iter().filter(|id| !own.contains(id)) {
            assert!(!opp_section.contains(id.as_str()), "opponent's hidden card {id} leaked into the screen");
        }
    }

    #[test]
    fn the_seed_is_not_printed_during_play_only_after_the_game_ends() {
        let g = example_game();
        let seed = 7_777_123_456_789u64;
        let needle = seed.to_string();
        // Abandoned game: the seed never appears.
        let mut out = Vec::new();
        human::run_human(&g, 0, &decks(), seed, &mut "1\n1\nq\n".as_bytes(), &mut out).unwrap();
        assert!(!String::from_utf8(out).unwrap().contains(&needle));
        // A finished game: not before the result, but printed after it.
        let mut out = Vec::new();
        let st = human::run_human(&g, 0, &decks(), seed, &mut "1\n".repeat(20_000).as_bytes(), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        if st.is_over() {
            let at = text.find(&needle).expect("the seed is printed once the game has ended");
            assert!(text[..at].contains("win") || text[..at].contains("draw"), "after the result");
            assert_eq!(text.lines().filter(|l| l.contains(&needle)).count(), 1, "one line, at the very end");
        } else {
            assert!(!text.contains(&needle));
        }
    }

    #[test]
    fn fresh_seeds_differ() {
        let a: std::collections::BTreeSet<u64> = (0..20).map(|_| fresh_seed()).collect();
        assert!(a.len() > 15);
    }

    #[test]
    fn bad_input_is_asked_again_and_end_of_input_stops_cleanly() {
        let g = example_game();
        let mut out = Vec::new();
        let st = human::run_human(&g, 0, &decks(), 3, &mut "x\n0\n999\n\n".as_bytes(), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.matches("Please type a number").count() >= 3);
        assert!(text.contains("Input ended"));
        assert!(!st.is_over());
    }

    #[test]
    fn very_deep_folders_are_refused() {
        let root = scratch("deep");
        let mut d = root.clone();
        for i in 0..(MAX_PACK_DEPTH + 2) {
            d = d.join(format!("d{i}"));
        }
        std::fs::create_dir_all(&d).unwrap();
        let e = read_pack_files(&root).unwrap_err();
        assert!(e.contains("nested deeper"), "{e}");
    }
}
