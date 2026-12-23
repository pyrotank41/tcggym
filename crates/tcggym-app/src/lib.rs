//! The app layer: everything the desktop shell needs, with no UI and no Tauri code, so it can
//! be tested directly.
//!
//! What crosses to the interface:
//! - public pack data (`PackInfo`: rules names, the card catalog, deck lists);
//! - for a game, only the human seat's `Observation` plus short log lines made from that seat's
//!   own views. The raw `State`, its history and its save never leave this crate; saves and
//!   replays go to files, not to the interface. The seed is shown only after the game ends.
//! - programs are plain random choosers over the legal choices and run here, not in the interface.

mod access;
pub mod art;
mod b64;
#[cfg(feature = "cards")]
pub mod cards;
mod describe;
mod effect_preview;
mod moves;
// The room referee uses the same viewer-filtered wording and transfers as local play.
pub use describe::describe as describe_choice;
pub use moves::moves_between;
pub mod dto;
pub mod files;

use access::Access;
use dto::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tcggym_engine::state::Choice;
use tcggym_engine::{EndReason, Game, MAX_SAVE_BYTES, Replay, Rng, State, StateSave, support_report};

include!(concat!(env!("OUT_DIR"), "/game_files.rs"));

/// The written rules of the bundled Gin Rummy game, shown in the app.
const GIN_RUMMY_RULES: &str = include_str!("../../../packs/gin-rummy/RULES.md");

const APP_SAVE_FORMAT: u32 = 4;
const PROGRAM_STREAM: u64 = 0xb07_b07_b07_b07;
const MAX_ART_BYTES: u64 = tcggym_engine::art_source::HARD_MAX_IMAGE_BYTES;

fn bundled_files(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A seed nobody can guess: the OS's random hash keys mixed with the clock.
pub fn fresh_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    h.write_u128(t);
    h.write_u32(std::process::id());
    h.finish()
}

struct Session {
    pack_id: String,
    state: State,
    human: usize,
    conceded: bool,
}

struct ReplaySession {
    replay: Replay,
    game: Arc<Game>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveSummary {
    decks: Vec<String>,
    turn: u32,
    /// The ruleset keeps deck lists secret: the saves list must not name the opponents' decks.
    #[serde(default)]
    secret_decks: bool,
}

impl SaveSummary {
    /// The decks as the saves list may show them to the player in seat `human`.
    fn shown_decks(&self, human: usize) -> Vec<String> {
        self.decks
            .iter()
            .enumerate()
            .map(|(seat, d)| if self.secret_decks && seat != human { "(secret deck)".to_string() } else { d.clone() })
            .collect()
    }
}

/// A save file written by the app. Holds hidden information (it includes the seed and every
/// hidden card), so it stays in the app's own folder and never goes to the interface.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppSave {
    app_save_format: u32,
    pack_id: String,
    pack_hash: String,
    human_seat: usize,
    summary: SaveSummary,
    state: StateSave,
}

pub struct App {
    data_dir: PathBuf,
    /// Folders that may hold private packs (one sub-folder per pack). Never listed to the interface by path.
    private_roots: Vec<PathBuf>,
    packs: BTreeMap<String, (Arc<Game>, bool)>,
    retained: BTreeMap<(String, String), Arc<Game>>,
    games: BTreeMap<u32, Session>,
    replays: BTreeMap<u32, ReplaySession>,
    next_id: u32,
    seed_source: fn() -> u64,
    access: Access,
}

fn io_err(what: &str, p: &Path, e: std::io::Error) -> String {
    format!("cannot {what} `{}`: {e}", p.display())
}

/// A parse error that never repeats the file's text: serde_json messages can quote the offending
/// value, and the file may be any file the player picked.
fn parse_failure(e: &serde_json::Error) -> String {
    use serde_json::error::Category;
    let what = match e.classify() {
        Category::Io => "could not be read",
        Category::Syntax => "is not valid JSON",
        Category::Data => "does not have the expected structure",
        Category::Eof => "ends too early",
    };
    format!("{what} (line {}, column {})", e.line(), e.column())
}

/// Writes a new file; an existing one is replaced only when `replace_ok` (the player confirmed it
/// in the save dialog), and never through a symbolic link.
fn write_file(path: &Path, bytes: &[u8], replace_ok: bool) -> Result<(), String> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    match std::fs::symlink_metadata(path) {
        Ok(_) if !replace_ok => return Err(format!("`{}` already exists and was not confirmed for replacing", path.display())),
        Ok(m) if !m.is_file() => return Err(format!("`{}` is not a regular file", path.display())),
        Ok(_) => o.write(true).truncate(true),
        Err(_) => o.write(true).create_new(true),
    };
    let mut f = o.open(path).map_err(|e| io_err("write", path, e))?;
    f.write_all(bytes).map_err(|e| io_err("write", path, e))
}

/// Replace the pack folder's path (and its parent's) in a message with the pack's name, so an error shown in the interface does
/// not carry a path on this computer.
fn hide_private_paths(msg: &str, dir: &Path, name: &str) -> String {
    let mut out = msg.replace(&dir.display().to_string(), name);
    if let Some(parent) = dir.parent() {
        out = out.replace(&format!("{}{}", parent.display(), std::path::MAIN_SEPARATOR), "");
        out = out.replace(&parent.display().to_string(), "private-packs");
    }
    out
}

fn mtime(p: &Path) -> Option<u64> {
    std::fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
}

impl App {
    /// `data_dir` holds the app's `saves/` and `replays/` folders.
    pub fn new(data_dir: impl Into<PathBuf>) -> App {
        let data_dir: PathBuf = data_dir.into();
        let access = Access::new(&data_dir);
        let mut private_roots: Vec<PathBuf> = Vec::new();
        if let Some(p) = std::env::var_os("TCGGYM_PRIVATE_PACKS").filter(|p| !p.is_empty()) {
            private_roots.push(PathBuf::from(p));
        }
        private_roots.push(data_dir.join("private-packs"));
        App { data_dir, private_roots, access, packs: BTreeMap::new(), retained: BTreeMap::new(), games: BTreeMap::new(), replays: BTreeMap::new(), next_id: 1, seed_source: fresh_seed }
    }

    /// Test hook: look for private packs only in this folder.
    pub fn with_private_root(mut self, p: impl Into<PathBuf>) -> App {
        self.private_roots = vec![p.into()];
        self
    }

    /// The private packs found: sub-folders of the private pack folders (`TCGGYM_PRIVATE_PACKS`, and `private-packs` in the
    /// app's data folder) that hold a manifest and a ruleset. Empty when there are none (the interface then shows nothing).
    pub fn list_private_packs(&self) -> Vec<PrivatePackListing> {
        let mut out: Vec<PrivatePackListing> = Vec::new();
        for root in &self.private_roots {
            let Ok(rd) = std::fs::read_dir(root) else { continue };
            let mut names: Vec<String> = rd.filter_map(|e| e.ok()).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).filter_map(|e| e.file_name().into_string().ok()).collect();
            names.sort();
            for name in names {
                if !valid_id(&name) || out.iter().any(|p| p.name == name) {
                    continue;
                }
                let dir = root.join(&name);
                if !dir.join("ruleset").join("ruleset.json").is_file() {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(dir.join("manifest.json")) else { continue };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
                let title = v.get("title").and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty() && t.chars().count() <= 80 && !t.chars().any(|c| c.is_control())).map(str::to_string);
                let pack_id = v.get("pack_id").and_then(|id| id.as_str()).map(str::to_owned);
                out.push(PrivatePackListing { name, pack_id, game: v.get("game").and_then(|g| g.as_str()).unwrap_or("").to_string(), title });
            }
        }
        out
    }

    /// Test hook: use a fixed seed source for games started without an explicit seed.
    pub fn with_seed_source(mut self, f: fn() -> u64) -> App {
        self.seed_source = f;
        self
    }

    /// Grants: record a path the player picked in a native dialog. Only the Rust side calls these
    /// (see `access.rs`); the interface has no way to make a grant.
    pub fn grant_pack_folder(&mut self, p: &Path) -> Result<(), String> {
        self.access.grant_pack_folder(p)
    }
    pub fn grant_art_folder(&mut self, p: &Path) -> Result<(), String> {
        self.access.grant_art_folder(p)
    }
    pub fn grant_replay_file(&mut self, p: &Path) -> Result<(), String> {
        self.access.grant_replay_file(p)
    }
    pub fn grant_export_dest(&mut self, p: &Path, replace_confirmed: bool) -> Result<(), String> {
        self.access.grant_export_dest(p, replace_confirmed)
    }

    fn id(&mut self) -> u32 {
        let i = self.next_id;
        self.next_id += 1;
        i
    }

    // ----- packs -----

    pub fn load_pack(&mut self, source: &PackSource) -> Result<PackInfo, String> {
        let (files, bundled) = match source {
            PackSource::Onepiece => (bundled_files(ONEPIECE_FILES), true),
            PackSource::GinRummy => (bundled_files(GIN_RUMMY_FILES), true),
            PackSource::Private { name } => {
                if !valid_id(name) {
                    return Err(format!("`{name}` is not a private pack name"));
                }
                // A pack folder that is itself a link is never used (a link could lead anywhere); an error shown in the
                // interface names the pack folder only, never the path on this computer.
                let mut found = None;
                for d in self.private_roots.iter().map(|r| r.join(name)) {
                    if std::fs::symlink_metadata(&d).is_ok_and(|m| m.file_type().is_symlink()) {
                        return Err(format!("private pack `{name}` is a link, and links are not used for private packs"));
                    }
                    if d.join("ruleset").join("ruleset.json").is_file() {
                        found = Some(d);
                        break;
                    }
                }
                let Some(dir) = found else { return Err(format!("no private pack `{name}` was found")) };
                let files = files::read_pack_files(&dir).map_err(|e| format!("private pack `{name}`: {}", hide_private_paths(&e, &dir, name)))?;
                (files, false)
            }
            PackSource::Folder { path } => {
                let dir = self.access.pack_folder(path)?;
                (files::read_pack_files(&dir).map_err(|e| format!("pack folder `{path}`: {e}"))?, false)
            }
        };
        self.load_pack_files(&files, bundled)
    }

    /// Loads a pack from already-read files ((relative path, text) pairs). The browser dev harness uses this,
    /// because there the files come over HTTP, not from the disk.
    pub fn load_pack_files(&mut self, files: &[(String, String)], bundled: bool) -> Result<PackInfo, String> {
        let game = Arc::new(Game::load(files).map_err(|e| e.to_string())?);
        let info = pack_info(&game, bundled);
        self.packs.insert(game.manifest.pack_id.clone(), (game, bundled));
        Ok(info)
    }

    pub fn unload_pack(&mut self, id: &str) {
        self.packs.remove(id);
        self.retained.retain(|(pack, _), _| pack != id);
    }

    pub fn forget_cards(&mut self) {
        self.retained.retain(|(id, _), game| id != "onepiece-ruleset" || !game.manifest.pack_version.contains('+'));
    }

    pub fn retain_game(&mut self, game: Arc<Game>) {
        self.retained.insert((game.manifest.pack_id.clone(), game.pack_hash.clone()), game);
    }

    pub fn pack_info(&self, pack_id: &str) -> Result<PackInfo, String> {
        let (g, b) = self.packs.get(pack_id).ok_or_else(|| format!("pack `{pack_id}` is not loaded"))?;
        Ok(pack_info(g, *b))
    }

    /// The pack a save or replay refers to; the bundled game is loaded on demand.
    fn pack_for(&mut self, pack_id: &str, pack_hash: &str) -> Result<Arc<Game>, String> {
        if let Some((g, _)) = self.packs.get(pack_id) {
            if g.pack_hash == pack_hash {
                return Ok(g.clone());
            }
        }
        if let Some(g) = self.retained.get(&(pack_id.to_owned(), pack_hash.to_owned())) {
            return Ok(g.clone());
        }
        for files in [ONEPIECE_FILES, GIN_RUMMY_FILES] {
            if files.is_empty() { continue; }
            let bundled = Game::load(&bundled_files(files)).map_err(|e| e.to_string())?;
            if bundled.manifest.pack_id == pack_id && bundled.pack_hash == pack_hash {
                let g = Arc::new(bundled);
                self.packs.insert(pack_id.to_string(), (g.clone(), true));
                return Ok(g);
            }
        }
        // The names come from a file the player picked, so only plain id-like text is repeated.
        let plain = |t: &str| if valid_id(t) { t.to_string() } else { "(unreadable name)".to_string() };
        Err(format!("this needs pack `{}` (hash {}); load that pack first", plain(pack_id), plain(pack_hash)))
    }

    /// The list label of a game of a loaded pack: its name and the seat names (no result or progress is known here).
    fn label_of(&self, pack_id: &str, human: Option<usize>) -> Option<ListingLabel> {
        let (g, _) = self.packs.get(pack_id)?;
        Some(ListingLabel {
            game: g.manifest.title.clone().unwrap_or_else(|| g.manifest.game.clone()),
            players: describe::family_names(g.ruleset.players, human),
            detail: None,
        })
    }

    // ----- games -----

    pub fn start_game(&mut self, req: &StartRequest) -> Result<GameSnapshot, String> {
        let game = self.packs.get(&req.pack_id).ok_or_else(|| format!("pack `{}` is not loaded", req.pack_id))?.0.clone();
        if req.human_seat >= game.ruleset.players {
            return Err(format!("seat {} does not exist (this pack has {} players)", req.human_seat, game.ruleset.players));
        }
        let seed = match &req.seed {
            Some(s) if !s.trim().is_empty() => s.trim().parse::<u64>().map_err(|_| format!("seed `{s}` is not a whole number from 0 to 18446744073709551615"))?,
            _ => (self.seed_source)(),
        };
        let state = State::new(game, seed, &req.decks).map_err(|e| e.to_string())?;
        let id = self.id();
        let intro = describe::describe_start(&state, &describe::family_names(state.game().ruleset.players, Some(req.human_seat)));
        self.games.insert(id, Session { pack_id: req.pack_id.clone(), state, human: req.human_seat, conceded: false });
        self.snapshot(id, intro, Vec::new())
    }

    fn session(&self, id: u32) -> Result<&Session, String> {
        self.games.get(&id).ok_or_else(|| format!("no game {id}"))
    }

    fn snapshot(&self, id: u32, log: Vec<LogEntry>, moves: Vec<MoveView>) -> Result<GameSnapshot, String> {
        let s = self.session(id)?;
        let over = s.conceded || s.state.is_over();
        let status = if over {
            Status::Over
        } else if s.state.decision_maker() == Some(s.human) {
            Status::YourMove
        } else {
            Status::WaitingForOpponent
        };
        let outcome = over.then(|| {
            let (winner, reason) = if s.conceded {
                // The first seat that is not the human wins (two-player game; others have no concede winner).
                (Some((0..s.state.game().ruleset.players).find(|&x| x != s.human).unwrap_or(s.human)), OutcomeReason::Conceded)
            } else {
                let r = s.state.result().expect("over");
                (
                    r.winner,
                    match &r.reason {
                        EndReason::CounterLoss { counter } => OutcomeReason::CounterLoss { counter: counter.clone() },
                        EndReason::DeckOut => OutcomeReason::DeckOut,
                        EndReason::TurnLimit => OutcomeReason::TurnLimit,
                        EndReason::DamageOut => OutcomeReason::DamageOut,
                        EndReason::Loop => OutcomeReason::Loop,
                        EndReason::Effect => OutcomeReason::Effect,
                        EndReason::Score => OutcomeReason::Score,
                    },
                )
            };
            Outcome { winner, reason, turn: s.state.turn(), seed: s.state.seed().to_string(), decks: self.deck_names(s), conceded_by: s.conceded.then_some(s.human) }
        });
        let final_zones = (over && s.state.family_name().is_none()).then(|| {
            let (seed, decks) = (s.state.seed(), s.state.deck_names());
            (!self.live_game_with(&s.pack_id, seed, &decks) && self.saves_of(&s.pack_id, seed, &decks).is_empty()).then(|| FinalZones::from_finished(&s.state))
        }).flatten();
        Ok(GameSnapshot { final_zones, game_id: id, pack_id: s.pack_id.clone(), human_seat: s.human, status, observation: s.state.observe(s.human), log, moves, outcome })
    }

    fn deck_names(&self, s: &Session) -> Vec<String> {
        s.state.deck_names()
    }

    pub fn game_snapshot(&self, id: u32) -> Result<GameSnapshot, String> {
        self.snapshot(id, Vec::new(), Vec::new())
    }

    fn apply_and_log(&mut self, id: u32, choice: Choice) -> Result<(Vec<LogEntry>, Vec<MoveView>), String> {
        let s = self.games.get_mut(&id).ok_or_else(|| format!("no game {id}"))?;
        let who = s.state.decision_maker().ok_or("the game is over")?;
        if s.state.family_name().is_some() {
            // A rules-family game: the log comes only from this viewer's own views, and no card travels between zones the
            // interface animates (the table draws from the view alone).
            let before = s.state.view(s.human);
            s.state.apply(choice).map_err(|e| e.to_string())?;
            let after = s.state.view(s.human);
            let names = describe::family_names(after.players.len(), Some(s.human));
            return Ok((describe::describe_family(who, &before, &choice, &after, &names), Vec::new()));
        }
        let game = s.state.game().clone();
        let pre = s.state.observe(s.human);
        let places = s.state.card_places();
        let decision = s.state.public_decision();
        s.state.apply(choice).map_err(|e| e.to_string())?;
        let post = s.state.view(s.human);
        let moves = moves::moves_between(&places, &s.state.card_places(), &pre.view, &post);
        Ok((vec![LogEntry { seat: who, text: describe::describe(&game, who, &pre, &post, &choice, decision, &moves) }], moves))
    }

    /// The human makes a choice. Only a choice from the current legal list is accepted.
    pub fn choose(&mut self, id: u32, choice: Choice) -> Result<GameSnapshot, String> {
        let s = self.session(id)?;
        if s.conceded || s.state.is_over() {
            return Err("the game is over".into());
        }
        if s.state.decision_maker() != Some(s.human) {
            return Err("it is not your move".into());
        }
        if !s.state.legal_choices().contains(&choice) {
            return Err("that choice is not in the legal choice list".into());
        }
        let (log, moves) = self.apply_and_log(id, choice)?;
        self.after_move(id);
        self.snapshot(id, log, moves)
    }

    /// One program move: a uniformly random legal choice. Fails if it is not a program's turn.
    pub fn program_move(&mut self, id: u32) -> Result<GameSnapshot, String> {
        let s = self.session(id)?;
        if s.conceded || s.state.is_over() {
            return Err("the game is over".into());
        }
        let dm = s.state.decision_maker().ok_or("the game is over")?;
        if dm == s.human {
            return Err("it is your move, not the program's".into());
        }
        // A fresh stream per move (seeded from the game seed and the move number), so nothing
        // has to be stored or saved, and a resumed game stays reproducible.
        let mut rng = Rng::new(s.state.seed() ^ PROGRAM_STREAM ^ (s.state.history().len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let legal = s.state.legal_choices();
        let c = if s.state.family_name().is_some() {
            // The program reads only its own seat's view. Anything outside the legal list falls back to the first legal choice.
            let pick = tcggym_engine::knock_rummy_program_choice(&s.state.view(dm));
            if legal.contains(&pick) { pick } else { legal[0] }
        } else {
            legal[rng.below(legal.len() as u64) as usize]
        };
        let (log, moves) = self.apply_and_log(id, c)?;
        self.after_move(id);
        self.snapshot(id, log, moves)
    }

    pub fn concede(&mut self, id: u32) -> Result<GameSnapshot, String> {
        let s = self.games.get_mut(&id).ok_or_else(|| format!("no game {id}"))?;
        if s.conceded || s.state.is_over() {
            return Err("the game is already over".into());
        }
        s.conceded = true;
        let log = vec![LogEntry { seat: s.human, text: describe::concede_text(&describe::family_names(s.state.game().ruleset.players, Some(s.human)), s.human) }];
        self.after_move(id);
        self.snapshot(id, log, Vec::new())
    }

    /// Rule: a game's saves exist only while the game can still be resumed. Once it is over (won,
    /// lost or conceded) every save of that game is deleted, because a replay (which shows both
    /// seats and the seed) may now exist for it, and a resumable save would let a player see the
    /// hidden cards of a game they could still continue.
    fn after_move(&mut self, id: u32) {
        let Some(s) = self.games.get(&id) else { return };
        if s.conceded || s.state.is_over() {
            let (seed, decks) = (s.state.seed(), s.state.deck_names());
            self.purge_saves(&s.pack_id, seed, &decks);
        }
    }

    /// The desktop updater waits for all sessions to finish or close.
    pub fn has_live_game(&self) -> bool {
        self.games.values().any(|s| !s.conceded && !s.state.is_over())
    }

    fn live_game_with(&self, pack_id: &str, seed: u64, decks: &[String]) -> bool {
        self.games.values().any(|s| !s.conceded && !s.state.is_over() && s.pack_id == pack_id && s.state.seed() == seed && s.state.deck_names() == decks)
    }

    /// Match the pack across versions so an update cannot bypass the same-deal guard.
    fn saves_of(&self, pack_id: &str, seed: u64, decks: &[String]) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(self.data_dir.join("saves")) else { return Vec::new() };
        let mut out = Vec::new();
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if let Some(stem) = f.strip_suffix(".json").filter(|s| valid_id(s)) {
                if let Ok((s, _)) = self.read_save(stem) {
                    if s.pack_id == pack_id && s.state.seed == seed && s.state.decks == decks {
                        out.push(stem.to_string());
                    }
                }
            }
        }
        out
    }

    fn purge_saves(&self, pack_id: &str, seed: u64, decks: &[String]) {
        for name in self.saves_of(pack_id, seed, decks) {
            let _ = std::fs::remove_file(self.data_dir.join("saves").join(format!("{name}.json")));
        }
    }

    pub fn close_game(&mut self, id: u32) {
        self.games.remove(&id);
    }

    pub fn close_games(&mut self) {
        self.games.clear();
    }

    // ----- saves -----

    fn dir(&self, name: &str) -> Result<PathBuf, String> {
        let d = self.data_dir.join(name);
        std::fs::create_dir_all(&d).map_err(|e| io_err("create", &d, e))?;
        Ok(d)
    }

    fn next_name(&self, dir: &Path, prefix: &str, suffix: &str) -> String {
        let mut n = 0u64;
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let f = e.file_name().to_string_lossy().into_owned();
                if let Some(num) = f.strip_prefix(prefix).and_then(|r| r.strip_suffix(suffix)).and_then(|r| r.parse::<u64>().ok()) {
                    n = n.max(num);
                }
            }
        }
        format!("{prefix}{}", n + 1)
    }

    pub fn save_game(&mut self, id: u32) -> Result<SaveInfo, String> {
        let (json, mut info) = self.save_game_json(id)?;
        let dir = self.dir("saves")?;
        let name = self.next_name(&dir, "save-", ".json");
        let path = dir.join(format!("{name}.json"));
        std::fs::write(&path, json).map_err(|e| io_err("write", &path, e))?;
        info.id = name;
        info.modified = mtime(&path);
        Ok(info)
    }

    /// The save of an unfinished game as JSON text plus its list entry (id empty, no time), without touching the disk.
    pub fn save_game_json(&self, id: u32) -> Result<(String, SaveInfo), String> {
        let s = self.session(id)?;
        if s.conceded || s.state.is_over() {
            return Err("a finished game cannot be saved; export its replay instead".into());
        }
        let g = s.state.game();
        let save = AppSave {
            app_save_format: APP_SAVE_FORMAT,
            pack_id: s.pack_id.clone(),
            pack_hash: g.pack_hash.clone(),
            human_seat: s.human,
            summary: SaveSummary { decks: s.state.deck_names(), turn: s.state.turn(), secret_decks: g.ruleset.secret_decks },
            state: s.state.save(),
        };
        let json = serde_json::to_string(&save).map_err(|e| e.to_string())?;
        Ok((json, SaveInfo { id: String::new(), pack_id: save.pack_id.clone(), decks: save.summary.shown_decks(save.human_seat), human_seat: save.human_seat, turn: save.summary.turn, modified: None, label: self.label_of(&save.pack_id, Some(save.human_seat)), mode: None, level: None, format: None, leaders: None }))
    }

    fn read_save(&self, id: &str) -> Result<(AppSave, PathBuf), String> {
        if !valid_id(id) {
            return Err(format!("`{id}` is not a save name"));
        }
        let path = self.data_dir.join("saves").join(format!("{id}.json"));
        let text = files::read_capped_text(&path, MAX_SAVE_BYTES as u64 + 4096)?;
        let save: AppSave = serde_json::from_str(&text).map_err(|e| format!("save `{id}` {}", parse_failure(&e)))?;
        if save.app_save_format != APP_SAVE_FORMAT {
            return Err(format!("save `{id}` has an unsupported format"));
        }
        Ok((save, path))
    }

    pub fn list_saves(&self) -> Result<Vec<SaveInfo>, String> {
        let dir = self.data_dir.join("saves");
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(&dir) else { return Ok(out) };
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if let Some(stem) = f.strip_suffix(".json").filter(|s| valid_id(s)) {
                if let Ok((s, p)) = self.read_save(stem) {
                    out.push(SaveInfo { id: stem.to_string(), pack_id: s.pack_id.clone(), decks: s.summary.shown_decks(s.human_seat), human_seat: s.human_seat, turn: s.summary.turn, modified: mtime(&p), label: self.label_of(&s.pack_id, Some(s.human_seat)), mode: None, level: None, format: None, leaders: None });
                }
            }
        }
        out.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.id.cmp(&a.id)));
        Ok(out)
    }

    pub fn delete_save(&mut self, id: &str) -> Result<(), String> {
        let (_, p) = self.read_save(id)?;
        std::fs::remove_file(&p).map_err(|e| io_err("delete", &p, e))
    }

    /// The desktop can install the right pack before opening an older save.
    pub fn saved_pack_id(&self, save_id: &str) -> Result<String, String> {
        Ok(self.read_save(save_id)?.0.pack_id)
    }

    pub fn load_game(&mut self, save_id: &str) -> Result<GameSnapshot, String> {
        let (save, _) = self.read_save(save_id)?;
        self.open_save(save)
    }

    /// Resumes a game from the text of a save made by `save_game_json`.
    pub fn load_game_json(&mut self, text: &str) -> Result<GameSnapshot, String> {
        let save: AppSave = serde_json::from_str(text).map_err(|e| format!("save {}", parse_failure(&e)))?;
        if save.app_save_format != APP_SAVE_FORMAT {
            return Err("save has an unsupported format".into());
        }
        self.open_save(save)
    }

    fn open_save(&mut self, save: AppSave) -> Result<GameSnapshot, String> {
        let game = self.pack_for(&save.pack_id, &save.pack_hash)?;
        if save.human_seat >= game.ruleset.players {
            return Err("the save names a seat that does not exist".into());
        }
        let state = State::from_save(game, save.state).map_err(|e| e.to_string())?;
        if state.is_over() {
            self.purge_saves(&save.pack_id, state.seed(), &save.summary.decks);
            return Err("that saved game was already over; its save was removed".into());
        }
        if self.live_game_with(&save.pack_id, state.seed(), &save.summary.decks) {
            return Err("that game is already open; finish or close it before loading its save again".into());
        }
        let id = self.id();
        // The resumed table gets the log it had before, rebuilt from the recorded choices.
        let names = describe::family_names(state.game().ruleset.players, Some(save.human_seat));
        let log = rebuild_log(&state, save.human_seat, &names).unwrap_or_default();
        self.games.insert(id, Session { pack_id: save.pack_id, state, human: save.human_seat, conceded: false });
        self.snapshot(id, log, Vec::new())
    }

    // ----- replays -----

    /// Writes the replay of a finished (or conceded) game. A replay contains the seed, so it is
    /// refused while the game is still being played. Without `dest` it goes to the app's own
    /// replay folder. Returns where it was written.
    pub fn export_replay(&mut self, id: u32, dest: Option<&str>) -> Result<String, String> {
        let s = self.session(id)?;
        if !(s.conceded || s.state.is_over()) {
            return Err("a replay holds the seed, so it can only be exported once the game is over".into());
        }
        let (seed, decks) = (s.state.seed(), s.state.deck_names());
        if self.live_game_with(&s.pack_id, seed, &decks) {
            return Err("another game with the same seed is still being played; its replay would reveal that game's hidden cards".into());
        }
        if !self.saves_of(&s.pack_id, seed, &decks).is_empty() {
            return Err("this game still has a resumable save, so its replay is refused (a replay would reveal that game's hidden cards)".into());
        }
        let json = serde_json::to_string_pretty(&s.state.replay()).map_err(|e| e.to_string())?;
        let (path, replace_ok, granted) = match dest {
            Some(d) => {
                let (p, ok) = self.access.export_dest(d)?;
                if p.extension().is_none_or(|x| x != "json") {
                    return Err("a replay file name must end in .json".into());
                }
                (p, ok, true)
            }
            None => {
                let dir = self.dir("replays")?;
                let name = self.next_name(&dir, "replay-", ".replay.json");
                (dir.join(format!("{name}.replay.json")), false, false)
            }
        };
        write_file(&path, json.as_bytes(), replace_ok)?;
        if granted {
            self.access.export_done(&path);
        }
        Ok(path.display().to_string())
    }

    /// The replay of a finished game as JSON text, without touching the disk (browser dev harness). The caller must
    /// first check that no resumable save of the game is left (this layer has no saves folder in the browser).
    pub fn replay_json(&self, id: u32) -> Result<(String, ReplayListing), String> {
        let s = self.session(id)?;
        if !(s.conceded || s.state.is_over()) {
            return Err("a replay holds the seed, so it can only be exported once the game is over".into());
        }
        let r = s.state.replay();
        let listing = ReplayListing { id: String::new(), pack_id: r.pack_id.clone(), decks: r.decks.clone(), steps: r.choices.len(), modified: None, label: self.label_of(&r.pack_id, Some(s.human)) };
        Ok((serde_json::to_string_pretty(&r).map_err(|e| e.to_string())?, listing))
    }

    /// Opens a replay from its JSON text (browser dev harness).
    pub fn open_replay_json(&mut self, text: &str) -> Result<ReplayInfo, String> {
        self.open_replay_text(text, "the replay")
    }

    pub fn list_replays(&self) -> Result<Vec<ReplayListing>, String> {
        let dir = self.data_dir.join("replays");
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(&dir) else { return Ok(out) };
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if let Some(stem) = f.strip_suffix(".replay.json").filter(|s| valid_id(s)) {
                let p = e.path();
                if let Ok(text) = files::read_capped_text(&p, files::MAX_FILE_BYTES) {
                    if let Ok(r) = serde_json::from_str::<Replay>(&text) {
                        let mut label = self.label_of(&r.pack_id, None);
                        if let (Some(label), Some(result)) = (&mut label, &r.final_result) {
                            label.detail = match result.winner {
                                Some(seat) => label.players.get(seat).map(|name| format!("{name} won")),
                                None => Some("Draw".to_string()),
                            };
                        }
                        out.push(ReplayListing { id: stem.to_string(), pack_id: r.pack_id, decks: r.decks, steps: r.choices.len(), modified: mtime(&p), label });
                    }
                }
            }
        }
        out.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.id.cmp(&a.id)));
        Ok(out)
    }

    pub fn open_replay(&mut self, source: &ReplaySource) -> Result<ReplayInfo, String> {
        let path = match source {
            ReplaySource::Saved { id } => {
                if !valid_id(id) {
                    return Err(format!("`{id}` is not a replay name"));
                }
                self.data_dir.join("replays").join(format!("{id}.replay.json"))
            }
            ReplaySource::Path { path } => self.access.replay_file(path)?,
        };
        let text = files::read_capped_text(&path, files::MAX_FILE_BYTES)?;
        self.open_replay_text(&text, &format!("`{}`", path.display()))
    }

    // Older offline files contain choices only. Allow a rules version change
    // solely for playback and still verify every move and the full final state.
    fn replay_pack(&mut self, replay: &mut Replay) -> Result<(Arc<Game>, Option<String>), String> {
        let exact = self.pack_for(&replay.pack_id, &replay.pack_hash);
        let game = match exact {
            Ok(game) => game,
            Err(error) => {
                let compatible = |g: &Game| g.manifest.pack_id == replay.pack_id
                    && g.ruleset.id == replay.ruleset_id && g.ruleset.version != replay.ruleset_version;
                if let Some((game, _)) = self.packs.get(&replay.pack_id).filter(|(g, _)| compatible(g)) {
                    game.clone()
                } else {
                    let game = [ONEPIECE_FILES, GIN_RUMMY_FILES]
                        .into_iter().filter_map(|files| Game::load(&bundled_files(files)).ok())
                        .find(compatible).ok_or(error)?;
                    let game = Arc::new(game);
                    self.packs.insert(replay.pack_id.clone(), (game.clone(), true));
                    game
                }
            }
        };
        if game.ruleset.version == replay.ruleset_version {
            return Ok((game, None));
        }
        let notice = format!("This replay used a different game version. The moves and final state were verified with {} {}.", game.ruleset.id, game.ruleset.version);
        replay.ruleset_version.clone_from(&game.ruleset.version);
        replay.pack_version.clone_from(&game.manifest.pack_version);
        replay.pack_hash.clone_from(&game.pack_hash);
        Ok((game, Some(notice)))
    }

    fn open_replay_text(&mut self, text: &str, label: &str) -> Result<ReplayInfo, String> {
        let mut replay: Replay = serde_json::from_str(text).map_err(|e| format!("{label} is not a replay file: it {}", parse_failure(&e)))?;
        let (game, notice) = self.replay_pack(&mut replay)?;
        let mut info = self.open_recorded_replay(replay, game)?;
        info.notice = notice;
        Ok(info)
    }

    /// Keep a custom deck overlay scoped to the replay session.
    pub fn open_recorded_replay(&mut self, replay: Replay, game: Arc<Game>) -> Result<ReplayInfo, String> {
        if self.live_game_with(&replay.pack_id, replay.seed, &replay.decks) {
            return Err("a game with this replay's seed is being played right now; finish it first".into());
        }
        // Plays the whole replay once, so a damaged or altered file is refused here.
        let end = replay.run(game.clone()).map_err(|e| e.to_string())?;
        let outcome = end.result().map(|r| Outcome {
            winner: r.winner,
            reason: match &r.reason {
                EndReason::CounterLoss { counter } => OutcomeReason::CounterLoss { counter: counter.clone() },
                EndReason::DeckOut => OutcomeReason::DeckOut,
                EndReason::TurnLimit => OutcomeReason::TurnLimit,
                EndReason::DamageOut => OutcomeReason::DamageOut,
                        EndReason::Loop => OutcomeReason::Loop,
                        EndReason::Effect => OutcomeReason::Effect,
                        EndReason::Score => OutcomeReason::Score,
            },
            turn: end.turn(),
            seed: replay.seed.to_string(),
            decks: replay.decks.clone(),
            conceded_by: None,
        });
        let id = self.id();
        let info = ReplayInfo { original_seat: None, notice: None, replay_id: id, pack_id: replay.pack_id.clone(), decks: replay.decks.clone(), total_steps: replay.choices.len(), players: game.ruleset.players, outcome };
        self.replays.insert(id, ReplaySession { replay, game });
        Ok(info)
    }

    /// The table after `step` choices, as `seat` saw it, with the event log up to there.
    pub fn replay_frame(&self, replay_id: u32, step: usize, seat: usize) -> Result<ReplayFrame, String> {
        self.archive_frame(replay_id, step, seat, false)
    }

    /// Hub archives record concessions separately from the engine move stream.
    pub fn archive_frame(&self, replay_id: u32, step: usize, seat: usize, conceded: bool) -> Result<ReplayFrame, String> {
        let r = self.replays.get(&replay_id).ok_or_else(|| format!("no replay {replay_id}"))?;
        if self.live_game_with(&r.replay.pack_id, r.replay.seed, &r.replay.decks) {
            return Err("a game with this replay's seed is being played right now; finish it first".into());
        }
        let total = r.replay.choices.len();
        if step > total {
            return Err(format!("step {step} is past the end ({total})"));
        }
        if seat >= r.game.ruleset.players {
            return Err(format!("seat {seat} does not exist"));
        }
        let names = describe::family_names(r.game.ruleset.players, None);
        let (st, log) = log_through(&r.game, &r.replay, step, seat, &names)?;
        let family = st.family_name().is_some();
        let final_zones = (!family && step == total && (st.is_over() || conceded) && self.saves_of(&r.replay.pack_id, r.replay.seed, &r.replay.decks).is_empty()).then(|| FinalZones::from_finished(&st));
        Ok(ReplayFrame { final_zones, replay_id, step, total_steps: total, observation: st.observe(seat), log })
    }

    pub fn close_replay(&mut self, id: u32) {
        self.replays.remove(&id);
    }

    // ----- art -----

    pub fn picture_game(&self, pack: &str, card: &str) -> Option<&str> {
        let (g, _) = self.packs.get(pack)?;
        (g.manifest.art != "own-faces" && g.card(card).is_some() && valid_id(card))
            .then_some(&g.manifest.game)
    }

    /// Local art for a card, read from the player's own folder, only when the pack declares an art
    /// source other than our own faces. Returns a `data:` URL, or `None` if there is no usable file.
    /// Nothing is uploaded or copied anywhere.
    pub fn card_art(&self, pack_id: &str, folder: &str, card_id: &str) -> Result<Option<String>, String> {
        let (g, _) = self.packs.get(pack_id).ok_or_else(|| format!("pack `{pack_id}` is not loaded"))?;
        if g.manifest.art == "own-faces" || g.card(card_id).is_none() || !valid_id(card_id) {
            return Ok(None);
        }
        let dirs = self.art_dirs(pack_id, folder)?;
        Self::picture_in(&dirs, card_id)
    }

    /// The desktop shell resolves its ordered, application-owned sources first.
    pub fn picture_in(dirs: &[PathBuf], card_id: &str) -> Result<Option<String>, String> {
        if let Some(p) = art::image_path(dirs, card_id) {
            let mime = match p.extension().and_then(|ext| ext.to_str()) {
                Some("png") => "image/png",
                Some("webp") => "image/webp",
                _ => "image/jpeg",
            };
            let bytes = files::read_capped(&p, MAX_ART_BYTES)?;
            let ok = match mime {
                "image/png" => bytes.starts_with(&[0x89, b'P', b'N', b'G']),
                "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
                _ => bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
            };
            if !ok {
                return Err(format!("`{}` is not a real {mime} image", p.display()));
            }
            return Ok(Some(format!("data:{mime};base64,{}", b64::encode(&bytes))));
        }
        Ok(None)
    }
}

/// Plays the first `steps` choices of `replay` on a fresh game and describes each one for `seat`, the same way live play does
/// (a rules-family game also gets its first deal line). Returns the state reached and the lines.
fn log_through(game: &Arc<Game>, replay: &Replay, steps: usize, seat: usize, names: &[String]) -> Result<(State, Vec<LogEntry>), String> {
    let mut st = State::new(game.clone(), replay.seed, &replay.decks).map_err(|e| e.to_string())?;
    let family = st.family_name().is_some();
    let mut log = if family { describe::describe_start(&st, names) } else { Vec::new() };
    for (index, c) in replay.choices[..steps].iter().enumerate() {
        let who = st.decision_maker().ok_or("replay ended early")?;
        if family {
            let before = st.view(seat);
            replay.apply_step(&mut st, index).map_err(|e| e.to_string())?;
            log.extend(describe::describe_family(who, &before, c, &st.view(seat), names));
            continue;
        }
        let pre = st.observe(seat);
        let decision = st.public_decision();
        let places = (decision == Some("taken")).then(|| st.card_places());
        replay.apply_step(&mut st, index).map_err(|e| e.to_string())?;
        let post = st.view(seat);
        let moves = places.map(|before| moves::moves_between(&before, &st.card_places(), &pre.view, &post)).unwrap_or_default();
        log.push(LogEntry { seat: who, text: describe::describe(game, who, &pre, &post, c, decision, &moves) });
    }
    Ok((st, log))
}

/// The event log of the game so far as `seat` saw it, rebuilt from the recorded choices. A resumed game shows the same log
/// live play had; `names` are the seat names the log uses (a rules-family game).
pub fn rebuild_log(state: &State, seat: usize, names: &[String]) -> Result<Vec<LogEntry>, String> {
    let replay = state.replay();
    let steps = replay.choices.len();
    log_through(state.game(), &replay, steps, seat, names).map(|(_, log)| log)
}

fn trigger_name(t: tcggym_engine::catalog::Trigger) -> &'static str {
    t.name()
}

fn op_symbol(op: tcggym_engine::catalog::Op) -> &'static str {
    use tcggym_engine::catalog::Op;
    match op {
        Op::Lt => "<",
        Op::Le => "<=",
        Op::Eq => "=",
        Op::Ge => ">=",
        Op::Gt => ">",
        Op::Ne => "!=",
    }
}

/// A card filter in words, for the interface ("trait Spark, kind unit, cost <= 3"). Empty when it tests nothing.
fn filter_words(rs: &tcggym_engine::catalog::Ruleset, f: &tcggym_engine::catalog::Filter) -> String {
    use tcggym_engine::catalog::Op;
    let mut out: Vec<String> = Vec::new();
    if let Some(k) = f.kind {
        let mut ks = vec![rs.kinds[k].name.clone()];
        ks.extend(f.extra_kinds.iter().map(|&k| rs.kinds[k].name.clone()));
        out.push(format!("kind {}", ks.join(" or ")));
    }
    let tags = |label: &str, t: &tcggym_engine::catalog::TagTest, out: &mut Vec<String>| {
        if !t.any.is_empty() {
            out.push(format!("{label} {}", t.any.join(" or ")));
        }
        if !t.all.is_empty() {
            out.push(format!("{label} {}", t.all.join(" and ")));
        }
        if !t.not.is_empty() {
            out.push(format!("not {label} {}", t.not.join(" or ")));
        }
    };
    tags("trait", &f.traits, &mut out);
    tags("colour", &f.colors, &mut out);
    tags("name", &f.names, &mut out);
    tags("attribute", &f.attributes, &mut out);
    if !f.name_contains.is_empty() {
        out.push(format!("name contains {}", f.name_contains.join(" or ")));
    }
    if !f.trait_contains.is_empty() {
        out.push(format!("type contains {}", f.trait_contains.join(" or ")));
    }
    if f.exclude_source {
        out.push("other than this card".into());
    }
    if f.only_source {
        out.push("this card".into());
    }
    if let Some(n) = f.no_text {
        out.push(if n { "no text".into() } else { "with text".into() });
    }
    if let Some(m) = f.multicolored {
        out.push(if m { "multicolored".into() } else { "one colour or none".into() });
    }
    for (t, has) in &f.has_trigger {
        out.push(format!("{} {} effect", if *has { "with an" } else { "without an" }, t.name()));
    }
    for (s, op, v) in &f.stats {
        let sym = match op {
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Eq => "=",
            Op::Ge => ">=",
            Op::Gt => ">",
            Op::Ne => "!=",
        };
        out.push(format!("{} {sym} {v}", rs.stats[*s]));
    }
    for (s, op, v) in &f.base_stats {
        out.push(format!("base {} {} {v}", rs.stats[*s], op_symbol(*op)));
    }
    for (s, op, _) in &f.stat_vs {
        out.push(format!("{} {} a count", rs.stats[*s], op_symbol(*op)));
    }
    if let Some(r) = f.rested {
        out.push(if r { "rested".into() } else { "ready".into() });
    }
    if let Some(a) = f.attached {
        out.push(if a { "with attached cards".into() } else { "without attached cards".into() });
    }
    let names = |v: &[usize], sep: &str| v.iter().map(|&i| rs.flags[i].name.clone()).collect::<Vec<_>>().join(sep);
    if !f.flags.any.is_empty() {
        out.push(format!("has {}", names(&f.flags.any, " or ")));
    }
    if !f.flags.all.is_empty() {
        out.push(format!("has {}", names(&f.flags.all, " and ")));
    }
    if !f.flags.not.is_empty() {
        out.push(format!("lacks {}", names(&f.flags.not, " or ")));
    }
    out.join(", ")
}

/// The cost of an effect for the interface: `kind` and the first part's numbers as before, plus the card filter of a
/// discard and (for several costs) every part in `parts`.
fn cost_info(rs: &tcggym_engine::catalog::Ruleset, k: &tcggym_engine::catalog::Cost) -> CostInfo {
    use tcggym_engine::catalog::Cost;
    let simple = |counter: String, amount: i64, kind: &str| CostInfo { counter, amount, kind: kind.into(), filter: String::new(), parts: Vec::new() };
    match k {
        Cost::Counter { counter, amount } => simple(rs.counters[*counter].name.clone(), *amount, "counter"),
        Cost::Rest { zone, amount } => simple(rs.zones[*zone].name.clone(), *amount, "rest"),
        Cost::Discard { count, filter } => {
            let mut c = simple(rs.zones[rs.roles.hand].name.clone(), *count as i64, "discard");
            c.filter = filter_words(rs, filter);
            c
        }
        Cost::RestSelf => simple(String::new(), 1, "tire-self"),
        Cost::ReturnAttached { amount } => simple(String::new(), *amount, "return"),
        Cost::ReturnResources { amount } => simple(String::new(), *amount, "return"),
        // the player chooses the cards; `filter` says "or more" when more may be returned
        Cost::ReturnChosen { count, or_more } => {
            let mut c = simple(String::new(), *count as i64, "return-chosen");
            if *or_more {
                c.filter = "or more".into();
            }
            c
        }
        Cost::ReturnActiveResources { amount } => simple(String::new(), *amount, "return-active"),
        Cost::DetachChosen { count } => simple(String::new(), *count as i64, "detach-chosen"),
        Cost::MoveSelf { to, .. } => simple(rs.zones[*to].name.clone(), 1, "move-self"),
        Cost::AllBufferCards { to, nonempty } => {
            let mut c = simple(rs.zones[*to].name.clone(), 0, "buffer-all");
            c.filter = if *nonempty { "at least one" } else { "all" }.into();
            c
        }
        Cost::Mill { count } => simple(rs.zones[rs.roles.library].name.clone(), *count as i64, "mill"),
        // `counter` names the end the cards are turned at ("top", "bottom" or "top-or-bottom": the player is asked)
        Cost::TurnBuffer { count, up, from } => {
            let end = match from {
                tcggym_engine::catalog::BufferEnd::Top => "top",
                tcggym_engine::catalog::BufferEnd::Bottom => "bottom",
                tcggym_engine::catalog::BufferEnd::Either => "top-or-bottom",
            };
            let mut c = simple(end.into(), *count as i64, "turn-buffer");
            c.filter = if *up { "face-up" } else { "face-down" }.into();
            c
        }
        Cost::BufferCards { count, from, to } => {
            let mut c = simple(rs.zones[*to].name.clone(), *count as i64, "buffer-cards");
            c.filter = match from {
                tcggym_engine::catalog::BufferEnd::Top => "top",
                tcggym_engine::catalog::BufferEnd::Bottom => "bottom",
                tcggym_engine::catalog::BufferEnd::Either => "top or bottom",
            }
            .into();
            c
        }
        Cost::Choose { block, count, .. } => {
            use tcggym_engine::catalog::Block;
            // `counter` says what is done to the chosen cards: `remove`, `rest`, `reveal`, `bonus`, `move:<zone>` or `give:<n>`.
            let what = match &**block {
                Block::Remove { .. } => "remove".to_string(),
                Block::SetRest { .. } => "rest".to_string(),
                Block::Reveal { .. } => "reveal".to_string(),
                Block::Bonus { stat, amount, .. } => format!("bonus:{}:{amount}", rs.stats[*stat]),
                Block::Move { to, .. } => format!("move:{}", rs.zones[*to].name),
                Block::TurnFace { up, .. } => if *up { "turn-face-up" } else { "turn-face-down" }.to_string(),
                // giving active pool cards to the chosen units: `give:<cards per unit>`
                Block::Give { count, .. } => format!("give:{count}"),
                _ => String::new(),
            };
            let mut c = simple(what, *count as i64, "choose");
            if let Some(sel) = block.selector() {
                c.filter = filter_words(rs, &sel.filter);
            }
            c
        }
        Cost::Multi(v) => {
            let parts: Vec<CostInfo> = v.iter().map(|c| cost_info(rs, c)).collect();
            let mut first = parts.first().cloned().unwrap_or_else(|| simple(String::new(), 0, "multi"));
            first.kind = format!("multi:{}", parts.iter().map(|c| c.kind.clone()).collect::<Vec<_>>().join("+"));
            first.parts = parts;
            first
        }
        // alternatives: `either:<kind>|<kind>`, each alternative in `parts`
        Cost::Either(v) => {
            let parts: Vec<CostInfo> = v.iter().map(|c| cost_info(rs, c)).collect();
            let mut first = simple(String::new(), 0, "either");
            first.kind = format!("either:{}", parts.iter().map(|c| c.kind.clone()).collect::<Vec<_>>().join("|"));
            first.parts = parts;
            first
        }
    }
}

pub fn pack_info(g: &Game, bundled: bool) -> PackInfo {
    use tcggym_engine::catalog::Visibility;
    let rs = &g.ruleset;
    let support = support_report(g);
    PackInfo {
        online_rooms: g.supports_online_rooms(),
        supports_rewind: g.supports_online_rooms() && g.supports_rewind(),
        life_tiebreaks: g.uses_life_tiebreaks(),
        pack_id: g.manifest.pack_id.clone(),
        pack_version: g.manifest.pack_version.clone(),
        game: g.manifest.game.clone(),
        title: g.manifest.title.clone(),
        unofficial: g.manifest.unofficial,
        rules_markdown: (bundled && g.manifest.pack_id == "gin-rummy").then(|| GIN_RUMMY_RULES.to_string()),
        ruleset_id: rs.id.clone(),
        ruleset_version: rs.version.clone(),
        rules_source: g.manifest.rules_source.clone(),
        license: g.manifest.license.clone(),
        art: g.manifest.art.clone(),
        bundled: bundled,
        family: g.family_name().map(str::to_string),
        players: rs.players,
        stats: rs.stats.clone(),
        zones: rs
            .zones
            .iter()
            .map(|z| ZoneInfo {
                name: z.name.clone(),
                visibility: match z.visibility {
                    Visibility::Owner => "owner",
                    Visibility::Public => "public",
                    Visibility::Hidden => "hidden",
                }
                .into(),
                capacity: z.capacity,
            })
            .collect(),
        counters: rs.counters.iter().map(|c| CounterInfo { name: c.name.clone(), initial: c.initial, max: c.max }).collect(),
        roles: RolesInfo {
            library: rs.zones[rs.roles.library].name.clone(),
            hand: rs.zones[rs.roles.hand].name.clone(),
            trash: rs.zones[rs.roles.trash].name.clone(),
            board: rs.zones[rs.roles.board].name.clone(),
            primary_unit: rs.roles.primary_unit.map(|z| rs.zones[z].name.clone()),
            resource_deck: rs.roles.resource_deck.map(|z| rs.zones[z].name.clone()),
            support_zone: rs.roles.support_zone.map(|z| rs.zones[z].name.clone()),
        },
        kinds: rs.kinds.iter().map(|k| KindInfo { name: k.name.clone(), play_to: rs.zones[k.play_to].name.clone() }).collect(),
        phases: rs.phases.iter().map(|p| p.name.clone()).collect(),
        deck_min: rs.deck_rules.min_size,
        deck_max: rs.deck_rules.max_size,
        max_copies: rs.deck_rules.max_copies,
        turn_limit: rs.turn_limit.turns,
        damage_zone: rs.damage_zone.map(|z| rs.zones[z].name.clone()),
        attach: rs.attach.and_then(|i| match &rs.actions[i] {
            tcggym_engine::catalog::ActionDef::Attach { pool, stat, bonus, max_per_unit, rules, .. } => Some(AttachInfo {
                pool: rs.zones[*pool].name.clone(),
                stat: rs.stats[*stat].clone(),
                bonus: *bonus,
                max_per_unit: *max_per_unit,
                owner_turn_only: rules.owner_turn_only,
            }),
            _ => None,
        }),
        windows: rs
            .windows
            .iter()
            .map(|w| WindowInfo {
                name: w.name.clone(),
                redirect: w.redirect.as_ref().map(|r| RedirectInfo { rest: r.rest, limit: r.limit }),
                counter: w.counter.is_some(),
                responders: match w.responders {
                    tcggym_engine::catalog::Responders::Actor => "actor",
                    tcggym_engine::catalog::Responders::Defender => "defender",
                    tcggym_engine::catalog::Responders::Opponents => "opponents",
                }
                .into(),
                skipped_by_unblockable: w.skip_if_unblockable,
                nested: w.nested.is_some(),
            })
            .collect(),
        flags: rs
            .flags
            .iter()
            .map(|f| FlagInfo {
                name: f.name.clone(),
                meaning: match f.meaning {
                    tcggym_engine::catalog::FlagMeaning::Haste => "haste",
                    tcggym_engine::catalog::FlagMeaning::Unblockable => "unblockable",
                    tcggym_engine::catalog::FlagMeaning::DoubleHit => "double-hit",
                    tcggym_engine::catalog::FlagMeaning::DiscardDamageCards => "discard-damage-cards",
                    tcggym_engine::catalog::FlagMeaning::CannotAttack => "cannot-attack",
                    tcggym_engine::catalog::FlagMeaning::CannotBlock => "cannot-block",
                    tcggym_engine::catalog::FlagMeaning::CannotBeDestroyedInBattle => "cannot-be-destroyed-in-battle",
                    tcggym_engine::catalog::FlagMeaning::CannotBeDestroyedByEffects => "cannot-be-destroyed-by-effects",
                    tcggym_engine::catalog::FlagMeaning::CannotBeTargeted => "cannot-be-targeted",
                    tcggym_engine::catalog::FlagMeaning::HasteUnits => "haste-units",
                    tcggym_engine::catalog::FlagMeaning::AttackAnyUnit => "attack-any-unit",
                    tcggym_engine::catalog::FlagMeaning::Keyword => "keyword",
                    tcggym_engine::catalog::FlagMeaning::SkipRefresh => "skip-refresh",
                    tcggym_engine::catalog::FlagMeaning::CannotBeDestroyedByOpponentEffects => "cannot-be-destroyed-by-opponent-effects",
                    tcggym_engine::catalog::FlagMeaning::CannotLeaveByOpponentEffects => "cannot-leave-by-opponent-effects",
                    tcggym_engine::catalog::FlagMeaning::CannotBeRested => "cannot-be-rested",
                    tcggym_engine::catalog::FlagMeaning::CannotBeRestedByOpponentEffects => "cannot-be-rested-by-opponent-effects",
                    tcggym_engine::catalog::FlagMeaning::EffectsNegated => "effects-negated",
                    tcggym_engine::catalog::FlagMeaning::NoPlayByEffect => "no-play-by-effect",
                    tcggym_engine::catalog::FlagMeaning::Attribute => "attribute",
                    tcggym_engine::catalog::FlagMeaning::AttackCost => "attack-cost",
                }
                .into(),
            })
            .collect(),
        layout: g.layout.clone(),
        card_face: g.card_face.clone(),
        art_source: g.art_source.as_ref().map(|a| dto::ArtSourceInfo { title: a.title.clone(), notice: a.notice.clone(), extension: a.extension.as_str().into(), max_bytes_per_image: a.max_image_bytes() }),
        secret_decks: rs.secret_decks,
        replace_on_play: rs.replace_on_play.map(|z| rs.zones[z].name.clone()),
        formats: g.formats.iter().map(|f| crate::dto::FormatInfo {
            name: f.name.clone(),
            allow_preview: f.allow_preview,
            block_errors: g.cards.iter().filter_map(|c| f.block_error(c).map(|reason| (c.id.clone(), reason))).collect(),
            effective_on: f.effective_on.clone(), restricted: f.restricted.clone(), rules_version: f.rules_version.clone(),
            id: f.id.clone(), version: f.version.clone(), banned: f.banned.clone(), banned_pairs: f.banned_pairs.clone(),
            beta: f.beta, notes: f.notes.clone(),
            resource_variants: f.resource_variants.iter().map(|v| crate::dto::ResourceVariantInfo { card: g.cards[v.card].id.clone(), kind: rs.kinds[v.kind].name.clone(), copies: v.copies }).collect(),
        }).collect(),
        decks: g
            .decks
            .iter()
            .map(|d| {
                let mut counts: BTreeMap<String, u32> = BTreeMap::new();
                for &c in &d.cards {
                    *counts.entry(g.cards[c].id.clone()).or_default() += 1;
                }
                DeckInfo { id: d.id.clone(), name: d.name.clone(), size: d.cards.len(), cards: counts.into_iter().collect() }
            })
            .collect(),
        cards: g
            .cards
            .iter()
            .zip(&support)
            .map(|(c, s)| CardInfo {
                id: c.id.clone(),
                name: c.name.clone(),
                kind: rs.kinds[c.kind].name.clone(),
                stats: rs.stats.iter().cloned().zip(c.stats.iter().copied()).collect(),
                text: c.text.clone(),
                colors: c.colors.clone(),
                traits: c.traits.clone(),
                rarity: c.rarity.clone(),
                block: c.block.clone(),
                attribute: c.attribute.clone(),
                response_only: c.is_response_only(),
                support: SupportInfo { status: support_name(s.status).into(), missing: s.missing.clone(), reopened: s.reopened },
                effects: c
                    .effects
                    .iter()
                    .map(|e| EffectInfo {
                        owner_turn: e.conditions.iter().find_map(|cond| match cond {
                            tcggym_engine::catalog::Cond::Turn { mine } => Some(*mine),
                            _ => None,
                        }),
                        trigger: trigger_name(e.trigger).into(),
                        optional: e.optional,
                        steps: if g.manifest.game == "onepiece" { effect_preview::steps(rs, &e.actions) } else { Vec::new() },
                        cost: e.cost.as_ref().map(|k| cost_info(rs, k)),
                        once: e.once.map(|o| match o {
                            tcggym_engine::catalog::OnceScope::Card => "card".to_string(),
                            tcggym_engine::catalog::OnceScope::Name => "name".to_string(),
                        }),
                        when_side: e.when.as_ref().map(|f| {
                            match f.side {
                                tcggym_engine::catalog::Side::SelfSide => "self",
                                tcggym_engine::catalog::Side::Opponent => "opponent",
                                tcggym_engine::catalog::Side::Any => "any",
                            }
                            .to_string()
                        }),
                        when: e.when.as_ref().map(|f| filter_words(rs, f)),
                    })
                    .collect(),
                flags: c.flags.iter().map(|&f| rs.flags[f].name.clone()).collect(),
                continuous: c.continuous.len(),
                preview: c.preview,
                attach_bonus: c.attach_bonus,
                supplied_by: c.supplied_by.clone(),
                resource_first: c.resource_first,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_gin;
