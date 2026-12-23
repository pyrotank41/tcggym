//! App-owned game modes. The engine still validates the deck, chooses the next decision
//! maker, applies every move and constructs the only observation sent to the player.
#[path = "../../../../crates/tcggym-app/src/describe.rs"]
mod describe;
#[path = "../../../../crates/tcggym-app/src/moves.rs"]
mod moves;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use tcggym_app::{App, dto::*};
use tcggym_engine::{
    EndReason, Game, Replay, Rng, State, StateSave,
    state::{AttackTarget, Choice},
};

pub const HUB_ID: u32 = 1 << 31;
type Result<T> = std::result::Result<T, String>;
type Files = Vec<(String, String)>;

#[derive(Clone, Deserialize, Serialize)]
pub struct DeckInput {
    id: String,
    name: String,
    cards: Vec<(String, u32)>,
}
impl DeckInput {
    fn file(&self, format: Option<&str>) -> Result<Value> {
        if !valid_id(&self.id)
            || !self.id.starts_with("local-")
            || self.name.trim().is_empty()
            || self.name.chars().count() > 80
            || self.name.chars().any(char::is_control)
        {
            return Err("Choose a valid name for your deck.".into());
        }
        Ok(
            json!({"id": self.id, "name": self.name, "format": format, "cards": self.cards.iter().map(|(id, count)| json!({"id": id, "count": count})).collect::<Vec<_>>()}),
        )
    }
}

/// `Friend`: pass and play on one computer, with a private handover screen between seats.
/// `Solo`: one person plays both seats. No handover: the view follows the seat that decides. Undo works.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Mode {
    /// Saves from before modes were recorded are games against the program.
    #[default]
    Program,
    Friend,
    Ranked,
    Solo,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Program => "program",
            Mode::Friend => "friend",
            Mode::Ranked => "ranked",
            Mode::Solo => "solo",
        }
    }

    /// Both seats are played on this computer.
    fn local(self) -> bool {
        matches!(self, Mode::Friend | Mode::Solo)
    }
}

/// Longest seat name for a game on this computer.
const NAME_CHARS: usize = 24;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Level {
    Rookie,
    Regular,
    Challenger,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Rookie => "rookie",
            Level::Regular => "regular",
            Level::Challenger => "challenger",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Options {
    match_id: String,
    #[serde(default)]
    mode: Mode,
    level: Level,
    custom_decks: Vec<DeckInput>,
    #[serde(default)]
    format: Option<String>,
    /// Seat names for games on this computer, in seat order. Empty: "Player N". Older saves have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    player_names: Vec<String>,
}

impl Options {
    /// Trims the seat names and refuses names a list or a log could not show.
    fn check_names(&mut self, players: usize) -> Result<()> {
        if self.player_names.len() > players {
            return Err("There are more names than players.".into());
        }
        for name in &mut self.player_names {
            let trimmed = name.trim();
            if trimmed.chars().count() > NAME_CHARS || trimmed.chars().any(char::is_control) {
                return Err(format!("Choose a player name of at most {NAME_CHARS} letters."));
            }
            *name = trimmed.to_owned();
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Request {
    pub pack_id: String,
    decks: Vec<String>,
    human_seat: usize,
    #[serde(default)]
    seed: Option<String>,
    hub: Options,
}

impl Request {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn match_id(&self) -> &str { &self.hub.match_id }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn rematch(&self, id: String) -> Self {
        let mut next = self.clone();
        next.hub.match_id = id;
        next.seed = None;
        next
    }

    pub fn is_program(&self) -> bool {
        self.hub.mode == Mode::Program
    }

    /// Practice games keep undo points: against the program, and solo.
    #[cfg(not(target_arch = "wasm32"))]
    fn allows_undo(&self) -> bool {
        matches!(self.hub.mode, Mode::Program | Mode::Solo)
    }
}

struct Pack {
    files: Files,
    game: Arc<Game>,
}

struct Session {
    request: Request,
    catalog_hash: String,
    state: State,
    viewer: usize,
    handover: bool,
    conceded: bool,
    #[cfg(not(target_arch = "wasm32"))]
    checkpoints: Vec<(String, StateSave)>,
}

#[derive(Serialize, Deserialize)]
pub struct Saved {
    request: Request,
    state: StateSave,
    viewer: usize,
    /// How the save is named in a list (game, players, progress). Older saves have none.
    #[serde(default)]
    label: Option<ListingLabel>,
    /// The format played (its own or the game's official one) and each seat's leader, for Continue.
    /// Older saves have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leaders: Option<Vec<Option<String>>>,
}

#[derive(Serialize, Deserialize)]
pub struct Archive {
    pub hub_replay: u8,
    request: Request,
    replay: Replay,
    conceded_by: Option<usize>,
    /// How the replay is named in a list (game, players, result). Older replays have none.
    #[serde(default)]
    label: Option<ListingLabel>,
}

struct ReplayView {
    conceded: bool,
    seed: u64,
    decks: Vec<String>,
    inner: u32,
    catalog_id: String,
    catalog_hash: String,
}

pub struct Hub {
    packs: BTreeMap<String, Pack>,
    versions: BTreeMap<(String, String), Pack>,
    games: BTreeMap<u32, Session>,
    replays: BTreeMap<u32, ReplayView>,
    next: u32,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            packs: BTreeMap::new(),
            versions: BTreeMap::new(),
            games: BTreeMap::new(),
            replays: BTreeMap::new(),
            next: HUB_ID,
        }
    }
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn public_files(source: &PackSource) -> Option<Files> {
    let files = match source {
        PackSource::Onepiece if !tcggym_app::ONEPIECE_FILES.is_empty() => tcggym_app::ONEPIECE_FILES,
        PackSource::GinRummy => tcggym_app::GIN_RUMMY_FILES,
        _ => return None,
    };
    Some(
        files
            .iter()
            .map(|(name, text)| (name.to_string(), text.to_string()))
            .collect(),
    )
}

fn leader_kind(game: &Game) -> Option<usize> {
    let zone = game.ruleset.roles.primary_unit?;
    game.ruleset
        .kinds
        .iter()
        .position(|kind| kind.start_zone == Some(zone))
}

pub fn decorate(info: PackInfo, files: &[(String, String)]) -> Value {
    let mut out = serde_json::to_value(info).expect("pack info serializes");
    let official = files
        .iter()
        .find(|(name, _)| name == "ruleset/ruleset.json")
        .and_then(|(_, body)| serde_json::from_str::<Value>(body).ok())
        .and_then(|rules| {
            rules["deck_rules"]["default_format"]
                .as_str()
                .map(str::to_owned)
        });
    let pinned = official.as_ref().is_some_and(|id| {
        files
            .iter()
            .find(|(name, _)| name == &format!("formats/{id}.json"))
            .and_then(|(_, body)| serde_json::from_str::<Value>(body).ok())
            .is_some_and(|format| {
                format["rules_version"].is_string() && format["rules_sha256"].is_string()
            })
    });
    out["official_format"] = json!(official);
    out["official_rules"] = json!(pinned);
    out
}

impl Pack {
    fn new(files: Files) -> Result<Self> {
        let game = Arc::new(Game::load(&files).map_err(|e| e.to_string())?);
        Ok(Self { files, game })
    }

    fn overlay(
        &self,
        decks: &[DeckInput],
        format: Option<&str>,
        selected: &[String],
        force_default: bool,
    ) -> Result<Option<Files>> {
        if decks.is_empty() && format.is_none() && !force_default {
            return Ok(None);
        }
        if decks.len() > self.game.ruleset.players
            || format.is_some_and(|id| !self.game.formats.iter().any(|f| f.id == id))
        {
            return Err("Choose a format and decks from this pack.".into());
        }
        let mut files = self.files.clone();
        let mut changes = Vec::<(String, String)>::new();
        let mut ids = BTreeSet::new();
        for d in decks {
            if self.game.deck_index(&d.id).is_some() || !ids.insert(&d.id) {
                return Err("Two decks share the same ID.".into());
            }
            changes.push((format!("decks/{}.json", d.id), d.file(format)?.to_string()));
        }
        if format.is_some() || force_default {
            for (path, text) in &mut files {
                if !path.starts_with("decks/") {
                    continue;
                }
                let mut d: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
                if d["id"]
                    .as_str()
                    .is_some_and(|id| selected.iter().any(|x| x == id))
                    && d["format"].as_str() != format
                {
                    d["format"] = json!(format);
                    *text = d.to_string();
                    changes.push((path.clone(), text.clone()));
                }
            }
        }
        if changes.is_empty() {
            return Ok(None);
        }
        changes.sort_unstable();
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in self
            .game
            .pack_hash
            .bytes()
            .chain(serde_json::to_vec(&changes).map_err(|e| e.to_string())?)
        {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
        let (_, manifest) = files
            .iter_mut()
            .find(|(path, _)| path == "manifest.json")
            .ok_or("The pack has no manifest.")?;
        let mut m: Value = serde_json::from_str(manifest).map_err(|e| e.to_string())?;
        m["pack_id"] = json!(format!("hub-pack-{hash:016x}"));
        *manifest = m.to_string();
        for (path, body) in changes {
            if !files.iter().any(|(p, _)| p == &path) {
                files.push((path, body));
            }
        }
        Ok(Some(files))
    }

    fn game_for(&self, req: &Request) -> Result<Arc<Game>> {
        match self.overlay(
            &req.hub.custom_decks,
            req.hub.format.as_deref(),
            &req.decks,
            req.hub.mode == Mode::Ranked,
        )? {
            Some(files) => Ok(Arc::new(Game::load(&files).map_err(|e| e.to_string())?)),
            None => Ok(self.game.clone()),
        }
    }
}

impl Hub {
    fn id(&mut self) -> u32 {
        let id = self.next;
        self.next += 1;
        id
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn retain(&mut self, files: Files) -> Result<Arc<Game>> {
        let pack = Pack::new(files)?;
        let game = pack.game.clone();
        self.versions.insert((game.manifest.pack_id.clone(), game.manifest.pack_version.clone()), pack);
        Ok(game)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn forget_cards(&mut self) {
        // Card data (official or community) is retained again from disk; rules versions stay.
        self.versions.retain(|(id, version), _| id != "onepiece-ruleset" || !version.contains('+'));
    }

    fn recorded(&self, id: &str, version: &str) -> Result<&Pack> {
        self.versions.get(&(id.to_owned(), version.to_owned()))
            .or_else(|| self.packs.get(id).filter(|p| p.game.manifest.pack_version == version))
            .ok_or_else(|| {
                // A pre-release (`0.1.2-beta.1`) is a Preview cards (beta) version of the rules.
                if version.split('+').next().is_some_and(|v| v.contains('-')) {
                    format!("This match needs game version {version}, a Preview cards (beta) version that is not on this computer. Turn on Beta rules in Game settings and check for updates.")
                } else {
                    format!("This match needs game version {version}.")
                }
            })
    }

    /// Every retained version of a game, with its files.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn retained(&self, id: &str) -> impl Iterator<Item = (&str, &[(String, String)])> {
        self.versions
            .iter()
            .filter(move |((pack, _), _)| pack == id)
            .map(|((_, version), pack)| (version.as_str(), pack.files.as_slice()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn version_files(&self, id: &str, version: &str) -> Result<&[(String, String)]> {
        Ok(&self.recorded(id, version)?.files)
    }

    pub fn unload_pack(&mut self, id: &str) {
        self.packs.remove(id);
        self.versions.retain(|(pack, _), _| pack != id);
    }

    pub fn install(&mut self, files: Files) -> Result<()> {
        let pack = Pack::new(files)?;
        self.packs.insert(pack.game.manifest.pack_id.clone(), pack);
        Ok(())
    }

    fn pack(&self, id: &str) -> Result<&Pack> {
        self.packs
            .get(id)
            .ok_or_else(|| format!("Load pack `{id}` first."))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn catalog(&self, id: &str) -> Result<Arc<Game>> {
        Ok(self.pack(id)?.game.clone())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn catalog_files(&self, id: &str) -> Result<&[(String, String)]> {
        Ok(&self.pack(id)?.files)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn recorded_info(&self, id: &str, version: Option<&str>, handover: Option<u32>) -> Option<Value> {
        let version = version.or_else(|| {
            let session = self.games.get(&handover?)?;
            Some(session.state.game().manifest.pack_version.as_str())
        })?;
        let pack = self.versions.get(&(id.into(), version.into()))?;
        Some(decorate(tcggym_app::pack_info(&pack.game, true), &pack.files))
    }

    pub fn decorate(&self, info: PackInfo) -> Value {
        match self.packs.get(&info.pack_id) {
            Some(pack) => decorate(info, &pack.files),
            None => serde_json::to_value(info).expect("pack info serializes"),
        }
    }

    pub fn rules(&self, id: &str) -> Result<Value> {
        let pack = self.pack(id)?;
        let game = &pack.game;
        let rs = &game.ruleset;
        let rules = &rs.deck_rules;
        let format = rules
            .default_format
            .as_ref()
            .and_then(|id| game.formats.iter().find(|f| &f.id == id));
        let banned: BTreeSet<&str> = rules
            .banned
            .iter()
            .chain(format.into_iter().flat_map(|f| f.banned.iter()))
            .map(String::as_str)
            .collect();
        let kinds = rules.kind_limits.iter().map(|l| json!({"kind": rs.kinds[l.kind].name, "min": l.min, "max": l.max, "max_copies": l.max_copies})).collect::<Vec<_>>();
        let mut fixed = Vec::new();
        for limit in &rules.kind_limits {
            if rs.roles.resource_deck.is_none()
                || rs.kinds[limit.kind].start_zone != rs.roles.resource_deck
                || limit.min == 0
                || limit.min != limit.max
            {
                continue;
            }
            let candidates = game
                .cards
                .iter()
                .filter(|c| {
                    // a format's resource variant (added by the format, never listed) is not a deck card
                    c.kind == limit.kind && c.needs.is_empty() && c.supplied_by.is_none() && !banned.contains(c.id.as_str())
                })
                .collect::<Vec<_>>();
            if let [only] = candidates.as_slice() {
                fixed.push((&only.id, limit.min));
            }
        }
        let leader = leader_kind(game);
        let leader_counts: BTreeMap<_, _> = game
            .cards
            .iter()
            .filter(|c| Some(c.kind) == leader && !c.rules.kind_counts.is_empty())
            .map(|c| {
                (
                    &c.id,
                    c.rules
                        .kind_counts
                        .iter()
                        .map(|(k, n)| (&rs.kinds[*k].name, *n))
                        .collect::<BTreeMap<_, _>>(),
                )
            })
            .collect();
        let sets: BTreeMap<_, _> = pack
            .files
            .iter()
            .filter_map(|(name, _)| {
                let path = name.strip_prefix("cards/")?;
                let (set, file) = path.rsplit_once('/')?;
                Some((file.strip_suffix(".json")?, set.rsplit('/').next()?))
            })
            .collect();
        let unlimited: Vec<_> = game
            .cards
            .iter()
            .filter(|card| card.any_copies)
            .map(|card| &card.id)
            .collect();
        Ok(
            json!({"leader_kind": leader.map(|k| &rs.kinds[k].name), "colors_match_leader": rules.colors_match_primary_unit,
            "base_banned": rules.banned, "copies_by_name": rules.copies_by_name, "official_format": rules.default_format, "banned": banned,
            "banned_pairs": format.map(|f| f.banned_pairs.as_slice()).unwrap_or_default(),
            "restricted": format.map(|f| f.restricted.as_slice()).unwrap_or_default(), "kinds": kinds, "fixed_cards": fixed,
            "unlimited": unlimited, "leader_counts": leader_counts, "sets": sets}),
        )
    }

    pub fn validate(&self, id: &str, deck: DeckInput, format: Option<&str>) -> Result<()> {
        let files = self
            .pack(id)?
            .overlay(&[deck], format, &[], false)?
            .ok_or("Choose a deck from this pack.")?;
        Game::load(&files).map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn start(&mut self, mut req: Request, fresh_seed: impl FnOnce() -> u64) -> Result<Value> {
        if !valid_id(&req.hub.match_id) || req.hub.match_id.len() > 60 {
            return Err("Invalid match ID.".into());
        }
        if self
            .games
            .values()
            .any(|s| s.request.hub.match_id == req.hub.match_id)
        {
            return Err("This match is already open.".into());
        }
        let pack = self.pack(&req.pack_id)?;
        req.hub.check_names(pack.game.ruleset.players)?;
        if req.hub.mode == Mode::Ranked && req.hub.format.as_ref().is_some_and(|id|
            !pack.game.formats.iter().any(|f| f.id == *id && f.effective_on.is_some())) {
            return Err("Choose a valid ranked format.".into());
        }
        let game = pack.game_for(&req)?;
        let catalog_hash = pack.game.pack_hash.clone();
        if req.human_seat >= game.ruleset.players {
            return Err("This seat does not exist.".into());
        }
        if req.hub.mode == Mode::Ranked && game.family_name().is_some() {
            return Err("Ranked is not available for this game.".into());
        }
        if req.hub.mode == Mode::Ranked && game.ruleset.players != 2 {
            return Err("Ranked is available for two-player games.".into());
        }
        let fixed = req.seed.take();
        let seed = match fixed.filter(|_| req.hub.mode != Mode::Ranked) {
            Some(seed) => seed
                .trim()
                .parse()
                .map_err(|_| "Seed must be a whole number from 0 to 18446744073709551615.")?,
            None => fresh_seed(),
        };
        let state = State::new(game, seed, &req.decks).map_err(|e| e.to_string())?;
        let handover = req.hub.mode == Mode::Friend && !state.is_over();
        // Solo shows the seat that decides; pass and play hands the computer to it first.
        let viewer = if req.hub.mode.local() && !state.is_over() {
            state.decision_maker().ok_or("No player can take a turn.")?
        } else {
            req.human_seat
        };
        let id = self.id();
        self.games.insert(
            id,
            Session {
                request: req,
                catalog_hash,
                state,
                viewer,
                handover,
                conceded: false,
                #[cfg(not(target_arch = "wasm32"))]
                checkpoints: Vec::new(),
            },
        );
        let s = self.session(id)?;
        s.update(id, s.opening_log(), vec![])
    }

    /// Whether the game is played by a built-in rules family (it keeps a single resumable save, see `persist_match`).
    pub fn is_family(&self, id: u32) -> bool {
        self.games.get(&id).is_some_and(|s| s.state.family_name().is_some())
    }

    pub fn has_live_game(&self) -> bool {
        self.games.values().any(|s| !s.over())
    }

    /// The local clock has frozen the board. Consume the game before returning
    /// any hidden cards. The caller must still check disk saves for this deal.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn finish_round(&mut self, id: u32, previous: bool) -> Result<(Archive, Vec<FinalZones>)> {
        let s = self.games.remove(&id).ok_or("No local match.")?;
        if s.state.family_name().is_some() || s.handover || s.over() {
            return Err("This match cannot be reviewed.".into());
        }
        let state = if previous {
            // The last action crossed the cutoff and included an automatic draw.
            let step = s.state.history().len().checked_sub(1).ok_or("Missing previous turn.")?;
            s.state.at_play_step(step).map_err(|e| e.to_string())?
        } else {
            s.state
        };
        let replay = state.replay();
        self.check_closed_deal(&s.request.pack_id, &replay)?;
        let archive = Archive {
            hub_replay: 1, request: s.request, replay, conceded_by: None, label: None,
        };
        Ok((archive, FinalZones::from_finished(&state)))
    }

    pub fn close(&mut self, id: u32) {
        self.games.remove(&id);
    }

    pub fn close_all(&mut self) {
        self.games.clear();
    }

    fn session(&self, id: u32) -> Result<&Session> {
        self.games.get(&id).ok_or_else(|| format!("no game {id}"))
    }

    fn session_mut(&mut self, id: u32) -> Result<&mut Session> {
        self.games
            .get_mut(&id)
            .ok_or_else(|| format!("no game {id}"))
    }

    pub fn snapshot(&self, id: u32) -> Result<Value> {
        self.session(id)?.update(id, vec![], vec![])
    }

    pub fn reveal(&mut self, id: u32) -> Result<Value> {
        let session = self.session_mut(id)?;
        if !session.handover {
            return Err("No handover is pending.".into());
        }
        session.handover = false;
        session.update(id, vec![], vec![])
    }

    pub fn choose(&mut self, id: u32, choice: Choice) -> Result<Value> {
        let s = self.session_mut(id)?;
        if s.handover || s.status() != Status::YourMove {
            return Err("It is not your move.".into());
        }
        s.play(id, choice)
    }

    pub fn revision(&self, id: u32) -> Result<usize> {
        let s = self.session(id)?;
        Ok(s.state.history().len() + usize::from(s.conceded))
    }

    pub fn program(&mut self, id: u32) -> Result<Value> {
        let s = self.session_mut(id)?;
        if s.handover || s.request.hub.mode.local() || s.status() != Status::WaitingForOpponent {
            return Err("It is not a program move.".into());
        }
        let seat = s.state.decision_maker().ok_or("The game is over.")?;
        let view = s.state.view(seat);
        let stream = s.request.hub.match_id.bytes().fold(0u64, |hash, byte| {
            hash.wrapping_mul(31).wrapping_add(u64::from(byte))
        });
        let mut rng =
            Rng::new(stream ^ (s.state.history().len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let level = s.request.hub.level;
        let legal = &view.legal_choices;
        let choice = if s.state.family_name().is_some() {
            // A built-in rules family has its own program, which reads only this seat's view. Every level plays it.
            let pick = tcggym_engine::knock_rummy_program_choice(&view);
            if legal.contains(&pick) { pick } else { *legal.first().ok_or("The program has no legal move.")? }
        } else if level == Level::Rookie || legal.len() <= 1 {
            *legal
                .get(rng.below(legal.len().max(1) as u64) as usize)
                .ok_or("The program has no legal move.")?
        } else {
            let power = |handle| {
                view.players
                    .iter()
                    .flat_map(|p| &p.zones)
                    .flat_map(|z| z.cards.iter().flatten())
                    .find(|c| c.handle == handle)
                    .and_then(|c| {
                        c.effective
                            .iter()
                            .find(|stat| stat.stat == "power")
                            .map(|stat| stat.amount)
                    })
            };
            let score = |choice: &Choice| match choice {
                Choice::Attack {
                    attacker,
                    target: AttackTarget::Unit { card },
                    ..
                } if level == Level::Challenger => {
                    if power(*attacker)
                        .zip(power(*card))
                        .is_some_and(|(a, d)| a < d)
                    {
                        -2
                    } else {
                        3
                    }
                }
                Choice::Play { .. } | Choice::Attack { .. } => 3,
                Choice::EndPhase | Choice::Pass => 0,
                _ => 1,
            };
            let best = legal
                .iter()
                .map(score)
                .max()
                .ok_or("The program has no legal move.")?;
            let preferred = legal
                .iter()
                .filter(|choice| score(choice) == best)
                .copied()
                .collect::<Vec<_>>();
            preferred[rng.below(preferred.len() as u64) as usize]
        };
        s.play(id, choice)
    }

    pub fn concede(&mut self, id: u32) -> Result<Value> {
        let s = self.session_mut(id)?;
        if s.handover || s.over() {
            return Err("This game cannot be conceded right now.".into());
        }
        s.conceded = true;
        let text = if s.state.family_name().is_some() {
            describe::concede_text(&s.names(), s.viewer)
        } else {
            "You concede.".into()
        };
        s.update(id, vec![LogEntry { seat: s.viewer, text }], vec![])
    }

    pub fn rematch(
        &mut self,
        id: u32,
        match_id: String,
        seed: impl FnOnce() -> u64,
    ) -> Result<Value> {
        let s = self.session(id)?;
        if !s.over() {
            return Err("Finish this game first.".into());
        }
        let req = &s.request;
        let hub = Options {
            match_id,
            ..req.hub.clone()
        };
        self.start(
            Request {
                pack_id: req.pack_id.clone(),
                decks: req.decks.clone(),
                human_seat: req.human_seat,
                seed: None,
                hub,
            },
            seed,
        )
    }

    pub fn save(&self, id: u32) -> Result<(Saved, SaveInfo)> {
        let s = self.session(id)?;
        if s.over() {
            return Err("Export the replay of a finished game.".into());
        }
        let request = s.request.clone();
        let saved = Saved {
            request,
            state: s.state.save(),
            viewer: s.viewer,
            label: Some(s.label(None)),
            format: s.format().cloned(),
            leaders: s.state.family_name().is_none().then(|| s.leaders()),
        };
        let info = saved.info()?;
        Ok((saved, info))
    }

    // Practice points live only on this table. Never send a StateSave to the UI.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn checkpoint(&mut self, id: u32, key: String, persist: impl FnOnce(&Saved) -> Result<()>) -> Result<SaveInfo> {
        let (saved, info) = self.save(id)?;
        let s = self.session_mut(id)?;
        if !s.request.allows_undo() || s.status() != Status::YourMove || !valid_id(&key)
            || s.checkpoints.iter().any(|(k, _)| k == &key) {
            return Err("Cannot bookmark this position.".into());
        }
        persist(&saved)?;
        let rev = saved.state.history.len();
        // A rejected move can retry this revision. Keep only its newest bookmark.
        s.checkpoints.retain(|(_, state)| state.history.len() < rev);
        s.checkpoints.push((key, saved.state));
        Ok(info)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn rewind(&mut self, id: u32, key: &str, persist: impl FnOnce(&Saved) -> Result<()>) -> Result<Value> {
        let s = self.session(id)?;
        if s.over() || !s.request.allows_undo() {
            return Err("Only an active practice match can be resumed.".into());
        }
        let index = s.checkpoints.iter().position(|(k, _)| k == key).ok_or("Unknown action.")?;
        let checkpoint = s.checkpoints[index].1.clone();
        let game = self.recorded(&s.request.pack_id, &checkpoint.pack_version)?.game_for(&s.request)?;
        let state = State::from_save(game, checkpoint.clone()).map_err(|e| e.to_string())?;
        // Solo goes back to whichever seat was deciding then.
        let viewer = if s.request.hub.mode == Mode::Solo { state.decision_maker().unwrap_or(s.viewer) } else { s.viewer };
        if state.is_over() || state.decision_maker() != Some(viewer) {
            return Err("This position is no longer playable.".into());
        }
        let saved = Saved { request: s.request.clone(), viewer, state: checkpoint, label: None, format: s.format().cloned(), leaders: None };
        persist(&saved)?;
        let s = self.session_mut(id)?;
        s.state = state;
        s.viewer = viewer;
        s.checkpoints.truncate(index + 1);
        self.snapshot(id)
    }

    pub fn restore(&mut self, saved: Saved) -> Result<Value> {
        let pack = self.recorded(&saved.request.pack_id, &saved.state.pack_version)?;
        let state = State::from_save(pack.game_for(&saved.request)?, saved.state)
            .map_err(|e| e.to_string())?;
        let catalog_hash = pack.game.pack_hash.clone();
        if !valid_id(&saved.request.hub.match_id)
            || state.is_over()
            || saved.viewer >= state.game().ruleset.players
        {
            return Err("This save has no playable seat.".into());
        }
        if self
            .games
            .values()
            .any(|s| s.request.hub.match_id == saved.request.hub.match_id && !s.over())
        {
            return Err("This game is already open.".into());
        }
        let handover = saved.request.hub.mode == Mode::Friend;
        let viewer = if saved.request.hub.mode.local() {
            state.decision_maker().ok_or("No player can take a turn.")?
        } else {
            saved.viewer
        };
        let id = self.id();
        self.games.insert(
            id,
            Session {
                request: saved.request,
                catalog_hash,
                state,
                viewer,
                handover,
                conceded: false,
                #[cfg(not(target_arch = "wasm32"))]
                checkpoints: Vec::new(),
            },
        );
        // A resumed table gets the log it had before: rebuilt from the recorded choices, as live play describes them.
        let s = self.session(id)?;
        let log = if s.handover { Vec::new() } else { s.restored_log() };
        s.update(id, log, vec![])
    }

    fn check_closed_deal(&self, pack: &str, replay: &Replay) -> Result<()> {
        if self.games.values().any(|other| {
            !other.over()
                && other.request.pack_id == pack
                && other.state.seed() == replay.seed
                && other.state.deck_names() == replay.decks
        }) {
            return Err("A match with this deal is still open.".into());
        }
        Ok(())
    }

    pub fn archive(&self, id: u32) -> Result<(Archive, ReplayListing)> {
        let s = self.session(id)?;
        if !s.over() {
            return Err("Finish the match before opening its replay.".into());
        }
        let replay = s.state.replay();
        self.check_closed_deal(&s.request.pack_id, &replay)?;
        let archive = Archive {
            hub_replay: 1,
            request: s.request.clone(),
            replay,
            conceded_by: s.conceded.then_some(s.viewer),
            label: Some(s.label(Some(s.result_text()))),
        };
        let info = archive.info()?;
        Ok((archive, info))
    }

    pub fn open_archive(&mut self, app: &mut App, archive: Archive) -> Result<ReplayInfo> {
        if archive.hub_replay != 1 {
            return Err("This replay format is unknown.".into());
        }
        let req = archive.request;
        if self.games.values().any(|s| {
            !s.over()
                && s.request.pack_id == req.pack_id
                && s.state.seed() == archive.replay.seed
                && s.state.deck_names() == archive.replay.decks
        }) {
            return Err("This match is still open.".into());
        }
        let pack = self.recorded(&req.pack_id, &archive.replay.pack_version)?;
        let files = pack.overlay(
            &req.hub.custom_decks,
            req.hub.format.as_deref(),
            &req.decks,
            req.hub.mode == Mode::Ranked,
        )?;
        let game = match files {
            Some(files) => Arc::new(Game::load(&files).map_err(|e| e.to_string())?),
            None => pack.game.clone(),
        };
        let mut info = app.open_recorded_replay(archive.replay.clone(), game)?;
        info.original_seat = Some(req.human_seat);
        let inner = info.replay_id;
        let catalog_hash = pack.game.pack_hash.clone();
        if let Some(seat) = archive.conceded_by {
            info.outcome = Some(Outcome {
                winner: (info.players == 2).then_some(1usize.saturating_sub(seat)),
                reason: OutcomeReason::Conceded,
                turn: archive.replay.final_turn,
                seed: archive.replay.seed.to_string(),
                decks: archive.replay.decks.clone(),
                conceded_by: Some(seat),
            });
        }
        let id = self.id();
        info.replay_id = id;
        info.pack_id.clone_from(&req.pack_id);
        self.replays.insert(
            id,
            ReplayView {
                conceded: archive.conceded_by.is_some(),
                seed: archive.replay.seed,
                decks: archive.replay.decks,
                inner,
                catalog_id: req.pack_id,
                catalog_hash,
            },
        );
        Ok(info)
    }

    pub fn frame(&self, app: &App, id: u32, step: usize, seat: usize) -> Result<ReplayFrame> {
        let replay = self.replays.get(&id).ok_or("No replay is open.")?;
        if self.games.values().any(|s| {
            !s.over() && s.request.pack_id == replay.catalog_id
                && s.state.seed() == replay.seed && s.state.deck_names() == replay.decks
        }) {
            return Err("This match is still open.".into());
        }
        let mut frame = app.archive_frame(replay.inner, step, seat, replay.conceded)?;
        frame.replay_id = id;
        frame.observation.pack_id.clone_from(&replay.catalog_id);
        frame.observation.pack_hash.clone_from(&replay.catalog_hash);
        Ok(frame)
    }

    pub fn close_replay(&mut self, app: &mut App, id: u32) {
        if let Some(replay) = self.replays.remove(&id) {
            app.close_replay(replay.inner);
        }
    }
}

impl Saved {
    pub fn info(&self) -> Result<SaveInfo> {
        let request = &self.request;
        if !valid_id(&request.hub.match_id) {
            return Err("Invalid match ID.".into());
        }
        let decks = request
            .decks
            .iter()
            .enumerate()
            .map(|(i, d)| {
                // Solo: both decks are the player's own. Pass and play: neither seat's deck is shown.
                if request.hub.mode == Mode::Solo || (i == self.viewer && request.hub.mode != Mode::Friend) {
                    d.clone()
                } else {
                    format!("Player {}", i + 1)
                }
            })
            .collect();
        Ok(SaveInfo {
            id: format!("hub-{}", request.hub.match_id),
            pack_id: request.pack_id.clone(),
            decks,
            human_seat: self.viewer,
            turn: self.state.turn,
            modified: None,
            label: self.label.clone(),
            mode: Some(request.hub.mode.name().into()),
            level: Some(request.hub.level.name().into()),
            format: self.format.clone().or_else(|| request.hub.format.clone()),
            leaders: self.leaders.clone(),
        })
    }
}

impl Archive {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn matches_save(&self, save: &Value) -> bool {
        // Custom decks give the engine a derived pack ID. Use the original request.
        let state = &save["state"];
        let pack = save["request"]["pack_id"].as_str()
            .or_else(|| save["pack_id"].as_str()).or_else(|| state["pack_id"].as_str());
        pack == Some(self.request.pack_id.as_str())
            && state["seed"].as_u64() == Some(self.replay.seed)
            && state["decks"] == json!(self.replay.decks)
    }

    pub fn info(&self) -> Result<ReplayListing> {
        if !valid_id(&self.request.hub.match_id) {
            return Err("Invalid match ID.".into());
        }
        Ok(ReplayListing {
            id: format!("hub-{}", self.request.hub.match_id),
            pack_id: self.request.pack_id.clone(),
            decks: self.replay.decks.clone(),
            steps: self.replay.choices.len(),
            modified: None,
            label: self.label.clone(),
        })
    }
}

impl Session {
    fn over(&self) -> bool {
        self.conceded || self.state.is_over()
    }

    fn status(&self) -> Status {
        if self.over() {
            Status::Over
        } else if self.state.decision_maker() == Some(self.viewer) {
            Status::YourMove
        } else {
            Status::WaitingForOpponent
        }
    }

    fn outcome(&self) -> Option<Outcome> {
        let (winner, reason) = if self.conceded {
            let winner = (self.state.game().ruleset.players == 2).then(|| 1 - self.viewer);
            (winner, OutcomeReason::Conceded)
        } else {
            let end = self.state.result()?;
            let reason = match &end.reason {
                EndReason::CounterLoss { counter } => OutcomeReason::CounterLoss {
                    counter: counter.clone(),
                },
                EndReason::DeckOut => OutcomeReason::DeckOut,
                EndReason::TurnLimit => OutcomeReason::TurnLimit,
                EndReason::DamageOut => OutcomeReason::DamageOut,
                EndReason::Loop => OutcomeReason::Loop,
                EndReason::Effect => OutcomeReason::Effect,
                EndReason::Score => OutcomeReason::Score,
            };
            (end.winner, reason)
        };
        Some(Outcome {
            winner,
            reason,
            turn: self.state.turn(),
            seed: self.state.seed().to_string(),
            decks: self.request.decks.clone(),
            conceded_by: self.conceded.then_some(self.viewer),
        })
    }

    /// The seat names a rules-family log and list use: `You` and `Built-in program` against the program, otherwise
    /// `Player 1` and `Player 2`, or the names given for a game on this computer.
    fn names(&self) -> Vec<String> {
        let hub = &self.request.hub;
        let you = (!hub.mode.local()).then_some(self.viewer);
        let mut names = describe::family_names(self.state.game().ruleset.players, you);
        if hub.mode.local() {
            for (name, given) in names.iter_mut().zip(&hub.player_names) {
                if !given.is_empty() {
                    name.clone_from(given);
                }
            }
        }
        names
    }

    /// The format played: the match's own, or the game's official one.
    fn format(&self) -> Option<&String> {
        self.request.hub.format.as_ref().or(self.state.game().ruleset.deck_rules.default_format.as_ref())
    }

    /// Each seat's leader name (face up from the start), in seat order.
    fn leaders(&self) -> Vec<Option<String>> {
        let g = self.state.game();
        let kind = leader_kind(g);
        self.request
            .decks
            .iter()
            .map(|id| g.deck_index(id).and_then(|d| g.decks[d]
                .cards
                .iter()
                .map(|ci| &g.cards[*ci])
                .find(|card| Some(card.kind) == kind)
                .map(|c| c.name.clone())))
            .collect()
    }

    fn opening_log(&self) -> Vec<LogEntry> {
        if self.handover { Vec::new() } else { describe::describe_start(&self.state, &self.names()) }
    }

    fn restored_log(&self) -> Vec<LogEntry> {
        tcggym_app::rebuild_log(&self.state, self.viewer, &self.names()).unwrap_or_default()
    }

    /// The game's scores as `winner-loser` (a finished match counts its bonuses), for a rules-family game.
    fn score_text(&self, winner: Option<usize>) -> Option<String> {
        self.state.family_name()?;
        let view = self.state.view(0);
        let counter = |seat: usize| view.players.iter().find(|p| p.seat == seat)?.counters.iter().find(|c| c.name == "score").map(|c| c.value);
        let total = |seat: usize| match &view.tally {
            Some(t) => t.seats.iter().find(|x| x.seat == seat).map(|x| x.total),
            None => counter(seat),
        };
        let (first, second) = match winner {
            Some(w) => (w, 1 - w),
            None => (0, 1),
        };
        Some(format!("{}\u{2013}{}", total(first)?, total(second)?))
    }

    /// How a finished game ended, as a list shows it.
    fn result_text(&self) -> String {
        let names = self.names();
        let name = |seat: usize| names.get(seat).cloned().unwrap_or_else(|| format!("Player {}", seat + 1));
        if self.conceded {
            return format!("{} conceded", name(self.viewer));
        }
        let winner = self.state.result().and_then(|r| r.winner);
        match winner {
            None => "Draw".to_string(),
            Some(w) => match self.score_text(Some(w)) {
                Some(score) => format!("{} won {score}", name(w)),
                None => format!("{} won", name(w)),
            },
        }
    }

    /// The list label: game name, seat names, and a result (finished) or progress (still going).
    fn label(&self, result: Option<String>) -> ListingLabel {
        let game = self.state.game();
        let detail = result.or_else(|| {
            let hand = self.state.view(0).deal.map(|d| d.hand)?;
            let names = self.names();
            let scores = self.score_text(None)?;
            // The score reads in the same order as the names: the viewer's seat first when it is `You`.
            let counters: Vec<i64> = self.state.view(0).players.iter().map(|p| p.counters.iter().find(|c| c.name == "score").map_or(0, |c| c.value)).collect();
            let _ = scores;
            Some(format!("Hand {hand}, {}", describe::score_pair(&names, &counters)))
        });
        ListingLabel {
            game: game.manifest.title.clone().unwrap_or_else(|| game.manifest.game.clone()),
            players: self.names(),
            detail,
        }
    }

    fn update(&self, id: u32, log: Vec<LogEntry>, moves: Vec<MoveView>) -> Result<Value> {
        let pack = &self.request.pack_id;
        let hub = &self.request.hub;
        if self.handover {
            // No cards: only who plays, so a resumed game can name the next player.
            let mut who = json!({"match_id": hub.match_id, "mode": hub.mode});
            if !hub.player_names.is_empty() {
                who["player_names"] = json!(hub.player_names);
            }
            return Ok(json!({"game_id": id, "pack_id": pack, "handover": self.viewer, "hub": who}));
        }
        let mut observation = self.state.observe(self.viewer);
        // An overlay hash fingerprints the private deck lists. Use the installed catalog identity on the wire.
        observation.pack_id.clone_from(pack);
        observation.pack_hash.clone_from(&self.catalog_hash);
        let outcome = self.outcome();
        let mut snapshot = serde_json::to_value(GameSnapshot {
            final_zones: (self.over() && self.state.family_name().is_none()).then(|| FinalZones::from_finished(&self.state)),
            game_id: id,
            pack_id: pack.clone(),
            human_seat: self.viewer,
            status: self.status(),
            observation,
            log,
            moves,
            outcome,
        })
        .map_err(|e| e.to_string())?;
        snapshot["hub"] = json!({"match_id": hub.match_id, "mode": hub.mode, "level": hub.level,
            "rules_version": self.state.game().manifest.pack_version,
            "format": self.format()});
        if !hub.player_names.is_empty() {
            snapshot["hub"]["player_names"] = json!(hub.player_names);
        }
        if self.over() {
            snapshot["leaders"] = json!(self.leaders());
        }
        Ok(snapshot)
    }

    fn play(&mut self, id: u32, choice: Choice) -> Result<Value> {
        let who = self.state.decision_maker().ok_or("The game is over.")?;
        if self.state.family_name().is_some() {
            // The log is made from the viewer's own views, taken before and after the move.
            let before = self.state.view(self.viewer);
            self.state.apply(choice).map_err(|e| e.to_string())?;
            if self.request.hub.mode == Mode::Friend {
                if let Some(next) = self.state.decision_maker().filter(|next| *next != self.viewer) {
                    self.viewer = next;
                    self.handover = true;
                    return self.update(id, vec![], vec![]);
                }
            }
            let after = self.state.view(self.viewer);
            let names = self.names();
            let log = describe::describe_family(who, &before, &choice, &after, &names);
            self.follow_decider();
            return self.update(id, log, vec![]);
        }
        let pre = self.state.observe(self.viewer);
        let decision = self.state.public_decision();
        let places = self.state.card_places();
        self.state.apply(choice).map_err(|e| e.to_string())?;
        if self.request.hub.mode == Mode::Friend {
            if let Some(next) = self
                .state
                .decision_maker()
                .filter(|next| *next != self.viewer)
            {
                self.viewer = next;
                self.handover = true;
                return self.update(id, vec![], vec![]);
            }
        }
        let post = self.state.view(self.viewer);
        let moves = moves::moves_between(&places, &self.state.card_places(), &pre.view, &post);
        let text = describe::describe(self.state.game(), who, &pre, &post, &choice, decision, &moves);
        if self.follow_decider() {
            // The board turns to the other seat: the moves were measured on the previous seat's board.
            return self.update(id, vec![LogEntry { seat: who, text }], vec![]);
        }
        self.update(id, vec![LogEntry { seat: who, text }], moves)
    }

    /// Solo: after the line is described from the mover's own view, the board turns to the seat that decides
    /// next. Returns whether it turned.
    fn follow_decider(&mut self) -> bool {
        if self.request.hub.mode != Mode::Solo {
            return false;
        }
        match self.state.decision_maker().filter(|next| *next != self.viewer) {
            Some(next) if !self.state.is_over() => {
                self.viewer = next;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcggym_engine::knock_rummy_program_choice;
    use tcggym_engine::view::View;

    fn hub() -> Hub {
        let mut hub = Hub::default();
        hub.install(public_files(&PackSource::GinRummy).expect("bundled game")).unwrap();
        hub
    }

    fn request(mode: Mode, id: &str, seat: usize, seed: u64) -> Request {
        Request {
            pack_id: "gin-rummy".into(),
            decks: vec!["standard".into(), "standard".into()],
            human_seat: seat,
            seed: Some(seed.to_string()),
            hub: Options { match_id: id.into(), mode, level: Level::Regular, custom_decks: vec![], format: None, player_names: vec![] },
        }
    }

    fn view_of(update: &Value) -> View {
        serde_json::from_value(update["observation"]["view"].clone()).expect("a view")
    }

    fn hand_cards_listed(view: &View, seat: usize) -> bool {
        view.players.iter().find(|p| p.seat == seat).is_some_and(|p| p.zones.iter().any(|z| z.name == "hand" && z.cards.is_some()))
    }

    #[test]
    fn a_program_match_of_gin_rummy_finishes_and_the_program_answers_every_turn() {
        for (seat, seed) in [(0, 11u64), (1, 12)] {
            let mut hub = hub();
            let mut update = hub.start(request(Mode::Program, &format!("gin-program-{seat}"), seat, seed), || 1).unwrap();
            let id = update["game_id"].as_u64().unwrap() as u32;
            for n in 0..30_000 {
                match update["status"].as_str().unwrap() {
                    "over" => break,
                    "waiting-for-opponent" => update = hub.program(id).unwrap(),
                    _ => {
                        let view = view_of(&update);
                        assert!(!hand_cards_listed(&view, 1 - seat), "the opponent's hand is listed");
                        let choice = if n % 5 == 4 { view.legal_choices[0] } else { knock_rummy_program_choice(&view) };
                        update = hub.choose(id, choice).unwrap();
                    }
                }
            }
            assert_eq!(update["status"], "over");
            assert_eq!(update["outcome"]["reason"]["kind"], "score");
            assert!(update.get("final_zones").is_none_or(Value::is_null));
            assert!(!hub.has_live_game());
        }
    }

    #[test]
    fn pass_and_play_hands_over_to_the_next_decision_maker_and_never_shows_the_other_hand() {
        let mut hub = hub();
        let mut update = hub.start(request(Mode::Friend, "gin-friend", 0, 77), || 1).unwrap();
        let id = update["game_id"].as_u64().unwrap() as u32;
        let mut handovers = 0;
        let mut seats = BTreeSet::new();
        let mut laid_off_steps = 0;
        for n in 0..30_000 {
            if update.get("handover").is_some() {
                // A private screen first: no cards, and the named seat is the one who must choose.
                assert!(update.get("observation").is_none());
                let next = update["handover"].as_u64().unwrap() as usize;
                assert!(hub.choose(id, Choice::Pass).is_err(), "no move before the next player is ready");
                update = hub.reveal(id).unwrap();
                assert_eq!(update["human_seat"].as_u64().unwrap() as usize, next);
                handovers += 1;
                continue;
            }
            if update["status"] == "over" {
                break;
            }
            assert_eq!(update["status"], "your-move");
            let view = view_of(&update);
            let seat = update["human_seat"].as_u64().unwrap() as usize;
            seats.insert(seat);
            assert_eq!(view.decision_maker, Some(seat));
            assert_eq!(view.viewer, seat);
            assert!(hand_cards_listed(&view, seat));
            assert!(!hand_cards_listed(&view, 1 - seat), "the other player's hand is listed");
            if view.phase == "lay-off" {
                laid_off_steps += 1;
            }
            assert!(hub.program(id).is_err(), "there is no program in pass and play");
            let choice = if n % 5 == 4 { view.legal_choices[0] } else { knock_rummy_program_choice(&view) };
            update = hub.choose(id, choice).unwrap();
        }
        assert_eq!(update["status"], "over");
        assert!(handovers > 20 && seats.len() == 2);
        assert!(laid_off_steps > 0, "the defender's lay-off step was played");
        // The finished match can be replayed from either seat and the archive reveals nothing live.
        let (archive, _) = hub.archive(id).unwrap();
        let mut app = App::new("/nonexistent-tcggym-hub-test");
        let info = hub.open_archive(&mut app, archive).unwrap();
        let frame = hub.frame(&app, info.replay_id, info.total_steps, 0).unwrap();
        assert!(frame.final_zones.is_none());
        // A rematch starts a fresh match.
        let again = hub.rematch(id, "gin-friend-2".into(), || 5).unwrap();
        assert!(again.get("handover").is_some());
    }

    #[test]
    fn a_bookmark_rewinds_a_gin_match_to_the_same_view_and_a_save_restores_it() {
        let mut hub = hub();
        let mut update = hub.start(request(Mode::Program, "gin-rewind", 0, 5), || 1).unwrap();
        let id = update["game_id"].as_u64().unwrap() as u32;
        let mut mark = None;
        let mut n = 0;
        while n < 24 {
            if update["status"] == "waiting-for-opponent" {
                update = hub.program(id).unwrap();
                continue;
            }
            n += 1;
            if n == 8 {
                hub.checkpoint(id, "mark".into(), |_| Ok(())).unwrap();
                mark = Some(update.clone());
            }
            update = hub.choose(id, knock_rummy_program_choice(&view_of(&update))).unwrap();
        }
        let mark = mark.expect("a bookmark");
        let back = hub.rewind(id, "mark", |_| Ok(())).unwrap();
        assert_eq!(back["observation"]["view"], mark["observation"]["view"]);
        let (saved, _) = hub.save(id).unwrap();
        hub.close(id);
        let restored = hub.restore(saved).unwrap();
        assert_eq!(restored["observation"]["view"], back["observation"]["view"]);
    }

    /// Plays a Gin match against the program for `moves` of the viewer's decisions, saving after every action as the
    /// app's autosave does, and returns the live log gathered from the updates plus the last update.
    fn play_logged(hub: &mut Hub, id: u32, mut update: Value, moves: usize, mut each: impl FnMut(&Hub, &Value, &[String])) -> (Value, Vec<String>) {
        let mut log: Vec<String> = update["log"].as_array().into_iter().flatten().map(|l| l["text"].as_str().unwrap().to_string()).collect();
        let mut made = 0;
        while update["status"] != "over" && made < moves {
            let before = log.len();
            update = if update["status"] == "waiting-for-opponent" {
                hub.program(id).unwrap()
            } else {
                made += 1;
                hub.choose(id, knock_rummy_program_choice(&view_of(&update))).unwrap()
            };
            log.extend(update["log"].as_array().into_iter().flatten().map(|l| l["text"].as_str().unwrap().to_string()));
            assert!(log.len() >= before);
            each(hub, &update, &log);
        }
        (update, log)
    }

    #[test]
    fn a_resumed_gin_match_has_the_same_state_view_and_log_as_before_leaving() {
        for (seat, seed) in [(0usize, 41u64), (1, 42)] {
            let mut hub = hub();
            let start = hub.start(request(Mode::Program, &format!("gin-resume-{seat}"), seat, seed), || 1).unwrap();
            let id = start["game_id"].as_u64().unwrap() as u32;
            let mut checked = 0;
            // Every position the match passes through, saved the way the autosave does it, resumes exactly.
            let mut positions: Vec<(Saved, Value, Vec<String>, String)> = Vec::new();
            play_logged(&mut hub, id, start, 400, |hub, update, log| {
                if update["status"] == "over" {
                    return;
                }
                let (saved, _) = hub.save(positions_id(update)).unwrap();
                let hash = hub.games.get(&positions_id(update)).unwrap().state.state_hash();
                positions.push((saved, update.clone(), log.to_vec(), hash));
            });
            for (saved, update, log, hash) in positions.into_iter().step_by(7) {
                let text = serde_json::to_string(&saved).unwrap();
                let mut other = self::hub();
                let back = other.restore(serde_json::from_str(&text).unwrap()).unwrap();
                let back_id = back["game_id"].as_u64().unwrap() as u32;
                assert_eq!(other.games.get(&back_id).unwrap().state.state_hash(), hash, "same state");
                assert_eq!(back["observation"], update["observation"], "same view");
                assert_eq!(back["status"], update["status"]);
                let restored: Vec<String> = back["log"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap().to_string()).collect();
                assert_eq!(restored, log, "same log");
                checked += 1;
            }
            assert!(checked > 10, "{checked}");
        }
    }

    fn positions_id(update: &Value) -> u32 {
        update["game_id"].as_u64().unwrap() as u32
    }

    #[test]
    fn the_latest_save_always_holds_a_revealed_stock_card() {
        let mut hub = hub();
        let mut update = hub.start(request(Mode::Program, "gin-stock", 0, 7), || 1).unwrap();
        let id = update["game_id"].as_u64().unwrap() as u32;
        let mut drawn = 0;
        for _ in 0..400 {
            if update["status"] == "over" {
                break;
            }
            if update["status"] == "waiting-for-opponent" {
                update = hub.program(id).unwrap();
                continue;
            }
            let view = view_of(&update);
            let draws_stock = view.phase == "draw" && view.legal_choices.contains(&Choice::Mode { index: 0 });
            let stock = view.table.iter().find(|z| z.name == "stock").unwrap().count;
            update = hub.choose(id, if draws_stock { Choice::Mode { index: 0 } } else { knock_rummy_program_choice(&view) }).unwrap();
            if draws_stock {
                drawn += 1;
                // The autosave after the draw: resuming it shows the drawn card in the hand and a smaller stock.
                let (saved, _) = hub.save(id).unwrap();
                let mut other = self::hub();
                let back = other.restore(saved).unwrap();
                let now = view_of(&back);
                assert_eq!(now.phase, "discard");
                assert_eq!(now.table.iter().find(|z| z.name == "stock").unwrap().count, stock - 1);
                assert_eq!(back["observation"], update["observation"]);
                let hand = now.players.iter().find(|p| p.seat == 0).and_then(|p| p.zones.iter().find(|z| z.name == "hand")).and_then(|z| z.cards.as_ref()).unwrap();
                let old = view.players.iter().find(|p| p.seat == 0).and_then(|p| p.zones.iter().find(|z| z.name == "hand")).and_then(|z| z.cards.as_ref()).unwrap();
                assert_eq!(hand.len(), old.len() + 1);
            }
        }
        assert!(drawn > 3);
    }

    #[test]
    fn a_conceded_match_reports_who_gave_up() {
        for (mode, seat) in [(Mode::Program, 0usize), (Mode::Program, 1), (Mode::Friend, 0)] {
            let mut hub = hub();
            let mut update = hub.start(request(mode, "gin-concede", seat, 3), || 1).unwrap();
            let id = update["game_id"].as_u64().unwrap() as u32;
            if update.get("handover").is_some() {
                update = hub.reveal(id).unwrap();
            }
            if update["status"] == "waiting-for-opponent" {
                update = hub.program(id).unwrap();
            }
            let who = update["human_seat"].as_u64().unwrap() as usize;
            let over = hub.concede(id).unwrap();
            assert_eq!(over["status"], "over");
            assert_eq!(over["outcome"]["reason"]["kind"], "conceded");
            assert_eq!(over["outcome"]["conceded_by"], who);
            assert_eq!(over["outcome"]["winner"], 1 - who);
            let line = over["log"][0]["text"].as_str().unwrap();
            assert_eq!(line, if mode == Mode::Friend { format!("Player {} concedes.", who + 1) } else { "You concede.".to_string() });
            let (archive, info) = hub.archive(id).unwrap();
            let label = info.label.unwrap();
            assert_eq!(label.game, "Gin Rummy");
            assert!(label.detail.unwrap().ends_with("conceded"));
            assert_eq!(label.players, if mode == Mode::Friend { vec!["Player 1".to_string(), "Player 2".into()] } else if seat == 0 { vec!["You".to_string(), "Built-in program".into()] } else { vec!["Built-in program".to_string(), "You".into()] });
            let mut app = App::new("/nonexistent-tcggym-hub-test");
            let replay = hub.open_archive(&mut app, archive).unwrap();
            assert_eq!(replay.outcome.unwrap().conceded_by, Some(who));
        }
    }

    #[test]
    fn gin_log_lines_use_the_seat_names_of_their_context_and_mark_hands_and_results() {
        let mut hub = hub();
        let start = hub.start(request(Mode::Program, "gin-names", 0, 9), || 1).unwrap();
        let id = start["game_id"].as_u64().unwrap() as u32;
        assert!(start["log"][0]["text"].as_str().unwrap().starts_with("Hand 1 \u{2014} "));
        let (update, log) = play_logged(&mut hub, id, start, 30_000, |_, _, _| {});
        assert_eq!(update["status"], "over");
        let all = log.join("\n");
        for banned in ["Opponent", "The opponent", "Seat "] {
            assert!(!all.contains(banned), "{banned} in {all}");
        }
        assert!(all.contains("Built-in program"), "{all}");
        assert!(log.iter().any(|l| l.starts_with("Hand 2 \u{2014} ") && (l.ends_with(" deals.") || l.ends_with(" deal."))));
        assert!(log.iter().any(|l| l.starts_with("Hand 1: ") && l.contains(" \u{2014} ") && l.contains("Score ")), "{all}");
        let last = log.last().unwrap();
        assert!(last.starts_with("Match over: ") && (last.contains(" wins ") || last.starts_with("Match over: You win ")) && last.contains("game bonus"), "{last}");
        // The finished match replays with Player 1 / Player 2 only.
        let (archive, _) = hub.archive(id).unwrap();
        let mut app = App::new("/nonexistent-tcggym-hub-test");
        let info = hub.open_archive(&mut app, archive).unwrap();
        let frame = hub.frame(&app, info.replay_id, info.total_steps, 1).unwrap();
        let text: String = frame.log.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Player 1") && text.contains("Player 2"));
        assert!(!text.contains("You ") && !text.contains("Built-in program") && !text.contains("Opponent"));
    }

    #[test]
    fn ranked_is_refused_for_a_gin_game() {
        let mut hub = hub();
        assert!(hub.start(request(Mode::Ranked, "gin-ranked", 0, 1), || 1).is_err());
        assert!(hub.rules("gin-rummy").is_ok());
    }

    fn choose_some(update: &Value, n: usize) -> Choice {
        let view = view_of(update);
        if n % 5 == 4 { view.legal_choices[0] } else { knock_rummy_program_choice(&view) }
    }

    #[test]
    fn solo_never_hands_over_and_shows_only_the_deciding_seat() {
        let mut hub = hub();
        let mut update = hub.start(request(Mode::Solo, "gin-solo", 0, 21), || 1).unwrap();
        let id = update["game_id"].as_u64().unwrap() as u32;
        let mut seats = BTreeSet::new();
        let mut turned = 0;
        let mut last_seat = None;
        for n in 0..30_000 {
            assert!(update.get("handover").is_none(), "solo never hands over");
            if update["status"] == "over" {
                break;
            }
            assert_eq!(update["status"], "your-move");
            assert_eq!(update["hub"]["mode"], "solo");
            let view = view_of(&update);
            let seat = update["human_seat"].as_u64().unwrap() as usize;
            if last_seat.is_some_and(|last| last != seat) {
                turned += 1;
            }
            last_seat = Some(seat);
            seats.insert(seat);
            assert_eq!(view.decision_maker, Some(seat));
            assert_eq!(view.viewer, seat);
            // Each update is still one seat's own observation.
            assert!(hand_cards_listed(&view, seat));
            assert!(!hand_cards_listed(&view, 1 - seat), "the other seat's hand is listed");
            assert!(hub.program(id).is_err(), "there is no program in solo");
            assert!(hub.reveal(id).is_err(), "there is no handover in solo");
            update = hub.choose(id, choose_some(&update, n)).unwrap();
        }
        assert_eq!(update["status"], "over");
        assert!(seats.len() == 2 && turned > 20, "{turned}");
        let (_, info) = hub.archive(id).unwrap();
        assert_eq!(info.label.unwrap().players, vec!["Player 1".to_string(), "Player 2".into()]);
        // A rematch is solo again.
        let again = hub.rematch(id, "gin-solo-2".into(), || 5).unwrap();
        assert!(again.get("handover").is_none());
        assert_eq!(again["hub"]["mode"], "solo");
    }

    #[test]
    fn solo_is_never_ranked_and_keeps_its_own_seed() {
        let mut hub = hub();
        let a = hub.start(request(Mode::Solo, "gin-solo-a", 0, 99), || 1).unwrap();
        let b = hub.start(request(Mode::Solo, "gin-solo-b", 1, 99), || 2).unwrap();
        // A practice deal can be repeated (ranked always draws a fresh seed), and the asked seat does not matter.
        assert_eq!(a["observation"]["view"], b["observation"]["view"]);
        assert_eq!(a["hub"]["mode"], "solo");
        let (saved, info) = hub.save(a["game_id"].as_u64().unwrap() as u32).unwrap();
        assert_eq!(info.mode.as_deref(), Some("solo"));
        assert_ne!(info.mode.as_deref(), Some("ranked"));
        let text = serde_json::to_string(&saved).unwrap();
        assert!(text.contains(r#""mode":"solo""#));
        assert!(!text.contains("player_names"), "no names: the file keeps its old shape");
    }

    #[test]
    fn solo_undo_goes_back_to_the_seat_that_was_deciding() {
        let mut hub = hub();
        let mut update = hub.start(request(Mode::Solo, "gin-solo-undo", 0, 31), || 1).unwrap();
        let id = update["game_id"].as_u64().unwrap() as u32;
        let mut marks = Vec::new();
        for n in 0..40 {
            let key = format!("m{n}");
            hub.checkpoint(id, key.clone(), |_| Ok(())).unwrap();
            marks.push((key, update.clone()));
            update = hub.choose(id, choose_some(&update, n)).unwrap();
        }
        let now = update["human_seat"].clone();
        let (key, then) = marks.iter().rev().find(|(_, then)| then["human_seat"] != now).expect("both seats decided");
        let mut written = None;
        let back = hub.rewind(id, key, |saved| { written = Some(saved.viewer); Ok(()) }).unwrap();
        assert_eq!(back["human_seat"], then["human_seat"]);
        assert_eq!(back["observation"]["view"], then["observation"]["view"]);
        assert_eq!(written.map(|v| v as u64), then["human_seat"].as_u64());
        assert_eq!(back["status"], "your-move");
        // The save from here resumes at the same seat.
        let (saved, _) = hub.save(id).unwrap();
        hub.close(id);
        let restored = hub.restore(saved).unwrap();
        assert_eq!(restored["observation"]["view"], then["observation"]["view"]);
    }

    #[test]
    fn friends_on_this_computer_can_name_their_seats() {
        let mut hub = hub();
        let mut req = request(Mode::Friend, "gin-names-friend", 0, 77);
        req.hub.player_names = vec![" Alex ".into(), "Karan".into()];
        let update = hub.start(req, || 1).unwrap();
        let id = update["game_id"].as_u64().unwrap() as u32;
        // The handover screen says who plays next, and still holds no cards.
        assert_eq!(update["hub"], json!({"match_id": "gin-names-friend", "mode": "friend", "player_names": ["Alex", "Karan"]}));
        assert!(update.get("observation").is_none());
        let shown = hub.reveal(id).unwrap();
        assert_eq!(shown["hub"]["player_names"], json!(["Alex", "Karan"]));
        let (saved, info) = hub.save(id).unwrap();
        assert_eq!(info.label.unwrap().players, vec!["Alex".to_string(), "Karan".into()]);
        assert_eq!(info.mode.as_deref(), Some("friend"));
        hub.close(id);
        let back = hub.restore(saved).unwrap();
        assert_eq!(back["hub"]["player_names"], json!(["Alex", "Karan"]));

        for bad in [vec!["x".repeat(25)], vec!["a".into(), "b".into(), "c".into()], vec!["tab\there".into()]] {
            let mut req = request(Mode::Friend, "gin-names-bad", 0, 1);
            req.hub.player_names = bad;
            assert!(hub.start(req, || 1).is_err());
        }
        // Against the program the seats stay "You" and "Built-in program".
        let mut req = request(Mode::Program, "gin-names-program", 0, 3);
        req.hub.player_names = vec!["Alex".into(), "Someone".into()];
        let program = hub.start(req, || 1).unwrap();
        let (_, info) = hub.save(program["game_id"].as_u64().unwrap() as u32).unwrap();
        assert_eq!(info.label.unwrap().players, vec!["You".to_string(), "Built-in program".into()]);
    }

    #[test]
    fn an_old_save_without_a_mode_is_a_program_game() {
        let mut hub = hub();
        let start = hub.start(request(Mode::Program, "gin-old", 0, 4), || 1).unwrap();
        let (saved, _) = hub.save(start["game_id"].as_u64().unwrap() as u32).unwrap();
        hub.close(start["game_id"].as_u64().unwrap() as u32);
        let mut old = serde_json::to_value(&saved).unwrap();
        old["request"]["hub"].as_object_mut().unwrap().remove("mode");
        old.as_object_mut().unwrap().remove("label");
        let old: Saved = serde_json::from_value(old).unwrap();
        let info = old.info().unwrap();
        assert_eq!(info.mode.as_deref(), Some("program"));
        assert_eq!(info.level.as_deref(), Some("regular"));
        assert!(info.leaders.is_none(), "Gin Rummy has no leaders");
        assert_eq!(hub.restore(old).unwrap()["hub"]["mode"], "program");
    }
}
