//! One native client for both desktop players and test programs. Only the host owns State.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    time::Duration,
};
use tcggym_engine::{Choice, Game, Observation, Rng};

mod affinity;
pub mod download;
mod session;
pub use session::*;
#[cfg(feature = "host")]
pub mod events;
#[cfg(feature = "host")]
pub mod host;
mod record;
pub use record::{PostGameRecord, RecordReplay, RecordedCommand, for_format};

const REQUEST_LIMIT: usize = 4096;
// A whole menu can contain 32 lists. Only this authenticated write gets more space.
const PROGRAM_DECK_LIMIT: usize = 64 * 1024;
const RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
/// Bearer tokens can only go to this HTTPS service or a native debug loopback session.
pub const HOSTED_ADDRESS: &str = "https://tcggym-rooms.fly.dev";
/// Rooms in a beta (test) format of the beta rules run on their own referee. Stable formats always use
/// [`HOSTED_ADDRESS`], even for a player with beta rules turned on.
pub const BETA_ADDRESS: &str = "https://tcggym-rooms-beta.fly.dev";
const OWNER_HEADER: &str = "x-tcggym-owner";
const PATH: &str = "/rooms/v2";
const PROTOCOL: u8 = 2;
const FINAL_ZONES_HEADER: &str = "x-tcggym-final-zones";
#[cfg(feature = "host")]
mod wire;

// Older v2 clients reject unknown Position fields. HTTP requests opt in
// independently, including when the two seats use different releases.
#[cfg(feature = "host")]
tokio::task_local! { static ORDERED_REVIEW: bool; }

#[cfg(feature = "host")]
fn ordered_review() -> bool {
    ORDERED_REVIEW.try_with(|enabled| *enabled).unwrap_or(true)
}

fn omit_final_zones(zones: &Option<Vec<tcggym_engine::save::FinalZones>>) -> bool {
    #[cfg(feature = "host")]
    if !ordered_review() {
        return true;
    }
    zones.is_none()
}
pub const UNSUPPORTED_GAME: &str =
    "This game doesn't support online rooms yet. You can play it on this computer.";
pub const SESSION_UNSUPPORTED: &str = "Both players need to update TCGgym for sessions";
const BAD: &str = "Invalid room server reply.";
const NO_PREVIEW: &str = "This referee does not support room previews.";
const OFFLINE: &str =
    "Can't reach online play right now. Check your connection. Offline play still works.";
/// The desktop retries while it shows this message. Keep "in the queue" in it.
/// The referee refused a game version, format, deck or move (422).
pub const MISMATCH: &str = "Check that the game version, format, deck and move match the room.";
/// The referee has no such room (404).
pub const NO_ROOM: &str = "Room unavailable or expired.";
pub const SEAT_REPLACED: &str = "Room access denied or seat replaced.";
pub const QUEUED: &str = "Online play is busy right now. You're in the queue; we'll keep trying.";
pub const BUSY: &str = "Online play is busy right now. Try again in a minute.";
pub const TROUBLE: &str = "Online play is having trouble right now. Offline play still works.";

/// A public recipe ID or just this player's card IDs and copy counts.
/// Clients never supply a path, pack file, deck name, format override or seat.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Deck {
    Registered(String),
    List { cards: Vec<(String, u32)> },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    SessionCatalog {
        pack: String,
    },
    EditSession {
        key: Key,
        generation: u64,
        setup: SessionSetup,
        deck: Deck,
    },
    SessionEnter {
        requested_program: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program_deck: Option<Deck>,
        #[serde(default)]
        rewind: bool,
        #[serde(default = "default_rewind_limit")]
        rewind_limit: Option<u8>,
        timer: Option<Timer>,
        manifest: Manifest,
        deck: Deck,
        code: Option<String>,
        name: Option<String>,
    },
    SessionRead {
        key: Key,
        known: Option<i32>,
    },
    SessionAct {
        key: Key,
        change: SessionAction,
    },
    SessionClaim {
        key: Key,
        next: String,
        manifest: Manifest,
    },
    StayLobby {
        key: Key,
    },
    LeaveLobby {
        key: Key,
    },
    Programs,
    OnlinePrograms,
    ProgramInvites,
    ProgramDecks {
        program: String,
        manifest: Manifest,
    },
    SetProgramDecks {
        manifest: Manifest,
        decks: Vec<ProgramDeck>,
    },
    SetInviteStatus {
        code: String,
        #[serde(deserialize_with = "read_invite_status")]
        status: InviteStatus,
    },
    ShowMessage {
        key: Key,
        message: RoomMessage,
    },
    CancelInvite {
        key: Key,
    },
    RoomPreview {
        code: String,
    },
    RewindAct {
        key: Key,
        op: RewindAction,
    },
    RoomManifest {
        code: String,
    },
    PostGameRecord {
        code: String,
        key: Option<Key>,
    },
    Download {
        code: String,
        offset: usize,
    },
    History {
        before: Option<String>,
    },
    Replay {
        code: String,
        revision: u64,
    },
    Enter {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        rewind: bool,
        #[serde(default = "default_rewind_limit", skip_serializing_if = "rewind_off")]
        rewind_limit: Option<u8>,
        // Only the creator of a named invitation reports the app version.
        // Manifest.engine identifies compatible rules across multiple releases.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app_version: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        requested_program: Option<String>,
        #[serde(default)]
        has_program_seat: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        post_game_reveal: Option<bool>,
        manifest: Manifest,
        program: Option<Program>,
        deck: Deck,
        code: Option<String>,
    },
    Status {
        key: Key,
    },
    Ready {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen_program: Option<String>,
        key: Key,
        generation: u64,
        manifest: Manifest,
    },
    Configure {
        key: Key,
        generation: u64,
        deck: Deck,
        timer: Timer,
    },
    Rematch {
        key: Key,
    },
    Read {
        key: Key,
    },
    Frame {
        key: Key,
        revision: u64,
    },
    Play {
        key: Key,
        command: Command,
    },
    Receipt {
        key: Key,
        id: u64,
    },
    Replace {
        key: Key,
    },
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Command {
    id: u64,
    revision: u64,
    decision: Decision,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Decision {
    Choose(Choice),
    Concede,
    Abandon,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub program_name: String,
    pub level: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "preset", rename_all = "snake_case", deny_unknown_fields)]
pub enum Timer {
    Off,
    Store,
    Championship,
    Custom { minutes: u16 },
}

impl Timer {
    pub fn duration_ms(self) -> Option<u64> {
        let minutes = match self {
            Self::Off => return None,
            Self::Store => 35,
            Self::Championship => 30,
            Self::Custom { minutes } => minutes,
        };
        Some(u64::from(minutes) * 60_000)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClockView {
    pub timer: Timer,
    pub elapsed_ms: u64,
    pub spent_ms: [u64; 2],
    pub grace_ms: [u64; 2],
    pub paused: bool,
    pub overtime_turn: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProgramInvite {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_deck: Option<Deck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer: Option<Timer>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rewind: bool,
    #[serde(default = "disabled_rewind_limit", skip_serializing_if = "rewind_off")]
    pub rewind_limit: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_status: Option<InviteStatus>,
    pub code: String,
    pub public_id: String,
    pub manifest: Manifest,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InviteAction {
    #[serde(deserialize_with = "invite_label")]
    pub label: String,
    #[serde(deserialize_with = "invite_url")]
    pub url: String,
}

fn plain_text<E: serde::de::Error>(mut value: String, limit: usize) -> Result<String, E> {
    if value.chars().count() > limit {
        return Err(E::custom("text too long"));
    }
    value.retain(|c| {
        !c.is_control() && !matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    });
    if value.trim().is_empty() {
        return Err(E::custom("empty text"));
    }
    Ok(value)
}

fn invite_label<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    plain_text(String::deserialize(d)?, 30)
}

fn message_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    plain_text(String::deserialize(d)?, 200)
}

/// Plain text for the current table. IDs are per seat and independent of plays.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RoomMessage {
    pub id: u32,
    /// Optional public chat name, independent of the private sign-in profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(deserialize_with = "message_text")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<InviteAction>,
}

/// A message anchored to the recipient's timeline and public log. Only full
/// records use engine steps. A personal view never exposes the other cursor.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Annotation {
    pub seat: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_id: Option<String>,
    pub revision: u64,
    pub turn: u32,
    pub timestamp_ms: u64,
    pub after: usize,
    pub message: RoomMessage,
}

fn invite_message<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)?
        .map(|text| plain_text(text, 200))
        .transpose()
}

fn invite_url<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = String::deserialize(d)?;
    if !value.chars().any(char::is_control)
        && reqwest::Url::parse(&value).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
                && value.starts_with("https://")
        })
    {
        Ok(value)
    } else {
        Err(serde::de::Error::custom("invalid HTTPS link"))
    }
}

fn read_invite_status<'de, D: serde::Deserializer<'de>>(d: D) -> Result<InviteStatus, D::Error> {
    let value = InviteStatus::deserialize(d)?;
    match &value {
        InviteStatus::Declined {
            reason,
            component: Some(_),
            ..
        } if *reason != DeclineReason::UpdateRequired => {
            Err(serde::de::Error::custom("unexpected update component"))
        }
        InviteStatus::Declined {
            reason: DeclineReason::Unavailable,
            ..
        } => Ok(value),
        InviteStatus::Queued { message: None, .. }
        | InviteStatus::Declined { message: None, .. } => {
            Err(serde::de::Error::custom("missing program message"))
        }
        _ => Ok(value),
    }
}

/// Only the registered recipient can answer a pending program invitation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum InviteStatus {
    Queued {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<std::num::NonZeroU32>,
        #[serde(
            default,
            deserialize_with = "invite_message",
            skip_serializing_if = "Option::is_none"
        )]
        message: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<InviteAction>,
    },
    Declined {
        reason: DeclineReason,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<UpdateComponent>,
        #[serde(
            default,
            deserialize_with = "invite_message",
            skip_serializing_if = "Option::is_none"
        )]
        message: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<InviteAction>,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeclineReason {
    NotInvited,
    AtCapacity,
    DailyLimit,
    Unavailable,
    UpdateRequired,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateComponent {
    App,
    CardList,
    Rules,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RewindAction {
    Ask {
        revision: u64,
        target_revision: u64,
    },
    Accept {
        request: String,
        #[serde(default)]
        reason: Option<String>,
    },
    Decline {
        request: String,
        #[serde(default)]
        reason: Option<String>,
    },
    Cancel {
        request: String,
    },
    Mute {
        request: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RewindView {
    pub revision: u64,
    /// Distinct positions previously delivered to this seat on the current branch.
    pub timeline: Vec<u64>,
    /// First selectable revision for each turn, filtered to this seat's stream.
    #[serde(default)]
    pub turn_starts: Vec<u64>,
    pub pending: Option<RewindPrompt>,
    pub remaining: Option<u8>,
    pub cooldown_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RewindEvent {
    /// Seat that proposed the change. All three revisions belong to the reader.
    pub requested_by: usize,
    /// Last live position before acceptance.
    pub from_revision: u64,
    /// Historical position selected on this seat's timeline.
    pub target_revision: u64,
    /// New live position immediately after acceptance.
    pub to_revision: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RewindPrompt {
    pub request: String,
    pub mine: bool,
    pub target_revision: u64,
    pub left_ms: u64,
    pub description: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomPreview {
    pub manifest: Manifest,
    pub rewind: bool,
    #[serde(default = "disabled_rewind_limit")]
    pub rewind_limit: Option<u8>,
    // Older referees disclose the clock only to a joined seat.
    pub timer: Option<Timer>,
}

/// A sentence on the recipient's timeline. No card handles or raw choices.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MatchLine {
    pub revision: u64,
    pub seat: usize,
    pub text: String,
}

/// Everything in a running game's status that moves without an event.
#[cfg(feature = "host")]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClockBeat {
    clock: ClockView,
    time_budget_ms: Option<u64>,
    cooldown_ms: u64,
    left_ms: u64,
}
#[cfg(feature = "host")]
impl ClockBeat {
    fn apply(self, status: &mut RoomStatus) {
        status.clock = self.clock;
        status.time_budget_ms = self.time_budget_ms;
        if let Some(view) = &mut status.take_back {
            view.cooldown_ms = self.cooldown_ms;
            if let Some(pending) = &mut view.pending {
                pending.left_ms = self.left_ms;
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoomStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_deck: Option<Deck>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rewind: bool,
    #[serde(default = "disabled_rewind_limit")]
    pub rewind_limit: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_back: Option<RewindView>,
    /// Chronological, seat-local acceptances. Pollers deduplicate by to_revision.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rewind_events: Vec<RewindEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub names: [Option<String>; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lobby_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub peer_away: bool,
    // Position is strict in older clients. Status accepts extensions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_log: Option<Vec<MatchLine>>,
    #[serde(default)]
    pub chat_enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<Annotation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_status: Option<InviteStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_by: Option<String>,
    #[serde(default)]
    pub post_game_reveal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_id: Option<String>,
    pub own_deck: Deck,
    pub manifest: Manifest,
    pub generation: u64,
    pub joined: [bool; 2],
    pub ready: [bool; 2],
    pub programs: [Option<Program>; 2],
    pub invite: Option<String>,
    pub started: bool,
    pub clock: ClockView,
    pub time_budget_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Timeout {
    pub winner: Option<usize>,
    pub reason: String,
    pub cutoff: String,
    pub comparison: String,
}

/// The engine identity each app version sends to online rooms: (app, without resource variants,
/// with resource variants). 0.2.0 to 0.3.11 play games without resource variants exactly like the
/// 0.1.40 referee (same moves, views and record hashes), so they keep its identity, including
/// recovery. Games with resource variants (beta formats such as Double DON!!) play the same from
/// 0.2.3 on, so later versions keep the 0.2.3 identity and meet 0.2.3 players and the beta referee.
/// Every app version must be listed (a test checks it), so a version bump decides its identity
/// explicitly: name the version itself only when its engine plays those games differently, and then
/// redeploy the referee that hosts them.
const WIRE_ENGINES: &[(&str, &str, &str)] = &[
    ("0.2.0", "0.1.40", "0.2.0"),
    ("0.2.1", "0.1.40", "0.2.1"),
    ("0.2.2", "0.1.40", "0.2.2"),
    ("0.2.3", "0.1.40", "0.2.3"),
    ("0.2.4", "0.1.40", "0.2.3"),
    ("0.3.0", "0.1.40", "0.2.3"),
    ("0.3.1", "0.1.40", "0.2.3"),
    // 0.3.2 adds a cost that turns the top or the bottom Life card; only cards of card list 1.1.0 use it,
    // and apps before 0.3.3 refuse that card list, so every game they can play still plays the same.
    ("0.3.2", "0.1.40", "0.2.3"),
    ("0.3.3", "0.1.40", "0.2.3"),
    ("0.3.4", "0.1.40", "0.2.3"),
    ("0.3.5", "0.1.40", "0.2.3"),
    ("0.3.6", "0.1.40", "0.2.3"),
    ("0.3.7", "0.1.40", "0.2.3"),
    ("0.3.8", "0.1.40", "0.2.3"),
    ("0.3.9", "0.1.40", "0.2.3"),
    ("0.3.10", "0.1.40", "0.2.3"),
    ("0.3.11", "0.1.40", "0.2.3"),
];

fn wire_engine(version: &str, resource_variants: bool) -> &str {
    match WIRE_ENGINES.iter().find(|(app, ..)| *app == version) {
        Some((_, plain, variants)) => {
            if resource_variants {
                variants
            } else {
                plain
            }
        }
        None => version,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    protocol: u8,
    engine: String,
    pack: String,
    pub catalog: String,
    pub pack_version: String,
    ruleset: String,
    pub rules_version: String,
    pub format: Option<String>,
}
impl Manifest {
    pub fn new(game: &Game) -> Self {
        Self {
            protocol: PROTOCOL,
            engine: wire_engine(env!("CARGO_PKG_VERSION"), uses_variants(game)).into(),
            pack: game.manifest.pack_id.clone(),
            catalog: game.pack_hash.clone(),
            pack_version: game.manifest.pack_version.clone(),
            ruleset: game.ruleset.id.clone(),
            rules_version: game.ruleset.version.clone(),
            format: room_format(game).map(str::to_owned),
        }
    }

    pub fn matches(&self, game: &Game) -> bool {
        self == &Self::new(game)
    }

    pub fn pack_id(&self) -> &str {
        &self.pack
    }

    pub fn format_id(&self) -> Option<&str> {
        self.format.as_deref()
    }
}

/// The format a room plays: the game's default format, or else its first deck's.
fn room_format(game: &Game) -> Option<&str> {
    game.ruleset
        .deck_rules
        .default_format
        .as_deref()
        .or_else(|| game.decks.first().and_then(|d| d.format.as_deref()))
}

fn played_format(game: &Game) -> Option<&tcggym_engine::catalog::FormatDef> {
    let id = room_format(game)?;
    game.formats.iter().find(|f| f.id == id)
}

fn uses_variants(game: &Game) -> bool {
    played_format(game).is_some_and(|f| !f.resource_variants.is_empty())
}

/// A room in a beta (test) format, offered only with the beta rules. It runs on [`BETA_ADDRESS`].
pub fn beta_format(game: &Game) -> bool {
    played_format(game).is_some_and(|f| f.beta)
}

// Never derive Debug or expose this through a desktop command.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    code: String,
    token: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Admission {
    key: Key,
    seat: usize,
}

/// Opponent's original list and final zones. Each copy appears once,
/// sorted by catalog ID without handles or positions in the deal.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PostGameReveal {
    pub deck: Vec<String>,
    pub hand: Vec<String>,
    pub life: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Position {
    /// Index in this seat's filtered stream, never the server's move count.
    pub revision: u64,
    pub observation: Observation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_game_reveal: Option<PostGameReveal>,
    /// Both seats, only at the end of an authorized game. Absent on older referees.
    #[serde(default, skip_serializing_if = "omit_final_zones")]
    pub final_zones: Option<Vec<tcggym_engine::save::FinalZones>>,
    /// Public turn records, accumulated so a polling client can miss frames.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reveals: Vec<(usize, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conceded_by: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<Timeout>,
}

impl Position {
    pub fn finished(&self) -> bool {
        self.timeout.is_some()
            || self.conceded_by.is_some()
            || self.observation.view.result.is_some()
    }
}

impl Admission {
    fn check(&self) -> Result<(), String> {
        if self.seat > 1
            || self.key.code.len() != 12
            || !self.key.code.bytes().all(|b| b.is_ascii_alphanumeric())
            || self.key.token.len() != 64
        {
            return Err(BAD.into());
        }
        Ok(())
    }
}

pub(crate) fn default_rewind_limit() -> Option<u8> {
    Some(2)
}
fn disabled_rewind_limit() -> Option<u8> {
    Some(0)
}
fn rewind_off(limit: &Option<u8>) -> bool {
    *limit == Some(0)
}

/// Missing defaults to two if enabled. Explicit null means unlimited.

pub struct RoomOptions {
    /// Must match the other seat before the deal.
    pub rewind: bool,
    pub rewind_limit: Option<u8>,
    /// Registry ID. Only a signed-in person creating a program room may set it.
    pub requested_program: Option<String>,
    pub has_program_seat: bool,
    /// None uses the referee's default. Only applies to games between people.
    pub post_game_reveal: Option<bool>,
}

impl Default for RoomOptions {
    fn default() -> Self {
        Self {
            rewind: false,
            rewind_limit: default_rewind_limit(),
            requested_program: None,
            has_program_seat: false,
            post_game_reveal: None,
        }
    }
}

pub struct Seat {
    client: reqwest::Client,
    endpoint: String,
    admission: Admission,
    targeted: bool,
    manifest: Manifest,
    next: AtomicU64,
    #[cfg(feature = "host")]
    events: std::sync::OnceLock<events::RoomEvents>,
}

// Client-side only. The desktop keeps this capability in the OS credential store.
// Never serialize it into a webview response, a save, a log or a match record.
#[derive(Serialize, Deserialize)]
pub struct SeatCredential {
    admission: Admission,
    manifest: Manifest,
    targeted: bool,
    beta: bool,
    next: u64,
}

impl Seat {
    fn hosted_channel(&self) -> Result<bool, String> {
        let beta = self.endpoint == format!("{BETA_ADDRESS}{PATH}");
        if !beta && self.endpoint != format!("{HOSTED_ADDRESS}{PATH}") {
            return Err(BAD.into());
        }
        Ok(beta)
    }

    pub fn credential(&self) -> Result<SeatCredential, String> {
        let beta = self.hosted_channel()?;
        Ok(SeatCredential {
            admission: Admission {
                key: self.admission.key.clone(),
                seat: self.number(),
            },
            manifest: self.manifest.clone(),
            targeted: self.targeted,
            beta,
            // A fresh range per launch keeps old command receipts from being reused.
            next: self
                .next
                .load(Ordering::Relaxed)
                .checked_add(1 << 32)
                .ok_or(BAD)?,
        })
    }

    pub fn from_credential(saved: SeatCredential) -> Result<Self, String> {
        saved.admission.check()?;
        let (client, endpoint) = connection(if saved.beta {
            BETA_ADDRESS
        } else {
            HOSTED_ADDRESS
        })?;
        Ok(Self {
            client,
            endpoint,
            admission: saved.admission,
            targeted: saved.targeted,
            manifest: saved.manifest,
            next: AtomicU64::new(saved.next),
            #[cfg(feature = "host")]
            events: Default::default(),
        })
    }

    pub async fn programs(address: &str, access: &str) -> Result<Vec<String>, String> {
        let (client, endpoint) = connection(address)?;
        with_access(&client, &endpoint, Request::Programs, Some(access)).await
    }

    /// Registered programs that checked for invitations in the last 30 seconds.
    pub async fn online_programs(address: &str, access: &str) -> Result<Vec<String>, String> {
        let (client, endpoint) = connection(address)?;
        with_access(&client, &endpoint, Request::OnlinePrograms, Some(access)).await
    }

    pub async fn program_invites(
        address: &str,
        access: &str,
    ) -> Result<Vec<ProgramInvite>, String> {
        let (client, endpoint) = connection(address)?;
        with_access(&client, &endpoint, Request::ProgramInvites, Some(access)).await
    }

    pub async fn set_invite_status(
        address: &str,
        access: &str,
        code: String,
        status: InviteStatus,
    ) -> Result<(), String> {
        let (client, endpoint) = connection(address)?;
        with_access(
            &client,
            &endpoint,
            Request::SetInviteStatus { code, status },
            Some(access),
        )
        .await
    }

    /// Leaving a targeted lobby withdraws its invitation. A dealt match is immutable.
    pub async fn cancel_invite(&self) -> Result<(), String> {
        if !self.targeted {
            return Ok(());
        }
        call(
            &self.client,
            &self.endpoint,
            Request::CancelInvite {
                key: self.admission.key.clone(),
            },
        )
        .await
    }

    pub async fn room_preview(
        address: &str,
        code: &str,
        access: Option<&str>,
    ) -> Result<RoomPreview, String> {
        let (client, endpoint) = connection(address)?;
        match with_access(
            &client,
            &endpoint,
            Request::RoomPreview { code: code.into() },
            access,
        )
        .await
        {
            // A legacy referee rejects an unknown tagged action with 400. Never
            // fall back on network, permission or malformed-response errors.
            Err(e) if e == NO_PREVIEW => Ok(RoomPreview {
                manifest: Self::room_manifest(address, code, access).await?,
                rewind: false,
                rewind_limit: Some(0),
                timer: None,
            }),
            result => result,
        }
    }

    pub async fn rewind(
        &self,
        op: RewindAction,
        access: Option<&str>,
    ) -> Result<RoomStatus, String> {
        with_access(
            &self.client,
            &self.endpoint,
            Request::RewindAct {
                key: self.admission.key.clone(),
                op,
            },
            access,
        )
        .await
    }

    /// Look up only the public manifest without claiming the open seat.
    pub async fn room_manifest(
        address: &str,
        code: &str,
        access: Option<&str>,
    ) -> Result<Manifest, String> {
        let (client, endpoint) = connection(address)?;
        with_access(
            &client,
            &endpoint,
            Request::RoomManifest { code: code.into() },
            access,
        )
        .await
    }

    /// Omit the code to host. A code grants the vacant seat once, never a viewer.
    pub async fn enter(
        address: &str,
        game: &Game,
        deck: String,
        code: Option<String>,
    ) -> Result<Self, String> {
        Self::enter_as(address, game, deck, code, None, None).await
    }

    pub async fn enter_as(
        address: &str,
        game: &Game,
        deck: String,
        code: Option<String>,
        program: Option<Program>,
        access: Option<&str>,
    ) -> Result<Self, String> {
        Self::enter_deck(address, game, Deck::Registered(deck), code, program, access).await
    }

    pub async fn enter_deck(
        address: &str,
        game: &Game,
        deck: Deck,
        code: Option<String>,
        program: Option<Program>,
        access: Option<&str>,
    ) -> Result<Self, String> {
        Self::enter_room(
            address,
            game,
            deck,
            code,
            program,
            access,
            RoomOptions::default(),
        )
        .await
    }

    /// Reserve the other seat for a program when creating a room.
    pub async fn enter_with_program(
        address: &str,
        game: &Game,
        deck: Deck,
        code: Option<String>,
        access: Option<&str>,
    ) -> Result<Self, String> {
        Self::enter_room(
            address,
            game,
            deck,
            code,
            None,
            access,
            RoomOptions {
                has_program_seat: true,
                ..Default::default()
            },
        )
        .await
    }

    /// Like `enter_deck`, with explicit room settings for the creator.
    pub async fn enter_room(
        address: &str,
        game: &Game,
        deck: Deck,
        code: Option<String>,
        program: Option<Program>,
        access: Option<&str>,
        options: RoomOptions,
    ) -> Result<Self, String> {
        let (client, endpoint) = connection(address)?;
        let manifest = Manifest::new(game);
        let targeted = options.requested_program.is_some();
        let admission: Admission = with_access(
            &client,
            &endpoint,
            Request::Enter {
                rewind: options.rewind,
                rewind_limit: if options.rewind {
                    options.rewind_limit
                } else {
                    Some(0)
                },
                app_version: targeted.then(|| env!("CARGO_PKG_VERSION").into()),
                requested_program: options.requested_program,
                has_program_seat: options.has_program_seat,
                post_game_reveal: options.post_game_reveal,
                manifest: manifest.clone(),
                program,
                deck,
                code,
            },
            access,
        )
        .await?;
        admission.check()?;
        Ok(Self {
            client,
            endpoint,
            admission,
            targeted,
            manifest,
            next: AtomicU64::new(1),
            #[cfg(feature = "host")]
            events: Default::default(),
        })
    }

    async fn current_status(&self) -> Result<RoomStatus, String> {
        call(
            &self.client,
            &self.endpoint,
            Request::Status {
                key: self.admission.key.clone(),
            },
        )
        .await
    }

    pub async fn status(&self) -> Result<RoomStatus, String> {
        let status = self.current_status().await?;
        if status.manifest != self.manifest {
            return Err(if status.session_id.is_some() {
                "Session settings changed. Reopen the app to reconnect, or leave the session."
            } else { BAD }.into());
        }
        Ok(status)
    }

    /// Send a table message using this seat and its account's current access token.
    pub async fn show_message(&self, access: &str, message: RoomMessage) -> Result<(), String> {
        with_access(
            &self.client,
            &self.endpoint,
            Request::ShowMessage {
                key: self.admission.key.clone(),
                message,
            },
            Some(access),
        )
        .await
    }

    pub async fn ready(&self, generation: u64) -> Result<RoomStatus, String> {
        call(
            &self.client,
            &self.endpoint,
            Request::Ready {
                chosen_program: None,
                key: self.admission.key.clone(),
                generation,
                manifest: self.manifest.clone(),
            },
        )
        .await
    }

    /// A separate, explicit choice by the person for this deal only.
    pub async fn ready_with_program(
        &self,
        generation: u64,
        program: String,
        access: Option<&str>,
    ) -> Result<RoomStatus, String> {
        with_access(
            &self.client,
            &self.endpoint,
            Request::Ready {
                chosen_program: Some(program),
                key: self.admission.key.clone(),
                generation,
                manifest: self.manifest.clone(),
            },
            access,
        )
        .await
    }

    pub async fn post_game_record(&self, access: Option<&str>) -> Result<PostGameRecord, String> {
        let record: PostGameRecord = with_access(
            &self.client,
            &self.endpoint,
            Request::PostGameRecord {
                code: self.code().to_owned(),
                key: Some(self.admission.key.clone()),
            },
            access,
        )
        .await?;
        if record.manifest != self.manifest {
            return Err(BAD.into());
        }
        Ok(record)
    }

    pub async fn configure(
        &self,
        generation: u64,
        deck: String,
        timer: Timer,
    ) -> Result<RoomStatus, String> {
        self.configure_deck(generation, Deck::Registered(deck), timer)
            .await
    }

    pub async fn configure_deck(
        &self,
        generation: u64,
        deck: Deck,
        timer: Timer,
    ) -> Result<RoomStatus, String> {
        call(
            &self.client,
            &self.endpoint,
            Request::Configure {
                key: self.admission.key.clone(),
                generation,
                deck,
                timer,
            },
        )
        .await
    }

    pub async fn rematch(&self, access: Option<&str>) -> Result<Self, String> {
        let admission: Admission = with_access(
            &self.client,
            &self.endpoint,
            Request::Rematch {
                key: self.admission.key.clone(),
            },
            access,
        )
        .await?;
        admission.check()?;
        if admission.seat != self.number() || admission.key.code == self.code() {
            return Err(BAD.into());
        }
        Ok(Self {
            client: self.client.clone(),
            endpoint: self.endpoint.clone(),
            admission,
            targeted: false,
            manifest: self.manifest.clone(),
            next: AtomicU64::new(1),
            #[cfg(feature = "host")]
            events: Default::default(),
        })
    }

    pub fn code(&self) -> &str {
        &self.admission.key.code
    }
    pub fn number(&self) -> usize {
        self.admission.seat
    }

    fn check(&self, pos: Position) -> Result<Position, String> {
        if pos.observation.pack_id != self.manifest.pack
            || pos.observation.pack_hash != self.manifest.catalog
            || pos.observation.pack_version != self.manifest.pack_version
            || pos.observation.ruleset_id != self.manifest.ruleset
            || pos.observation.ruleset_version != self.manifest.rules_version
            || pos.observation.view.viewer != self.number()
            || (pos.post_game_reveal.is_some() && !pos.finished())
            || (pos.final_zones.is_some() && (!pos.finished() || pos.post_game_reveal.is_none()))
        {
            return Err(BAD.into());
        }
        if pos.finished() {
            affinity::forget(&self.endpoint, self.code());
        }
        Ok(pos)
    }

    /// None while waiting for the second seat. Reconnect uses the same read.
    pub async fn read(&self) -> Result<Option<Position>, String> {
        let reply: Option<Position> = call(
            &self.client,
            &self.endpoint,
            Request::Read {
                key: self.admission.key.clone(),
            },
        )
        .await?;
        reply.map(|p| self.check(p)).transpose()
    }

    /// An explicit session replacement revokes the previous capability.
    /// Ordinary polling uses read() and never changes ownership.
    pub async fn replace_session(&mut self) -> Result<(), String> {
        self.admission.key = call(
            &self.client,
            &self.endpoint,
            Request::Replace {
                key: self.admission.key.clone(),
            },
        )
        .await?;
        #[cfg(feature = "host")]
        self.events.take();
        Ok(())
    }

    /// The archive has exactly the same frames as the live stream. No viewer parameter.
    pub async fn frame(&self, revision: u64) -> Result<Position, String> {
        let pos = call(
            &self.client,
            &self.endpoint,
            Request::Frame {
                key: self.admission.key.clone(),
                revision,
            },
        )
        .await?;
        self.check(pos)
    }

    async fn play(&self, revision: u64, decision: Decision) -> Result<Position, String> {
        Ok(self.send_play(revision, decision, false).await?.0)
    }

    /// A live board can get both the move and its clock from one stream
    /// message. Older referees and recovery reads still return a position.
    #[cfg(feature = "host")]
    pub async fn play_live(
        &self,
        revision: u64,
        decision: Decision,
    ) -> Result<(Position, Option<RoomStatus>), String> {
        self.send_play(revision, decision, self.events.get().is_some())
            .await
    }

    async fn send_play(
        &self,
        revision: u64,
        decision: Decision,
        live: bool,
    ) -> Result<(Position, Option<RoomStatus>), String> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Reply {
            Revision(u64),
            Full(Box<Position>),
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let key = self.admission.key.clone();
        let request = Request::Play {
            key: key.clone(),
            command: Command {
                id,
                revision,
                decision,
            },
        };
        let post = self.client.post(&self.endpoint);
        #[cfg(feature = "host")]
        let post = if live {
            post.header(wire::HEADER, "1")
        } else {
            post
        };
        match send(&self.endpoint, post, request).await {
            Ok(Reply::Full(position)) => return Ok((self.check(*position)?, None)),
            Ok(Reply::Revision(r)) if live && revision.checked_add(1) == Some(r) => {
                #[cfg(feature = "host")]
                if let Some(events) = self.events.get()
                    && let Ok(Some(update)) =
                        tokio::time::timeout(Duration::from_millis(750), events.next(Some(r))).await
                    && let Some(update) = self.validate_update(events, update)
                    && let Some(position) = update.position
                    && position.revision == r
                {
                    return Ok((position, Some(update.status)));
                }
            }
            Ok(_) => return Err(BAD.into()),
            Err(error) if error != OFFLINE => return Err(error),
            Err(_) => {}
        }
        // A lost acknowledgement or coalesced push is not permission to
        // replay a gesture. Only this command's receipt confirms it landed.
        let position = call(&self.client, &self.endpoint, Request::Receipt { key, id })
            .await
            .map_err(|_| OFFLINE)?;
        Ok((self.check(position)?, None))
    }

    pub async fn choose(&self, revision: u64, choice: Choice) -> Result<Position, String> {
        self.play(revision, Decision::Choose(choice)).await
    }

    pub async fn concede(&self, revision: u64) -> Result<Position, String> {
        self.play(revision, Decision::Concede).await
    }

    pub async fn abandon(&self, revision: u64) -> Result<Position, String> {
        self.play(revision, Decision::Abandon).await
    }

    /// One random move, using only a seat's public interface.
    pub async fn program_step(
        &self,
        position: &Position,
        rng: &mut Rng,
    ) -> Result<Position, String> {
        let legal = &position.observation.view.legal_choices;
        if legal.is_empty() || position.finished() {
            return Err("No choice due.".into());
        }
        self.choose(
            position.revision,
            legal[rng.below(legal.len() as u64) as usize],
        )
        .await
    }
}

fn room_endpoint(address: &str) -> Result<String, String> {
    let endpoint = if address == HOSTED_ADDRESS || address == BETA_ADDRESS {
        format!("{address}{PATH}")
    } else {
        let address = address
            .parse::<SocketAddrV4>()
            .ok()
            .filter(|a| a.ip() == &Ipv4Addr::LOCALHOST && a.port() != 0)
            .ok_or("Use the configured room server or 127.0.0.1 and a port number.")?;
        format!("http://{address}{PATH}")
    };
    Ok(endpoint)
}

fn connection(address: &str) -> Result<(reqwest::Client, String), String> {
    let endpoint = room_endpoint(address)?;
    // Workspace builds unify reqwest features with the desktop updater.
    // Its rustls-no-provider feature requires this even for HTTP clients.
    #[cfg(feature = "desktop-tls")]
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    // Drop an idle connection before the referee's 15-second idle close.
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        // The beta referee stops when idle. Its first request waits while the machine starts.
        .timeout(Duration::from_secs(if address == BETA_ADDRESS {
            20
        } else {
            5
        }))
        .pool_idle_timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| OFFLINE)?;
    Ok((client, endpoint))
}

async fn call<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    request: Request,
) -> Result<T, String> {
    with_access(client, url, request, None).await
}

async fn with_access<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    request: Request,
    access: Option<&str>,
) -> Result<T, String> {
    let mut post = client.post(url);
    if let Some(token) = access {
        post = post.bearer_auth(token);
    }
    send(url, post, request).await
}

async fn send<T: serde::de::DeserializeOwned>(
    url: &str,
    mut post: reqwest::RequestBuilder,
    request: Request,
) -> Result<T, String> {
    let session_entry = matches!(
        request,
        Request::SessionEnter { .. } | Request::SessionCatalog { .. }
    );
    let body = serde_json::to_vec(&request).map_err(|_| BAD)?;
    let limit = if matches!(request, Request::SetProgramDecks { .. }) {
        PROGRAM_DECK_LIMIT
    } else {
        REQUEST_LIMIT
    };
    if body.len() > limit {
        return Err("Room request too large.".into());
    }
    if let Some(code) = affinity::seat(&request) {
        post = affinity::prefer(post, url, code);
    }
    let mut response = post
        .header("Content-Type", "application/json")
        .header(FINAL_ZONES_HEADER, "1")
        .body(body)
        .send()
        .await
        .map_err(|e| if e.is_timeout() && matches!(request, Request::Read { .. }) { TROUBLE } else { OFFLINE })?;
    if !response.status().is_success() {
        if matches!(response.status().as_u16(), 403 | 404)
            && let Some(code) = affinity::seat(&request)
        {
            affinity::forget(url, code);
        }
        return Err(match response.status().as_u16() {
            400 if matches!(request, Request::RoomPreview { .. }) => NO_PREVIEW,
            400 if matches!(request, Request::Enter { rewind: true, .. }) => {
                "This referee doesn’t support rewind yet."
            }
            400 if session_entry => SESSION_UNSUPPORTED,
            423 => "You already have an open session. Return to it or leave it first.",
            401 => "Online play isn't available for this account. Check your account in Settings.",
            403 => SEAT_REPLACED,
            404 => NO_ROOM,
            409 => "Room full or position changed. Read the position again.",
            415 => UNSUPPORTED_GAME,
            422 => MISMATCH,
            425 => QUEUED,
            429 => "Too many requests from this account or network. Wait a minute and try again.",
            // The referee's own limits, or Fly's proxy when the machine is at its limit.
            503 => BUSY,
            // Fly's proxy cannot reach a healthy referee, or the account service is down.
            500 | 502 | 504 => TROUBLE,
            _ => BAD,
        }
        .into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
        if bytes.len() + chunk.len() > RESPONSE_LIMIT {
            return Err(BAD.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    affinity::received(response.headers(), url, &request, &bytes);
    serde_json::from_slice(&bytes).map_err(|_| BAD.into())
}

#[cfg(test)]
mod endpoint_tests {
    use super::*;
    #[test]
    fn every_app_version_names_its_online_engine_identity() {
        let version = env!("CARGO_PKG_VERSION");
        assert!(
            WIRE_ENGINES.iter().any(|(app, ..)| *app == version),
            "Add {version} to WIRE_ENGINES with the engine identities the hosted referees accept"
        );
        for app in [
            "0.2.0", "0.2.1", "0.2.2", "0.2.3", "0.2.4", "0.3.0", "0.3.1", "0.3.2", "0.3.3",
            "0.3.4", "0.3.5", "0.3.6", "0.3.7", "0.3.8", "0.3.9", "0.3.10", "0.3.11",
        ] {
            assert_eq!(wire_engine(app, false), "0.1.40");
        }
        for app in ["0.2.0", "0.2.1", "0.2.2"] {
            assert_eq!(wire_engine(app, true), app);
        }
        // 0.2.3 players, later versions and the beta referee meet in beta-format rooms.
        assert_eq!(wire_engine("0.2.3", true), "0.2.3");
        assert_eq!(wire_engine("0.2.4", true), "0.2.3");
        assert_eq!(wire_engine("0.3.0", true), "0.2.3");
        assert_eq!(wire_engine("0.3.1", true), "0.2.3");
        assert_eq!(wire_engine("0.3.2", true), "0.2.3");
        assert_eq!(wire_engine("0.3.3", true), "0.2.3");
        assert_eq!(wire_engine("0.3.4", true), "0.2.3");
        assert_eq!(wire_engine("0.3.6", true), "0.2.3");
        assert_eq!(wire_engine("0.3.7", true), "0.2.3");
        assert_eq!(wire_engine("0.3.8", true), "0.2.3");
        assert_eq!(wire_engine("0.3.9", true), "0.2.3");
        assert_eq!(wire_engine("0.3.10", true), "0.2.3");
        assert_eq!(wire_engine("0.3.11", true), "0.2.3");
        assert_eq!(wire_engine("9.9.9", false), "9.9.9");
        assert_eq!(wire_engine("9.9.9", true), "9.9.9");
    }
    #[test]
    fn native_relaunch_keeps_the_seat_and_channel_but_starts_new_receipts() {
        for beta in [false, true] {
            let saved = serde_json::json!({
                "admission": {"key":{"code":"ROOMCODE0001","token":"x".repeat(64)},"seat":1},
                "manifest":{"protocol":2,"engine":"1","pack":"sample","catalog":"abc","pack_version":"1",
                    "ruleset":"sample","rules_version":"1","format":null},
                "targeted":true,"beta":beta,"next":42
            });
            let seat = Seat::from_credential(serde_json::from_value(saved).unwrap()).unwrap();
            let mut restored = Seat::from_credential(seat.credential().unwrap()).unwrap();
            assert_eq!(restored.code(), seat.code());
            assert_eq!(restored.number(), 1);
            assert_eq!(restored.manifest, seat.manifest);
            assert_eq!(restored.endpoint, seat.endpoint);
            assert_eq!(restored.endpoint.starts_with(BETA_ADDRESS), beta);
            assert_eq!(restored.hosted_channel(), Ok(beta));
            restored.endpoint = connection("127.0.0.1:8787").unwrap().1;
            assert!(restored.hosted_channel().is_err());
            assert!(restored.targeted);
            assert!(restored.next.load(Ordering::Relaxed) > 42);
        }
    }

    #[test]
    fn only_the_pinned_https_origin_and_local_ipv4_are_allowed() {
        assert_eq!(
            connection(HOSTED_ADDRESS).unwrap().1,
            "https://tcggym-rooms.fly.dev/rooms/v2"
        );
        assert_eq!(
            connection(BETA_ADDRESS).unwrap().1,
            "https://tcggym-rooms-beta.fly.dev/rooms/v2"
        );
        for host in [
            "http://tcggym-rooms.fly.dev",
            "http://tcggym-rooms-beta.fly.dev",
            "https://tcggym-rooms-beta.fly.dev.example.org",
            "https://tcggym-rooms-beta.fly.dev@evil.invalid",
            "https://tcggym-rooms-alpha.fly.dev",
            "https://tcggym-rooms.fly.dev.example.org",
            "https://tcggym-rooms.fly.dev@evil.invalid",
            "192.0.2.1:1234",
        ] {
            assert!(connection(host).is_err());
        }
    }
}
