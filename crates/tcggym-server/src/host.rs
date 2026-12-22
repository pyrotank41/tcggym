//! A single writer publishes each transition only after its Postgres commit.
pub mod alerts;
mod capacity;
mod clock;
mod limits;
mod local;
mod program_decks;
mod sessions;
pub use local::LocalRoom;
mod push;
mod refs;
mod rewind;
mod rollout;
mod store;
use super::*;
use clock::Clock;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Response, StatusCode as Status,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::value::RawValue;
use std::{
    collections::HashMap,
    convert::Infallible,
    sync::{Arc, Mutex},
    time::Instant,
};
pub use store::{Records, WriterHeld};
use tcggym_engine::{Game, Loader, State};
use tokio::{
    net::TcpListener,
    sync::{Mutex as AsyncMutex, Semaphore, watch},
};

type Result<T> = std::result::Result<T, Status>;
const PROGRAM_ONLINE_MS: u64 = 30_000;
const LOBBY_IDLE_MS: u64 = 600_000;
const QUEUE_LIFETIME_MS: u64 = 3_600_000;
const SEAT_LIFETIME_MS: u64 = 3_600_000;
/// Positions kept in memory for each seat: the live one, and the one before
/// for a move being retried. Older ones come back from the durable log.
const HOT_FRAMES: usize = 2;
tokio::task_local! { static ACK_ONLY: bool; }
const INVALID: Status = Status::UNPROCESSABLE_ENTITY;
const FULL: Status = Status::SERVICE_UNAVAILABLE;
/// An idle reused connection closes after this. Fly's proxy keeps idle
/// connections to the app for about 4 seconds, so the app rarely closes first.
const IDLE: Duration = Duration::from_secs(15);
/// Reading and answering one request, as each connection allowed before reuse.
const REQUEST_TIME: Duration = Duration::from_secs(5);
/// A sign-in check that takes longer counts as the account service in trouble,
/// so the reply says so within the request time.
const ACCOUNT_TIME: Duration = Duration::from_secs(4);

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| FULL)?;
    Ok(bytes)
}

fn code() -> Result<String> {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    Ok(random::<12>()?
        .into_iter()
        .map(|x| ALPHABET[(x & 31) as usize] as char)
        .collect())
}

fn token() -> Result<String> {
    Ok(random::<32>()?.iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Default, Clone)]
struct Stream {
    first: usize,
    frames: Vec<Arc<Position>>,
    rewind_events: Vec<RewindEvent>,
    // The engine step is private. Only a released two-sided record uses it.
    lines: Vec<Arc<(u64, MatchLine)>>,
    refs: refs::References,
    receipts: HashMap<u64, Receipt>,
    // The latest frame as sent. A waiting seat is told the same thing often.
    wire: Option<(Arc<Position>, Arc<RawValue>)>,
    // The match log as sent, and how many lines it had. Lines are only added.
    log: Option<(usize, Arc<RawValue>)>,
}

fn on_channel(game: &Game, beta: bool) -> bool {
    // The beta rules can also contain stable formats. Those rooms must use
    // the stable release instead. Check both rules and card versions.
    crate::beta_format(game) == beta
        && (beta
            || (!game.manifest.pack_version.contains("-beta.")
                && !played_format(game)
                    .is_some_and(|f| f.allow_preview || !f.resource_variants.is_empty())))
}

struct Played {
    actor: usize,
    choice: Choice,
    decision: Option<&'static str>,
    before: [Observation; 2],
    // Only a taken card needs a visible transfer to identify its Trigger.
    places: Option<Vec<tcggym_engine::view::CardPlace>>,
}

impl Played {
    fn describe(&self, state: &State, after: &Observation) -> String {
        let before = &self.before[after.view.viewer];
        let moves = self
            .places
            .as_ref()
            .map(|places| {
                tcggym_app::moves_between(places, &state.card_places(), &before.view, &after.view)
            })
            .unwrap_or_default();
        tcggym_app::describe_choice(
            state.game(),
            self.actor,
            before,
            &after.view,
            &self.choice,
            self.decision,
            &moves,
        )
    }
}

impl Stream {
    /// The latest position, written out once and shared by every read and push.
    /// A finished one is written each time: its fields depend on the client.
    fn latest(&mut self) -> Result<Option<Arc<RawValue>>> {
        let Some(frame) = self.frames.last() else {
            return Ok(None);
        };
        if let Some((_, body)) = self.wire.as_ref().filter(|(of, _)| Arc::ptr_eq(of, frame)) {
            return Ok(Some(body.clone()));
        }
        let body: Arc<RawValue> = serde_json::value::to_raw_value(frame.as_ref())
            .map_err(|_| FULL)?
            .into();
        if frame.finished() {
            return Ok(Some(body));
        }
        self.wire = Some((frame.clone(), body.clone()));
        Ok(Some(body))
    }

    fn match_log(&self, both: bool) -> Vec<MatchLine> {
        self.lines
            .iter()
            .map(|entry| {
                let mut line = entry.1.clone();
                if both {
                    line.revision = entry.0;
                }
                line
            })
            .collect()
    }
    /// The seat's own match log, written out once for all who ask.
    fn log(&mut self) -> Result<Arc<RawValue>> {
        if let Some((_, body)) = self.log.as_ref().filter(|(n, _)| *n == self.lines.len()) {
            return Ok(body.clone());
        }
        let lines: Vec<_> = self.lines.iter().map(|entry| &entry.1).collect();
        let body: Arc<RawValue> = serde_json::value::to_raw_value(&lines)
            .map_err(|_| FULL)?
            .into();
        self.log = Some((lines.len(), body.clone()));
        Ok(body)
    }

    fn record(
        &mut self,
        state: &State,
        viewer: usize,
        acted: bool,
        meta: &Meta,
        played: Option<&Played>,
    ) {
        let conceded_by = meta.conceded_by;
        let timeout = meta.timeout.clone();
        let mut observation = state.observe(viewer);
        // Keep the other deck private even when its recipe is public.
        observation.decks[1 - viewer] = None;
        // The engine save fingerprint covers both private recipes. Only
        // the public catalog fingerprint belongs in the seat protocol.
        observation.pack_hash = meta.manifest.catalog.clone();
        let finished = timeout.is_some() || state.is_over() || conceded_by.is_some();
        if finished {
            observation.view.legal_choices.clear();
            observation.view.decision_maker = None;
            observation.view.prompt = None;
        }
        // Describe with engine handles before translating them. Only publish
        // the sentence if this viewer actually gets a new position below.
        let sentence = played.map(|p| (p.actor, p.describe(state, &observation)));
        let mut references = self.refs.clone();
        references.translate(&mut observation);
        // While the other player is deciding, changes within the effect
        // queue alone must not produce updates or advance a public cursor.
        if !finished
            && !acted
            && self.frames.last().is_some_and(|last| {
                last.observation.view == observation.view
                    && last.observation.known_order == observation.known_order
                    && last.observation.known_top == observation.known_top
            })
        {
            return;
        }
        // Keep the legacy reveal list and its chat offsets for older clients.
        let previous = self.frames.last();
        let mut reveals = previous.map_or_else(Vec::new, |last| last.reveals.clone());
        let revision = (self.first + self.frames.len()) as u64;
        // A restore preserves the reveal history. Returning to an earlier
        // turn must not announce its old reveals as new information.
        if !self.rewind_events.last().is_some_and(|e| e.to_revision == revision) {
            record::append_reveals(&mut reveals, previous.map(|p| &p.observation), &observation);
        }
        let mut push = |seat, text| {
            self.lines.push(Arc::new((
                meta.private_revision,
                MatchLine {
                    revision,
                    seat,
                    text,
                },
            )));
        };
        let mut described_reveal = false;
        if let Some((actor, text)) = sentence {
            described_reveal = actor != viewer && text.starts_with("Opponent revealed ");
            push(actor, text);
        }
        for (seat, card) in &reveals[previous.map_or(0, |p| p.reveals.len())..] {
            if !described_reveal || *seat == viewer {
                let who = if *seat == viewer { "You" } else { "Opponent" };
                push(*seat, format!("{who} revealed {card}."));
            }
        }
        let view = &observation.view;
        if let Some(last) = previous
            && (last.observation.view.turn != view.turn
                || last.observation.view.phase != view.phase)
        {
            let whose = if view.active == viewer {
                "Your"
            } else {
                "Opponent’s"
            };
            push(
                view.active,
                format!("Turn {} · {whose} {} phase.", view.turn, view.phase),
            );
        }
        // A compact subscriber writes the new frame directly. Do not keep
        // a previous HTTP read alive after it leaves the recent frames.
        self.wire = None;
        self.refs = references;
        let final_zones = (finished && meta.post_game_reveal && meta.program_seat.is_none())
            .then(|| record::review_zones(state)).flatten();
        self.frames.push(Arc::new(Position {
            post_game_reveal: final_zones.as_ref().map(|z| PostGameReveal::from_zones(&z[1 - viewer])),
            final_zones,
            reveals,
            revision,
            observation,
            conceded_by,
            timeout,
        }));
    }

    fn receipt(&self, id: u64) -> Result<Arc<Position>> {
        let receipt = self.receipts.get(&id).ok_or(Status::NOT_FOUND)?;
        let index = receipt.frame.checked_sub(self.first).ok_or(FULL)?;
        self.frames.get(index).cloned().ok_or(FULL)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Member {
    #[serde(skip)] // authoritative account links live in the indexed SQL columns
    owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    program_id: Option<String>,
    digest: [u8; 32],
    deck: Deck,
    program: Option<Program>,
}

fn digest(bytes: impl AsRef<[u8]>) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

#[derive(Clone, Serialize, Deserialize)]
struct Target {
    // Keep the creator's consent flow across restarts and paired rematches.
    #[serde(default)]
    shares_on_ready: bool,
    id: String,
    account: String,
    person: String,
    created: u64,
    pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reply: Option<(u64, InviteStatus)>,
}

impl Target {
    fn shares_on_ready(app_version: Option<&str>) -> bool {
        app_version
            .and_then(|raw| tcggym_app::cards::stable(raw).ok())
            .is_some_and(|v| (v.major, v.minor, v.patch) >= (0, 3, 4))
    }

    fn queued(&self) -> bool {
        self.pending && matches!(self.reply, Some((_, InviteStatus::Queued { .. })))
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedMessage {
    annotation: Annotation,
    revisions: [u64; 2],
}

#[derive(Clone, Serialize, Deserialize)]
struct Meta {
    #[serde(default, skip_serializing_if = "no_pending")]
    pending: [Option<[u8; 32]>; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    program_deck: Option<Deck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edited_from: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    rewind: bool,
    #[serde(default = "disabled_rewind_limit")]
    rewind_limit: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    take_backs: Option<rewind::Journal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    #[serde(default)]
    names: [Option<String>; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accepted_offer: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    messages: Vec<SavedMessage>,
    #[serde(default)]
    message_refill: [u64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<Target>,
    // A vacant program seat stays reserved across ready expiry and rematch.
    program_seat: Option<usize>,
    // Pre-existing rooms never agreed to a reveal.
    #[serde(default)]
    post_game_reveal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chosen_program: Option<String>,
    manifest: Manifest,
    members: [Option<Member>; 2],
    invite: Option<String>,
    rematch_code: String,
    generation: u64,
    ready: [bool; 2],
    ready_until: Option<u64>,
    changed: u64,
    clock: Clock,
    private_revision: u64,
    conceded_by: Option<usize>,
    timeout: Option<Timeout>,
}

fn no_pending(pending: &[Option<[u8; 32]>; 2]) -> bool {
    pending == &[None, None]
}

impl Meta {
    fn match_game(&self, base: &Arc<Game>) -> Result<Arc<Game>> {
        let decks = self.members.each_ref().map(|m| m.as_ref().map(|m| &m.deck));
        record::match_game(base, &self.manifest, decks).map_err(|_| INVALID)
    }
}

#[derive(Clone)]
struct Room {
    points: Vec<rewind::Point>,
    game: Arc<Game>,
    meta: Meta,
    state: Option<State>,
    streams: [Stream; 2],
    // Held from reading the room until its change is committed and
    // published. Commits for different rooms overlap; one room's never do.
    turn: Arc<AsyncMutex<()>>,
    updates: watch::Sender<()>,
    // Open streams each seat may still add.
    listeners: [Arc<Semaphore>; 2],
}

/// One in use, and one or two dropped connections nobody has noticed yet.
fn listeners() -> [Arc<Semaphore>; 2] {
    std::array::from_fn(|_| Arc::new(Semaphore::new(3)))
}

impl Room {
    fn new(
        game: Arc<Game>,
        manifest: Manifest,
        invite: Option<String>,
        program_seat: Option<usize>,
        post_game_reveal: bool,
        now: u64,
    ) -> Result<Self> {
        let meta = Meta {
            pending: Default::default(),
            rewind: false,
            rewind_limit: Some(0),
            session_id: None,
            program_deck: None,
            edited_from: None,
            names: Default::default(),
            accepted_offer: None,
            take_backs: None,
            messages: Vec::new(),
            message_refill: [0; 2],
            target: None,
            program_seat,
            post_game_reveal: program_seat.is_none() && post_game_reveal,
            chosen_program: None,
            manifest,
            members: Default::default(),
            invite,
            rematch_code: code()?,
            generation: 0,
            ready: [false; 2],
            ready_until: None,
            changed: now,
            clock: Clock::new(
                if program_seat.is_some() {
                    Timer::Off
                } else {
                    Timer::Store
                },
                now,
            ),
            private_revision: 0,
            conceded_by: None,
            timeout: None,
        };
        Ok(Self {
            points: Vec::new(),
            game,
            meta,
            state: None,
            streams: Default::default(),
            turn: Default::default(),
            updates: watch::channel(()).0,
            listeners: listeners(),
        })
    }
    // The durable command log supplies older replies. Advance only the private
    // buffer offset, preserving each seat's wire numbering and idempotency.
    fn compact(&mut self) {
        for stream in &mut self.streams {
            let evicted = stream.frames.len().saturating_sub(HOT_FRAMES);
            stream.frames.drain(..evicted);
            stream.first += evicted;
        }
    }

    fn old_reply(&self, viewer: usize, request: &Request) -> Result<Option<usize>> {
        let stream = &self.streams[viewer];
        let frame = match request {
            Request::Frame { revision, .. }
                if self.ended() || self.previewable(viewer, *revision) =>
            {
                usize::try_from(*revision).map_err(|_| INVALID)?
            }
            Request::Receipt { id, .. } => stream.receipts.get(id).ok_or(Status::NOT_FOUND)?.frame,
            Request::Play { command, .. } => {
                let Some(r) = stream.receipts.get(&command.id) else {
                    return Ok(None);
                };
                if r.fingerprint != digest(json(command)?) {
                    return Err(Status::CONFLICT);
                }
                r.frame
            }
            _ => return Ok(None),
        };
        Ok((frame < stream.first).then_some(frame))
    }

    fn ended(&self) -> bool {
        self.streams[0].frames.last().is_some_and(|p| p.finished())
    }
    fn expired(&self, now: u64) -> bool {
        // Keep active matches, including ones waiting on a private prompt.
        let age = now.saturating_sub(self.meta.changed);
        if self.state.is_none() {
            return age >= LOBBY_IDLE_MS
                || self.meta.target.as_ref().is_some_and(|t| {
                    t.queued() && now.saturating_sub(t.created) >= QUEUE_LIFETIME_MS
                });
        }
        self.ended() && age >= SEAT_LIFETIME_MS
    }
    fn clock_or_state_changed(&self, next: &Self) -> bool {
        self.meta.clock.view.paused != next.meta.clock.view.paused
            || self.meta.clock.view.overtime_turn != next.meta.clock.view.overtime_turn
            || self.ended() != next.ended()
            || self.meta.generation != next.meta.generation
            || self.meta.take_backs != next.meta.take_backs
    }
    fn seat(&self, key: &Key) -> Result<usize> {
        let hash = digest(&key.token);
        self.meta
            .members
            .iter()
            .position(|p| p.as_ref().is_some_and(|m| m.digest == hash))
            .ok_or(Status::FORBIDDEN)
    }
    fn reset(&mut self, now: u64) {
        let m = &mut self.meta;
        m.chosen_program = None;
        m.generation += 1;
        m.ready = [false; 2];
        m.ready_until = None;
        m.changed = now;
    }
    fn join(&mut self, seat: usize, member: Member, now: u64) -> Result<()> {
        let m = &mut self.meta;
        if self.state.is_some() || m.members[seat].is_some() {
            return Err(Status::CONFLICT);
        }
        if member.program.is_some() != (m.program_seat == Some(seat)) {
            return Err(Status::FORBIDDEN);
        }
        if member.owner.is_some() && m.members.iter().flatten().any(|p| p.owner == member.owner) {
            return Err(Status::FORBIDDEN);
        }
        if let Some(t) = &mut m.target {
            if matches!(t.reply, Some((_, InviteStatus::Declined { .. }))) {
                return Err(Status::CONFLICT);
            }
            if seat != 1
                || member.owner.as_ref() != Some(&t.account)
                || member.program_id.as_ref() != Some(&t.id)
                || m.members[0].as_ref().and_then(|p| p.owner.as_ref()) != Some(&t.person)
            {
                return Err(Status::FORBIDDEN);
            }
            t.pending = false;
            t.reply = None;
        }
        if m.program_seat == Some(seat)
            && m.program_deck.as_ref().is_some_and(|d| *d != member.deck)
        {
            return Err(Status::CONFLICT);
        }
        m.members[seat] = Some(member);
        m.match_game(&self.game)?;
        if m.members.iter().all(Option::is_some) {
            m.invite = None;
        }
        if m.program_seat.is_some() && m.session_id.is_none() {
            m.clock = Clock::new(Timer::Off, now);
        }
        self.reset(now);
        Ok(())
    }
    fn time_budget(&self, viewer: usize) -> Option<u64> {
        let due = self.state.as_ref().and_then(State::decision_maker);
        (!self.ended() && due == Some(viewer))
            .then(|| self.meta.clock.budget())
            .flatten()
    }
    fn beat(&self, viewer: usize) -> ClockBeat {
        let view = self.rewind_view(viewer);
        ClockBeat {
            clock: self.meta.clock.view.clone(),
            time_budget_ms: self.time_budget(viewer),
            cooldown_ms: view.as_ref().map_or(0, |v| v.cooldown_ms),
            left_ms: view.and_then(|v| v.pending).map_or(0, |p| p.left_ms),
        }
    }
    fn status(&self, viewer: usize) -> RoomStatus {
        RoomStatus {
            match_log: self
                .state
                .as_ref()
                .map(|_| self.streams[viewer].match_log(false)),
            ..self.brief(viewer)
        }
    }
    /// A brief status as sent, with the match log put back. The log is most of
    /// a status and grows all game, so it is not copied line by line.
    fn full(&mut self, viewer: usize, brief: &RoomStatus) -> Result<String> {
        let body = serde_json::to_string(brief).map_err(|_| FULL)?;
        if self.state.is_none() {
            return Ok(body);
        }
        let log = self.streams[viewer].log()?;
        Ok(format!("{{\"match_log\":{},{}", log.get(), &body[1..]))
    }
    /// The status without the match log.
    fn brief(&self, viewer: usize) -> RoomStatus {
        let m = &self.meta;
        let me = m.members[viewer].as_ref().unwrap();
        let chosen_by = if m.program_seat == Some(viewer)
            && me.owner.is_some()
            && me.program_id.is_some()
            && me.program_id == m.chosen_program
            && m.ready[1 - viewer]
        {
            m.members[1 - viewer].as_ref().and_then(|p| p.owner.clone())
        } else {
            None
        };
        RoomStatus {
            rewind: m.rewind,
            rewind_limit: m.rewind_limit,
            session_id: m.session_id.clone(),
            program_deck: if viewer == 0 {
                m.program_deck.clone()
            } else {
                None
            },
            names: m.names.clone(),
            lobby_ms: None,
            peer_away: false,
            take_back: self.rewind_view(viewer),
            rewind_events: self.streams[viewer].rewind_events.clone(),
            chat_enabled: me.owner.is_some() && (me.program.is_none() || me.program_id.is_some()),
            messages: self.messages(Some(viewer)),
            match_log: None,
            invite_status: m
                .target
                .as_ref()
                .filter(|_| viewer == 0)
                .and_then(|t| t.reply.as_ref().map(|(_, status)| status.clone())),
            chosen_by,
            post_game_reveal: m.post_game_reveal,
            program_id: m.members[1 - viewer]
                .as_ref()
                .and_then(|p| p.program_id.clone())
                .or_else(|| {
                    m.target
                        .as_ref()
                        .filter(|_| viewer == 0 && m.session_id.is_some())
                        .map(|t| t.id.clone())
                }),
            own_deck: m.members[viewer].as_ref().unwrap().deck.clone(),
            manifest: m.manifest.clone(),
            generation: m.generation,
            joined: m.members.each_ref().map(Option::is_some),
            ready: m.ready,
            programs: m
                .members
                .each_ref()
                .map(|p| p.as_ref().and_then(|p| p.program.clone())),
            invite: m.invite.clone(),
            started: self.state.is_some(),
            clock: m.clock.view.clone(),
            time_budget_ms: self.time_budget(viewer),
        }
    }
    fn deal(&mut self, seed: u64) -> Result<()> {
        if self.meta.rewind {
            if !matches!(self.meta.rewind_limit, Some(2 | 5) | None) || !self.game.supports_rewind()
            {
                return Err(INVALID);
            }
            self.points.clear();
            self.meta.take_backs = Some(rewind::Journal::new());
        }
        let m = &self.meta;
        let game = m.match_game(&self.game)?;
        if m.members.iter().any(Option::is_none) {
            return Err(INVALID);
        }
        let decks = record::deck_ids(m.members.each_ref().map(|m| &m.as_ref().unwrap().deck));
        self.state = Some(State::new(game, seed, &decks).map_err(|_| INVALID)?);
        self.record(None);
        Ok(())
    }
    fn confirm(
        &mut self,
        viewer: usize,
        generation: u64,
        manifest: Manifest,
        now: u64,
    ) -> Result<()> {
        let m = &mut self.meta;
        if self.state.is_some()
            || generation != m.generation
            || manifest != m.manifest
            || m.members.iter().any(Option::is_none)
        {
            return Err(Status::CONFLICT);
        }
        // Named games require finished-record access. A session or older
        // client must authenticate the choice. Never upgrade a private Ready.
        if let Some(target) = &m.target {
            if viewer == 0 && m.session_id.is_none() && target.shares_on_ready {
                m.chosen_program = Some(target.id.clone());
            }
            // Also check a restored lobby where the person was already ready.
            if (viewer == 0 || m.ready[0]) && m.chosen_program.as_ref() != Some(&target.id) {
                return Err(Status::FORBIDDEN);
            }
        }
        m.ready[viewer] = true;
        m.ready_until.get_or_insert(now + 90_000);
        if m.ready == [true; 2] {
            m.clock = Clock::new(m.clock.view.timer, now);
            m.ready_until = None;
            m.changed = now;
            self.deal(u64::from_le_bytes(random()?))?;
        }
        Ok(())
    }
    /// Move only the clock of a running game, in place. False leaves the room
    /// untouched for `advance`: a lobby, an open proposal, or a clock that has
    /// just ended the game, which must be committed before anyone sees it.
    fn run_clock(&mut self, now: u64) -> bool {
        let Some(state) = self.state.as_ref() else {
            return false;
        };
        if self.ended() || self.proposal_open() {
            return false;
        }
        let mut clock = self.meta.clock.clone();
        if clock.advance(state, now).is_some() {
            return false;
        }
        self.set_clock(clock);
        true
    }
    /// The seat was heard from. Same rules as `run_clock`.
    fn heard(&mut self, viewer: usize, now: u64) -> bool {
        if !self.run_clock(now) {
            return false;
        }
        let mut clock = self.meta.clock.clone();
        clock.contact(viewer, now, self.state.as_ref().and_then(State::decision_maker));
        self.set_clock(clock);
        true
    }
    /// Look at the room with its clock run up to `now`, then put the clock back.
    /// The stored one last ran when somebody did something, which would tell
    /// the other seat that they did.
    fn at<T>(&mut self, now: u64, look: impl FnOnce(&mut Self) -> T) -> T {
        let kept = self.meta.clock.clone();
        if let Some(state) = self.state.as_ref().filter(|_| !self.proposal_open()) {
            let mut clock = kept.clone();
            if clock.advance(state, now).is_none() {
                self.meta.clock = clock;
            }
        }
        let seen = look(self);
        self.meta.clock = kept;
        seen
    }
    fn set_clock(&mut self, clock: Clock) {
        let before = std::mem::replace(&mut self.meta.clock, clock).view;
        let after = &self.meta.clock.view;
        if before.paused != after.paused || before.overtime_turn != after.overtime_turn {
            self.updates.send_replace(());
        }
    }

    fn advance(&mut self, now: u64) -> Result<()> {
        if self.ended() {
            return Ok(());
        }
        if self.advance_proposal(now) {
            return Ok(());
        }
        if let Some(state) = &self.state {
            if let Some(end) = self.meta.clock.advance(state, now) {
                self.cancel_request();
                self.meta.timeout = Some(end);
                self.meta.changed = now;
                self.meta.private_revision += 1;
                self.record(None);
            }
        } else if self.meta.ready_until.is_some_and(|limit| now >= limit) {
            if self.meta.session_id.is_some() {
                self.meta.ready_until = None;
                self.meta.chosen_program = None;
                self.meta.ready = [false; 2];
                self.meta.generation += 1;
                return Ok(());
            }
            let missed = usize::from(self.meta.ready[0]);
            self.meta.invite = Some(code()?);
            self.meta.members[missed] = None;
            self.meta.pending[missed] = None;
            // A rotated code still reserves the program seat, but never
            // re-advertises an admitted request or a previous person's ID.
            if missed == 0 {
                self.meta.target = None;
            }
            self.meta.clock = Clock::new(
                if self.meta.program_seat.is_some() {
                    Timer::Off
                } else {
                    Timer::Store
                },
                now,
            );
            self.reset(now);
        }
        Ok(())
    }
    fn record(&mut self, actor: Option<usize>) {
        self.record_step(actor, None);
    }
    fn record_step(&mut self, actor: Option<usize>, played: Option<&Played>) {
        let force = self.proposal_open();
        let state = self.state.as_ref().unwrap();
        for (viewer, stream) in self.streams.iter_mut().enumerate() {
            stream.record(
                state,
                viewer,
                actor == Some(viewer) || force,
                &self.meta,
                played,
            );
        }
        self.mark_point();
    }
    fn play(
        &mut self,
        viewer: usize,
        command: Command,
        now: u64,
        recorded_timeout: Option<Timeout>,
    ) -> Result<Arc<Position>> {
        let stream = &self.streams[viewer];
        let fingerprint = digest(json(&command)?);
        if let Some(original) = stream.receipts.get(&command.id) {
            if original.fingerprint != fingerprint {
                return Err(Status::CONFLICT);
            }
            return stream.receipt(command.id);
        }
        if self.proposal_open() && matches!(command.decision, Decision::Choose(_)) {
            return Err(Status::CONFLICT);
        }
        let pos = stream.frames.last().ok_or(Status::CONFLICT)?;
        if pos.revision != command.revision || pos.finished() {
            return Err(Status::CONFLICT);
        }
        let state = self.state.as_mut().ok_or(Status::CONFLICT)?;
        let mut played = None;
        match command.decision {
            Decision::Choose(choice) => {
                if state.decision_maker() != Some(viewer) {
                    return Err(Status::FORBIDDEN);
                }
                let i = pos
                    .observation
                    .view
                    .legal_choices
                    .iter()
                    .position(|c| *c == choice)
                    .ok_or(INVALID)?;
                let original = *state.legal_choices().get(i).ok_or(INVALID)?;
                let before = state.card_places();
                let decision = state.public_decision();
                played = Some(Played {
                    actor: viewer,
                    choice: original,
                    decision,
                    before: std::array::from_fn(|seat| state.observe(seat)),
                    places: (decision == Some("taken")).then(|| before.clone()),
                });
                let turn = state.turn();
                let shuffled = state
                    .apply_tracking_shuffles(original)
                    .map_err(|_| INVALID)?;
                for stream in &mut self.streams {
                    stream.refs.forget(&shuffled);
                }
                self.meta.timeout =
                    recorded_timeout.or_else(|| self.meta.clock.after_move(state, turn, before));
            }
            Decision::Concede | Decision::Abandon => self.meta.conceded_by = Some(viewer),
        }
        self.cancel_request();
        self.meta.changed = now;
        self.meta.private_revision += 1;
        self.record_step(Some(viewer), played.as_ref());
        let stream = &mut self.streams[viewer];
        stream.receipts.insert(
            command.id,
            Receipt {
                command,
                engine_choice: played.as_ref().map(|p| p.choice),
                fingerprint,
                private_revision: self.meta.private_revision,
                elapsed_ms: self.meta.clock.view.elapsed_ms,
                frame: stream.first + stream.frames.len() - 1,
            },
        );
        stream.receipt(command.id)
    }

    // Shared allowlist for the in-memory referee and the durable online record.
    fn record_bytes(&self) -> Result<Vec<u8>> {
        if !self.game.supports_online_rooms() {
            return Err(Status::UNSUPPORTED_MEDIA_TYPE);
        }
        if !self.ended() || self.meta.program_seat.is_none() {
            return Err(Status::NOT_FOUND);
        }
        let meta = &self.meta;
        let state = self.state.as_ref().ok_or(FULL)?;
        let mut receipts = self
            .streams
            .iter()
            .enumerate()
            .flat_map(|(seat, s)| s.receipts.values().map(move |r| (seat, r)))
            .collect::<Vec<_>>();
        receipts.sort_by_key(|(_, r)| r.private_revision);
        let mut commands = Vec::with_capacity(receipts.len());
        for (seat, r) in receipts {
            commands.push(RecordedCommand {
                revision: r.private_revision,
                seat,
                id: r.command.id.to_string(),
                decision_revision: r.command.revision,
                elapsed_ms: r.elapsed_ms,
                decision: r.command.decision,
                engine_choice: r.engine_choice,
            });
        }
        let decks = meta
            .members
            .each_ref()
            .map(|p| p.as_ref().unwrap().deck.clone());
        let game = state.game();
        let card_ids = record::deck_ids(decks.each_ref()).map(|id| {
            let deck = &game.decks[game.deck_index(id).unwrap()];
            deck.cards
                .iter()
                .map(|&i| game.cards[i].id.clone())
                .collect()
        });
        let mut result = self.result().ok_or(FULL)?;
        // v1 readers accept extensions inside result, but reject new record fields.
        if !meta.messages.is_empty() {
            result["messages"] = serde_json::json!(self.messages(None));
        }
        result["match_logs"] =
            serde_json::json!(self.streams.each_ref().map(|s| s.match_log(true)));
        if let Some(journal) = &meta.take_backs {
            result["rewind_enabled"] = serde_json::json!(true);
            result["rewound"] = serde_json::json!(journal.count());
            result["restorations"] = serde_json::json!(journal.restorations());
        }
        let body = json(&PostGameRecord {
            version: if meta.rewind { 2 } else { 1 },
            manifest: meta.manifest.clone(),
            timer: meta.clock.view.timer,
            seed: state.seed().to_string(),
            decks,
            card_ids,
            commands,
            revision: meta.private_revision,
            result,
            final_hash: state.state_hash(),
        })?;
        if body.len() > RESPONSE_LIMIT {
            return Err(FULL);
        }
        Ok(body)
    }

    fn messages(&self, viewer: Option<usize>) -> Vec<Annotation> {
        self.meta
            .messages
            .iter()
            .map(|saved| {
                let mut entry = saved.annotation.clone();
                if let Some(seat) = viewer {
                    entry.revision = saved.revisions[seat];
                }
                entry
            })
            .collect()
    }

    // Called under the room turn. Never contact the game clock or consume a decision.
    fn show_message(
        &mut self,
        seat: usize,
        owner: Option<&str>,
        message: RoomMessage,
        now: u64,
    ) -> Result<bool> {
        let meta = &self.meta;
        let member = meta.members[seat].as_ref().ok_or(Status::FORBIDDEN)?;
        if owner.is_none()
            || member.owner.as_deref() != owner
            || (meta.program_seat == Some(seat) && member.program_id.is_none())
            || (message.action.is_some() && meta.program_seat != Some(seat))
            || (message.name.is_some() && meta.program_seat == Some(seat))
        {
            return Err(Status::FORBIDDEN);
        }
        if message.name.as_ref().is_some_and(|name| {
            !(1..=24).contains(&name.len())
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        }) {
            return Err(Status::BAD_REQUEST);
        }
        let sent = meta
            .messages
            .iter()
            .map(|m| &m.annotation)
            .filter(|m| m.seat == seat);
        if let Some(previous) = sent.clone().find(|m| m.message.id == message.id) {
            return if previous.message == message {
                Ok(false)
            } else {
                Err(Status::CONFLICT)
            };
        }
        let state = self.state.as_ref().ok_or(Status::CONFLICT)?;
        if self.ended() {
            return Err(Status::CONFLICT);
        }
        // Two credits per sender, refilling one every five seconds. Even two
        // seats' maximum of 256 requests each leaves room for the record.
        const INTERVAL: u64 = 5_000;
        if sent.count() >= 256 || meta.message_refill[seat].saturating_sub(now) > INTERVAL {
            return Err(Status::TOO_MANY_REQUESTS);
        }
        let frame = |i: usize| self.streams[i].frames.last().ok_or(FULL);
        let saved = SavedMessage {
            revisions: [frame(0)?.revision, frame(1)?.revision],
            annotation: Annotation {
                seat,
                program_id: member.program_id.clone(),
                turn: state.turn(),
                timestamp_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| FULL)?
                    .as_millis() as u64,
                revision: meta.private_revision,
                after: frame(seat)?.reveals.len(),
                message,
            },
        };
        self.meta.message_refill[seat] = meta.message_refill[seat].max(now) + INTERVAL;
        self.meta.messages.push(saved);
        Ok(true)
    }

    fn request(&mut self, viewer: usize, req: Request, now: u64) -> Result<Vec<u8>> {
        let due = self.state.as_ref().and_then(State::decision_maker);
        self.meta.clock.contact(viewer, now, due);
        if self.proposal_open() {
            self.meta.clock.view.paused = true;
        }
        if let Request::Read { .. } = req {
            return match self.streams[viewer].latest()? {
                Some(body) => Ok(body.get().into()),
                None => json(&()),
            };
        }
        let stream = &self.streams[viewer];
        match req {
            Request::Frame { revision, .. } => {
                if !self.ended() && !self.previewable(viewer, revision) {
                    return Err(Status::CONFLICT);
                }
                json(
                    stream
                        .frames
                        .get(
                            usize::try_from(revision)
                                .map_err(|_| INVALID)?
                                .checked_sub(stream.first)
                                .ok_or(INVALID)?,
                        )
                        .ok_or(INVALID)?
                        .as_ref(),
                )
            }
            Request::Play { command, .. } => {
                let reply = self.play(viewer, command, now, None)?;
                if ACK_ONLY.try_with(|ack| *ack).unwrap_or(false) {
                    return json(&reply.revision);
                }
                // Usually the newest position, which the seat's stream sends too.
                let stream = &mut self.streams[viewer];
                if stream.frames.last().is_some_and(|p| Arc::ptr_eq(p, &reply))
                    && let Some(body) = stream.latest()?
                {
                    return Ok(body.get().into());
                }
                json(reply.as_ref())
            }
            Request::Receipt { id, .. } => json(stream.receipt(id)?.as_ref()),
            Request::RewindAct { op, .. } => {
                self.rewind_act(viewer, op, now)?;
                json(&self.status(viewer))
            }
            Request::Replace { mut key } => {
                self.cancel_request();
                key.token = token()?;
                self.meta.members[viewer].as_mut().unwrap().digest = digest(&key.token);
                json(&key)
            }
            Request::StayLobby { .. } => {
                if self.state.is_some() || self.meta.session_id.is_none() {
                    return Err(Status::CONFLICT);
                }
                self.meta.changed = now;
                let mut status = self.status(viewer);
                status.lobby_ms = Some(LOBBY_IDLE_MS);
                json(&status)
            }
            Request::Status { .. } => {
                // Only the creator can keep a queue place. Persist their last
                // poll on the regular checkpoint, never on each read.
                if viewer == 0 && self.meta.target.as_ref().is_some_and(Target::queued) {
                    self.meta.changed = now;
                }
                let mut status = self.brief(viewer);
                if self.state.is_none() && self.meta.session_id.is_some() {
                    status.peer_away =
                        self.meta.members[1 - viewer].is_some() && !self.meta.clock.connected(now);
                    status.lobby_ms =
                        Some(LOBBY_IDLE_MS.saturating_sub(now.saturating_sub(self.meta.changed)));
                }
                self.full(viewer, &status).map(String::into_bytes)
            }
            Request::Ready {
                chosen_program,
                manifest,
                generation,
                ..
            } => {
                if let Some(program) = chosen_program {
                    let m = &mut self.meta;
                    if m.ready[viewer]
                        || m.program_seat != Some(1 - viewer)
                        || m.members[1 - viewer]
                            .as_ref()
                            .and_then(|p| p.program_id.as_ref())
                            != Some(&program)
                    {
                        return Err(Status::FORBIDDEN);
                    }
                    m.chosen_program = Some(program);
                }
                self.confirm(viewer, generation, manifest, now)?;
                json(&self.status(viewer))
            }
            Request::Configure {
                generation,
                deck,
                timer,
                ..
            } => {
                if self.state.is_some() || generation != self.meta.generation {
                    return Err(Status::CONFLICT);
                }
                if matches!(timer,Timer::Custom{minutes} if !(1..=180).contains(&minutes)) {
                    return Err(INVALID);
                }
                if self.meta.session_id.is_some()
                    && timer != self.meta.clock.view.timer
                    && (viewer != 0 || self.meta.members[1].is_some())
                {
                    return Err(Status::CONFLICT);
                }
                if self.meta.program_seat == Some(viewer)
                    && self
                        .meta
                        .program_deck
                        .as_ref()
                        .is_some_and(|expected| expected != &deck)
                {
                    return Err(Status::CONFLICT);
                }
                self.meta.members[viewer].as_mut().unwrap().deck = deck;
                self.meta.match_game(&self.game)?;
                self.meta.clock = Clock::new(timer, now);
                self.reset(now);
                json(&self.status(viewer))
            }
            Request::Read { .. }
            | Request::EditSession { .. }
            | Request::SessionEnter { .. }
            | Request::SessionRead { .. }
            | Request::SessionAct { .. }
            | Request::SessionClaim { .. }
            | Request::LeaveLobby { .. }
            | Request::SessionCatalog { .. }
            | Request::ShowMessage { .. }
            | Request::Programs
            | Request::OnlinePrograms
            | Request::ProgramDecks { .. }
            | Request::SetProgramDecks { .. }
            | Request::ProgramInvites
            | Request::SetInviteStatus { .. }
            | Request::CancelInvite { .. }
            | Request::RoomPreview { .. }
            | Request::RoomManifest { .. }
            | Request::Enter { .. }
            | Request::Rematch { .. }
            | Request::Download { .. }
            | Request::History { .. }
            | Request::PostGameRecord { .. }
            | Request::Replay { .. } => unreachable!(),
        }
    }
}

fn json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| FULL)
}

#[derive(Clone, Copy)]
struct Receipt {
    engine_choice: Option<Choice>,
    command: Command,
    fingerprint: [u8; 32],
    private_revision: u64,
    elapsed_ms: u64,
    frame: usize,
}

#[derive(Clone)]
enum Gate {
    #[cfg(test)]
    Fixture(Vec<String>),
    Local {
        invite: String,
    },
    Closed,
    Accounts(Arc<tcggym_accounts::Verifier>),
    #[cfg(all(debug_assertions, room_dev))]
    LoopbackTest,
}

impl Gate {
    fn testing(&self) -> bool {
        match self {
            #[cfg(all(debug_assertions, room_dev))]
            Self::LoopbackTest => true,
            #[cfg(test)]
            Self::Fixture(_) => true,
            _ => false,
        }
    }

    async fn admit(&self, bearer: Option<&str>) -> Result<Option<String>> {
        use tcggym_accounts::{Error, Feature};
        match self {
            Self::Local { .. } if bearer.is_none() => Ok(None),
            Self::Local { .. } | Self::Closed => Err(Status::UNAUTHORIZED),
            #[cfg(test)]
            Self::Fixture(ids) => bearer
                .and_then(|s| s.strip_prefix("fixture-"))
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| ids.get(n))
                .cloned()
                .map(Some)
                .ok_or(Status::UNAUTHORIZED),
            Self::Accounts(verifier) => verifier
                .authorize(bearer.ok_or(Status::UNAUTHORIZED)?, Feature::Online)
                .await
                .map(Some)
                .map_err(|e| match e {
                    // The account service is down: report trouble, not busy.
                    Error::Unavailable => {
                        alerts::note(alerts::Kind::Accounts);
                        Status::BAD_GATEWAY
                    }
                    _ => Status::UNAUTHORIZED,
                }),
            #[cfg(all(debug_assertions, room_dev))]
            Self::LoopbackTest if bearer.is_none() => Ok(None),
            #[cfg(all(debug_assertions, room_dev))]
            Self::LoopbackTest => Err(Status::UNAUTHORIZED),
        }
    }
}

impl Request {
    fn key(&self) -> Option<&Key> {
        match self {
            Self::StayLobby { key }
            | Self::LeaveLobby { key }
            | Self::RewindAct { key, .. }
            | Self::ShowMessage { key, .. }
            | Self::CancelInvite { key }
            | Self::Status { key }
            | Self::Configure { key, .. }
            | Self::Ready { key, .. }
            | Self::Read { key }
            | Self::Frame { key, .. }
            | Self::Receipt { key, .. }
            | Self::Replace { key }
            | Self::Play { key, .. }
            | Self::Rematch { key } => Some(key),
            Self::EditSession { .. }
            | Self::SessionEnter { .. }
            | Self::SessionRead { .. }
            | Self::SessionAct { .. }
            | Self::SessionClaim { .. }
            | Self::SessionCatalog { .. }
            | Self::Programs
            | Self::OnlinePrograms
            | Self::ProgramDecks { .. }
            | Self::SetProgramDecks { .. }
            | Self::ProgramInvites
            | Self::SetInviteStatus { .. }
            | Self::RoomPreview { .. }
            | Self::RoomManifest { .. }
            | Self::Enter { .. }
            | Self::Download { .. }
            | Self::History { .. }
            | Self::Replay { .. }
            | Self::PostGameRecord { .. } => None,
        }
    }
}

struct Budget {
    start: Instant,
    left: usize,
    limit: usize,
}
impl Budget {
    fn take(&mut self) -> Result<()> {
        if self.start.elapsed() >= Duration::from_secs(1) {
            self.start = Instant::now();
            self.left = self.limit;
        }
        // The shared budget is server capacity, not one player's rate.
        self.left = self
            .left
            .checked_sub(1)
            .ok_or_else(|| alerts::busy(alerts::Kind::Connections))?;
        Ok(())
    }
}

struct Catalog {
    game: Arc<Game>,
    original: bool,
}

#[derive(Clone)]
pub struct Server {
    gate: Gate,
    start: Instant,
    base: u64,
    store: Option<Arc<store::Store>>,
    release: Option<rollout::Release>,
    /// Records off: a hosted referee keeps rooms in memory only (the beta server). A restart or an idle
    /// stop ends its rooms, and it keeps no game records, history or replays.
    memory_only: bool,
    catalogs: Arc<Vec<Catalog>>,
    rooms: Arc<AsyncMutex<HashMap<String, Room>>>,
    sessions: bool,
    presence: sessions::Presence,
    deck_publisher: Arc<Semaphore>,
    invite_polls: Arc<Mutex<HashMap<String, u64>>>,
    budget: Arc<Mutex<Budget>>,
    line: Arc<Mutex<capacity::Line>>,
    metrics: Arc<Mutex<capacity::Metrics>>,
    hosted: bool,
    /// The machine is short of CPU, or soon would be. New games wait so running ones keep up.
    strained: Arc<std::sync::atomic::AtomicBool>,
    max_rooms: usize,
    connections: usize,
    auth_slots: Arc<Semaphore>,
    in_flight: Arc<Semaphore>,
    push_slots: Arc<Semaphore>,
    push_shutdown: watch::Sender<bool>,
    idle: Duration,
}

/// The pinned release hosted by the referee, also available from the desktop directory.
pub fn one_piece_test_files() -> std::result::Result<Vec<(String, String)>, String> {
    Ok(tcggym_app::ONEPIECE_FILES
        .iter()
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect())
}

/// Every card release in `dir`, verified. Any invalid entry is an error naming it.
pub fn card_releases(
    dir: &std::path::Path,
    key: &tcggym_app::cards::PublicKey,
) -> std::result::Result<Vec<tcggym_app::cards::Cards>, String> {
    let releases =
        tcggym_app::cards::read_releases(dir, key, env!("CARGO_PKG_VERSION")).map_err(|bad| {
            let (path, error) = &bad[0];
            format!("Invalid card release {}: {error}", path.display())
        })?;
    if releases.is_empty() {
        return Err(format!("No card releases in {}.", dir.display()));
    }
    Ok(releases)
}

/// Each rules version alone and with each card release, through the same combine as the desktop,
/// so `pack_hash` and the room Manifest agree. Only exact catalog duplicates are omitted.
pub fn with_cards(
    rules: Vec<Vec<(String, String)>>,
    cards: &[tcggym_app::cards::Cards],
) -> std::result::Result<Vec<Vec<(String, String)>>, String> {
    combine(&mut Loader::default(), rules, cards)
}

fn combine(
    loader: &mut Loader,
    rules: Vec<Vec<(String, String)>>,
    cards: &[tcggym_app::cards::Cards],
) -> std::result::Result<Vec<Vec<(String, String)>>, String> {
    let version = |files: &[(String, String)]| {
        files
            .iter()
            .find(|(p, _)| p == "manifest.json")
            .and_then(|(_, m)| serde_json::from_str::<serde_json::Value>(m).ok())
            .and_then(|m| m["pack_version"].as_str().map(str::to_owned))
            .unwrap_or_default()
    };
    let all: Vec<Vec<(String, String)>> = rules
        .into_iter()
        .map(|mut files| {
            // Match the desktop archive reader for unpacked releases.
            for (name, _) in &mut files {
                if let Some(path) = name.strip_prefix("test-cards/") {
                    *name = path.to_owned();
                }
            }
            files
        })
        .collect();
    let mut known = std::collections::HashSet::new();
    let identity = |game: Game| {
        (
            game.manifest.pack_id.clone(),
            game.manifest.pack_version.clone(),
            game.pack_hash.clone(),
        )
    };
    for files in &all {
        if version(files).contains('+') {
            known.insert(identity(loader.load(files).map_err(|e| e.to_string())?));
        }
    }
    let mut combined = Vec::new();
    for files in all.iter().filter(|f| !version(f).contains('+')) {
        for release in cards {
            // Like the desktop: a combination below `min_rules` or one that doesn't load is skipped, not fatal.
            match release.combine(files) {
                Ok(Some(candidate)) => match loader.load(&candidate) {
                    Ok(game) => {
                        if known.insert(identity(game)) {
                            combined.push(candidate);
                        }
                    }
                    Err(_) => eprintln!(
                        "card release {} does not load with rules {}; skipped",
                        release.manifest.version,
                        version(files)
                    ),
                },
                Ok(None) => eprintln!(
                    "card release {} needs newer rules than {}; skipped",
                    release.manifest.version,
                    version(files)
                ),
                _ => eprintln!(
                    "card release {} does not load with rules {}; skipped",
                    release.manifest.version,
                    version(files)
                ),
            }
        }
    }
    Ok(all.into_iter().chain(combined).collect())
}

impl Server {
    /// The pinned rules, plus releases the operator unpacked (`TCGGYM_ROOM_PACKS`), each alone and
    /// combined with every public card release under `TCGGYM_CARD_RELEASES` (`<V>/{signed.json, cards.tar}`,
    /// verified with the app's pinned key). A bad card release stops the start.
    pub fn public_packs() -> std::result::Result<Self, String> {
        let mut versions = Vec::new();
        if !tcggym_app::ONEPIECE_FILES.is_empty() {
            versions.push(one_piece_test_files()?);
        }
        // Only the operator can specify previously verified, unpacked releases.
        if let Some(paths) = std::env::var_os("TCGGYM_ROOM_PACKS").filter(|s| !s.is_empty()) {
            for path in std::env::split_paths(&paths) {
                versions.push(tcggym_app::files::read_pack_files(&path)?);
            }
        }
        if versions.is_empty() {
            return Err("Set TCGGYM_ROOM_PACKS or build the referee with --features hosted-game.".into());
        }
        let cards = match std::env::var_os("TCGGYM_CARD_RELEASES").filter(|s| !s.is_empty()) {
            Some(dir) => card_releases(
                std::path::Path::new(&dir),
                &tcggym_app::cards::pinned_key()?,
            )?,
            None => Vec::new(),
        };
        // The beta server hosts only beta formats (TCGGYM_ROOM_FORMATS=beta), which also keeps its memory small.
        let beta_only = std::env::var("TCGGYM_ROOM_FORMATS").as_deref() == Ok("beta");
        let mut loader = Loader::default();
        let versions = combine(&mut loader, versions, &cards)?;
        drop(cards);
        Self::install(&mut loader, versions, beta_only)
    }

    /// Inputs come from the host's trusted installation, never the seat API.
    pub fn from_catalogs(
        versions: impl IntoIterator<Item = Vec<(String, String)>>,
    ) -> std::result::Result<Self, String> {
        Self::from_catalogs_where(versions, false)
    }

    /// Keep only the selected channel, including when the default format is a variant.
    pub fn from_catalogs_where(
        versions: impl IntoIterator<Item = Vec<(String, String)>>,
        beta_only: bool,
    ) -> std::result::Result<Self, String> {
        Self::install(&mut Loader::default(), versions, beta_only)
    }

    // Versions and formats of a game are mostly the same cards. One loader for all of them keeps each card once.
    fn install(
        loader: &mut Loader,
        versions: impl IntoIterator<Item = Vec<(String, String)>>,
        beta_only: bool,
    ) -> std::result::Result<Self, String> {
        let keep = |game: &Game| on_channel(game, beta_only);
        let mut catalogs = Vec::new();
        let mut unsupported = false;
        for mut files in versions {
            // Match the desktop archive reader for unpacked releases.
            for (name, _) in &mut files {
                if let Some(path) = name.strip_prefix("test-cards/") {
                    *name = path.to_owned();
                }
            }
            files.sort_by(|a, b| a.0.cmp(&b.0));
            if files.windows(2).any(|pair| pair[0].0 == pair[1].0) {
                return Err("Duplicate file in game release.".into());
            }
            let game = loader.load(&files).map_err(|e| e.to_string())?;
            if !game.supports_online_rooms() {
                // An extra operator folder must not disable an installed, ready game.
                eprintln!("Skipping {}. {UNSUPPORTED_GAME}", game.manifest.pack_id);
                unsupported = true;
                continue;
            }
            let manifest = Manifest::new(&game);
            if catalogs.iter().any(|c: &Catalog| manifest.matches(&c.game)) {
                return Err("Duplicate game catalog.".into());
            }
            let formats: Vec<_> = game
                .formats
                .iter()
                .filter(|f| {
                    (f.beta || f.effective_on.is_some())
                        && Some(&f.id) != manifest.format.as_ref()
                        && f.beta == beta_only
                })
                .map(|f| f.id.clone())
                .collect();
            if keep(&game) {
                catalogs.push(Catalog {
                    game: Arc::new(game),
                    original: true,
                });
            }
            for id in formats {
                let variant = record::for_format_with(loader, &files, Some(&id))?;
                let game = loader.load(&variant).map_err(|e| e.to_string())?;
                if keep(&game) {
                    catalogs.push(Catalog {
                        game: Arc::new(game),
                        original: false,
                    });
                }
            }
        }
        if catalogs.is_empty() {
            return Err(if unsupported {
                UNSUPPORTED_GAME
            } else {
                "No games installed."
            }
            .into());
        }
        Ok(Self {
            gate: Gate::Closed,
            start: Instant::now(),
            base: 0,
            store: None,
            release: None,
            memory_only: false,
            catalogs: Arc::new(catalogs),
            rooms: Arc::default(),
            sessions: false,
            presence: Default::default(),
            deck_publisher: Arc::new(Semaphore::new(1)),
            invite_polls: Default::default(),
            line: Default::default(),
            metrics: Default::default(),
            hosted: false,
            strained: Default::default(),
            max_rooms: 64,
            connections: 32,
            auth_slots: Arc::new(Semaphore::new(24)),
            in_flight: Arc::new(Semaphore::new(32)),
            push_slots: Arc::new(Semaphore::new(8)),
            push_shutdown: watch::channel(false).0,
            idle: IDLE,
            budget: Arc::new(Mutex::new(Budget {
                start: Instant::now(),
                left: 128,
                limit: 128,
            })),
        })
    }

    fn catalog(&self, required: &Manifest) -> Option<&Catalog> {
        self.catalogs.iter().find(|c| required.matches(&c.game))
    }

    /// Every installed game, one per card list and format.
    pub fn games(&self) -> impl Iterator<Item = &Arc<Game>> {
        self.catalogs.iter().map(|c| &c.game)
    }

    pub fn matching_game(&self, required: &Manifest) -> Option<Arc<Game>> {
        self.catalog(required).map(|c| c.game.clone())
    }

    /// A bare pack ID is safe only when it resolves to a single installed game.
    pub fn game(&self, pack: &str) -> Option<&Game> {
        let mut found = self
            .catalogs
            .iter()
            .filter(|c| c.original && c.game.manifest.pack_id == pack);
        let one = found.next()?;
        found.next().is_none().then_some(&one.game)
    }

    pub fn verified(mut self, project: tcggym_accounts::Project) -> Self {
        assert!(self.store.is_none());
        self.gate = Gate::Accounts(Arc::new(tcggym_accounts::Verifier::new(project)));
        self
    }

    #[cfg(all(debug_assertions, room_dev))]
    pub fn loopback_test(mut self) -> Self {
        assert!(self.store.is_none());
        self.gate = Gate::LoopbackTest;
        self
    }

    /// Hosted rooms with game records off: no database, rooms live in memory until they expire or the
    /// process stops. Account checks are unchanged. Only for a referee whose rooms may be lost (beta formats).
    pub fn without_records(mut self) -> std::io::Result<Self> {
        if !matches!(self.gate, Gate::Accounts(_)) || self.store.is_some() {
            return Err(std::io::Error::other(
                "Records off needs account checks and no database.",
            ));
        }
        self.memory_only = true;
        Ok(self)
    }

    /// Explicit opt-in only after account verification and a real writer lock (or records off).
    pub fn hosted(
        mut self,
        max_rooms: usize,
        connections: usize,
        streams: usize,
    ) -> std::io::Result<Self> {
        if !matches!(self.gate, Gate::Accounts(_))
            || (self.store.is_none() && !self.memory_only)
            || !(1..=2000).contains(&max_rooms)
            || !(32..=1024).contains(&connections)
            || !(1..=5000).contains(&streams)
        {
            return Err(std::io::Error::other("Invalid hosted room configuration."));
        }
        self.hosted = true;
        Ok(self.limits(max_rooms, connections, streams))
    }

    /// Developer load tests only: hosted room, socket and request limits
    /// on a loopback test referee.
    #[cfg(all(debug_assertions, room_dev))]
    pub fn loopback_limits(
        self,
        max_rooms: usize,
        connections: usize,
        streams: usize,
        requests: Option<usize>,
    ) -> Self {
        assert!(self.gate.testing() && self.store.is_some());
        let server = self.limits(max_rooms, connections, streams);
        if let Some(limit) = requests {
            *server.budget.lock().unwrap() = Budget {
                start: Instant::now(),
                left: limit,
                limit,
            };
        }
        server
    }

    fn limits(mut self, max_rooms: usize, connections: usize, streams: usize) -> Self {
        self.in_flight = Arc::new(Semaphore::new(connections));
        self.max_rooms = max_rooms;
        self.connections = connections;
        self.push_slots = Arc::new(Semaphore::new(streams));
        // Seats without a stream read a position and a clock every 750ms. Add moves and retries.
        let limit = (max_rooms * 8).max(512);
        self.budget = Arc::new(Mutex::new(Budget {
            start: Instant::now(),
            left: limit,
            limit,
        }));
        self
    }

    fn now(&self) -> u64 {
        self.base + self.start.elapsed().as_millis() as u64
    }

    async fn persist(&self, id: &str, prior: Option<&Room>, room: &Room, now: u64) -> Result<()> {
        if let Some(store) = &self.store {
            let start = Instant::now();
            let result = store.commit(id, prior, room, now).await;
            if self.hosted {
                self.metrics.lock().unwrap().write(start, result.is_ok());
            }
            // A failed save is trouble, not capacity: the desktop says so.
            result.map_err(sessions::write_error)?;
        }
        Ok(())
    }

    async fn tick(&self) -> Result<()> {
        if let Some(store) = &self.store {
            store.release_idle_archive(Instant::now());
        }
        let mut rooms = self.rooms.lock().await;
        let now = self.now();
        let occupied = !rooms.is_empty();
        // A room with a change in flight is left for the next tick. A request
        // that takes the turn later must wait for this lock before reading.
        let busy: std::collections::HashSet<String> = rooms
            .iter()
            .filter(|(_, r)| r.turn.try_lock().is_err())
            .map(|(id, _)| id.clone())
            .collect();
        // Keep a small number of recently completed seat sessions hot.
        // The durable log can reconstitute an evicted session on demand.
        // Without records, a few more stay for review and rematch, then go.
        let keep = if self.store.is_some() {
            Some(8)
        } else if self.memory_only {
            Some(32)
        } else {
            None
        };
        if let Some(keep) = keep {
            let mut done: Vec<_> = rooms
                .iter()
                .filter(|(id, r)| r.ended() && !busy.contains(*id))
                .map(|(id, r)| (r.meta.changed, id.clone()))
                .collect();
            done.sort_unstable();
            for (_, id) in done.iter().rev().skip(keep) {
                rooms.remove(id);
            }
        }
        let mut abandoned = Vec::new();
        let mut active = Vec::new();
        let mut turns = Vec::new();
        let mut transitions = Vec::new();
        for (id, room) in rooms.iter_mut() {
            if busy.contains(id) {
                continue;
            }
            if room.expired(now) {
                if room.state.is_none() {
                    abandoned.push(id.clone());
                }
            } else if !room.ended()
                && (room.state.is_some()
                    || room.meta.ready_until.is_some()
                    || room.meta.target.as_ref().is_some_and(Target::queued))
            {
                if room.run_clock(now) {
                    if room.meta.clock.take_unsaved(now) {
                        turns.push(room.turn.clone().try_lock_owned().map_err(|_| FULL)?);
                        active.push((id.clone(), json(&room.meta)?, room.meta.private_revision));
                    }
                    continue;
                }
                let mut next = room.clone();
                next.advance(now)?;
                turns.push(room.turn.clone().try_lock_owned().map_err(|_| FULL)?);
                if next.ended() || next.meta.generation != room.meta.generation {
                    transitions.push((id.clone(), room.clone(), next));
                    continue;
                }
                active.push((id.clone(), json(&next.meta)?, next.meta.private_revision));
                if room.clock_or_state_changed(&next) { room.updates.send_replace(()); }
                *room = next;
            }
        }
        // Reserve only the rooms being saved. In particular a single
        // missing player's clock must not lock every other room during I/O.
        rooms.retain(|id, room| !room.expired(now) || busy.contains(id));
        drop(rooms);
        for (id, prior, next) in transitions {
            self.persist(&id, Some(&prior), &next, now).await?;
            let mut rooms = self.rooms.lock().await;
            let room = rooms.get_mut(&id).ok_or(FULL)?;
            *room = next;
            room.updates.send_replace(());
        }
        if let Some(store) = &self.store {
            if store.closed() {
                return Err(FULL);
            }
            if occupied || store.has_recovered_sessions() {
                store
                    .checkpoint(&active, &abandoned, now)
                    .await
                    .map_err(|_| FULL)?;
            }
        }
        Ok(())
    }

    /// Take the turn of every room this request may change, in a fixed order,
    /// before it reads them. A finished room is restored first so that all
    /// requests for it share one turn.
    async fn turns(&self, request: &Request) -> Result<Vec<tokio::sync::OwnedMutexGuard<()>>> {
        let mut rooms = self.rooms.lock().await;
        let now = self.now();
        let mut ids = Vec::new();
        if let Some(key) = request.key() {
            if let Some(store) = &self.store
                && !rooms.contains_key(&key.code)
            {
                if store.closed() {
                    return Err(FULL);
                }
                // Never deserialize a stranger's replay just because a
                // caller knows a room code.
                drop(rooms);
                let mut room = store.for_key(self, key, now).await?;
                room.compact();
                rooms = self.rooms.lock().await;
                // A concurrent reader may already have restored the turn.
                rooms.entry(key.code.clone()).or_insert(room);
            }
            ids.push(key.code.clone());
            if let Request::Rematch { key } = request
                && let Some(old) = rooms.get(&key.code)
            {
                ids.push(old.meta.rematch_code.clone());
            }
        }
        if let Request::Enter {
            code: Some(invite), ..
        }
        | Request::SetInviteStatus { code: invite, .. } = request
            && let Some((id, _)) = rooms
                .iter()
                .find(|(_, r)| r.meta.invite.as_ref() == Some(invite) && !r.expired(now))
        {
            ids.push(id.clone());
        }
        ids.sort_unstable();
        ids.dedup();
        let turns: Vec<_> = ids
            .iter()
            .filter_map(|id| rooms.get(id))
            .map(|r| r.turn.clone())
            .collect();
        drop(rooms);
        let mut held = Vec::with_capacity(turns.len());
        for turn in turns {
            // A disconnected client must not leave another detached request
            // waiting behind a stalled commit on each retry. Never time out
            // the commit itself: it still owns the turn until publication.
            held.push(tokio::time::timeout(Duration::from_secs(1), turn.lock_owned())
                .await.map_err(|_| FULL)?);
        }
        Ok(held)
    }

    async fn registered_program(&self, owner: Option<&str>) -> Result<Option<String>> {
        match (&self.store, owner) {
            (Some(store), Some(id)) => store.program(id).await,
            _ => Ok(None),
        }
    }

    #[cfg(test)]
    async fn handle(&self, request: Request, owner: Option<String>) -> Result<Vec<u8>> {
        let program = self.registered_program(owner.as_deref()).await?;
        self.handle_as(request, owner, program).await
    }

    async fn handle_as(
        &self,
        request: Request,
        owner: Option<String>,
        program_id: Option<String>,
    ) -> Result<Vec<u8>> {
        self.handle_routed(
            request,
            owner,
            program_id,
            &mut rollout::Delivery::default(),
        )
        .await
    }

    async fn handle_routed(
        &self,
        request: Request,
        owner: Option<String>,
        program_id: Option<String>,
        delivery: &mut rollout::Delivery,
    ) -> Result<Vec<u8>> {
        if let Gate::Local { invite } = &self.gate {
            match &request {
                Request::Enter {
                    code: Some(code),
                    program: Some(_),
                    ..
                } if code == invite => {}
                Request::Enter { .. }
                | Request::Rematch { .. }
                | Request::History { .. }
                | Request::Download { .. }
                | Request::Replay { .. } => return Err(Status::FORBIDDEN),
                Request::PostGameRecord { code, key } => {
                    return self.local_record(code, key.as_ref()).await;
                }
                _ => {}
            }
        }
        match request {
            Request::ProgramDecks { program, manifest } => {
                owner.ok_or(Status::UNAUTHORIZED)?;
                return self.program_decks(&program, &manifest).await;
            }
            Request::SetProgramDecks { manifest, decks } => {
                let owner = owner.ok_or(Status::UNAUTHORIZED)?;
                let program = program_id.ok_or(Status::FORBIDDEN)?;
                return self.publish_decks(&owner, &program, manifest, decks).await;
            }
            _ => {}
        }
        if matches!(
            request,
            Request::ProgramInvites | Request::Programs | Request::OnlinePrograms
        ) {
            let account = owner.as_ref().ok_or(Status::UNAUTHORIZED)?;
            let store = self.store.as_ref().ok_or(Status::FORBIDDEN)?;
            if matches!(request, Request::Programs | Request::OnlinePrograms) {
                let mut ids = store.programs().await?;
                if matches!(request, Request::OnlinePrograms) {
                    let polls = self.invite_polls.lock().unwrap();
                    let now = self.now();
                    ids.retain(|id| {
                        polls
                            .get(id)
                            .is_some_and(|&last| now.saturating_sub(last) < PROGRAM_ONLINE_MS)
                    });
                }
                return json(&ids);
            }
            let program = program_id.ok_or(Status::FORBIDDEN)?;
            {
                let mut polls = self.invite_polls.lock().unwrap();
                let now = self.now();
                polls.retain(|_, last| now.saturating_sub(*last) < PROGRAM_ONLINE_MS);
                polls.insert(program.clone(), now);
            }
            let rooms = self.rooms.lock().await;
            let now = self.now();
            let mut list = rooms
                .values()
                .filter_map(|r| {
                    let t = r.meta.target.as_ref()?;
                    let code = r.meta.invite.as_ref()?;
                    let person = r.meta.members[0].as_ref()?.owner.as_ref()?;
                    (t.pending
                        && !matches!(t.reply, Some((_, InviteStatus::Declined { .. })))
                        && t.account == *account
                        && t.id == program
                        && t.person == *person
                        && r.meta.members[1].is_none()
                        && !r.expired(now))
                    .then_some((t.created, code, person, &r.meta, &t.reply))
                })
                .collect::<Vec<_>>();
            list.sort_unstable_by_key(|&(created, code, ..)| (created, code));
            let mut pending = list
                .into_iter()
                .take(25)
                .map(|(_, code, person, m, reply)| ProgramInvite {
                    session_id: m.session_id.clone(),
                    program_deck: m.program_deck.clone(),
                    timer: m.session_id.as_ref().map(|_| m.clock.view.timer),
                    rewind: m.rewind,
                    rewind_limit: m.rewind_limit,
                    invite_status: reply.as_ref().map(|(_, status)| status.clone()),
                    code: code.clone(),
                    public_id: person.clone(),
                    manifest: m.manifest.clone(),
                })
                .collect::<Vec<_>>();
            drop(rooms);
            if self.sessions && pending.len() < 25 {
                pending.extend(
                    self.program_offers(&program, account)
                        .await?
                        .into_iter()
                        .take(25 - pending.len()),
                );
            }
            return json(&pending);
        }
        // Records off: no post-game records, history or replays are kept.
        if self.memory_only
            && matches!(
                request,
                Request::PostGameRecord { .. }
                    | Request::History { .. }
                    | Request::Download { .. }
                    | Request::Replay { .. }
            )
        {
            return Err(Status::NOT_FOUND);
        }
        if let Request::PostGameRecord { code, key } = &request {
            let owner = owner.ok_or(Status::UNAUTHORIZED)?;
            return self
                .store
                .as_ref()
                .ok_or(FULL)?
                .record(self, code, key.as_ref(), &owner)
                .await;
        }
        if matches!(
            request,
            Request::History { .. } | Request::Download { .. } | Request::Replay { .. }
        ) {
            let owner = owner.ok_or(Status::UNAUTHORIZED)?;
            return self
                .store
                .as_ref()
                .ok_or(FULL)?
                .archive(self, request, &owner)
                .await;
        }
        let retry = if self.release.is_some()
            && owner.is_some()
            && (program_id.is_none() || matches!(request, Request::Rematch { .. }))
            && matches!(
                request,
                Request::Enter { code: None, .. }
                    | Request::SessionEnter { code: None, .. }
                    | Request::Rematch { .. }
            ) {
            Some(digest(json(&request)?))
        } else {
            None
        };
        let (request, joining) = match request {
            Request::EditSession {
                key,
                generation,
                setup,
                deck,
            } => {
                if !self.sessions || program_id.is_some() {
                    return Err(Status::FORBIDDEN);
                }
                return self
                    .edit_session(
                        key,
                        owner.ok_or(Status::UNAUTHORIZED)?,
                        generation,
                        setup,
                        deck,
                    )
                    .await;
            }
            Request::SessionEnter {
                requested_program,
                program_deck,
                rewind,
                rewind_limit,
                timer,
                manifest,
                deck,
                code,
                name,
            } => {
                if !self.sessions || self.store.is_none() {
                    return Err(Status::BAD_REQUEST);
                }
                if owner.is_none() || program_id.is_some() {
                    return Err(Status::FORBIDDEN);
                }
                sessions::validate_name(name.as_deref())?;
                if program_deck.is_some() && requested_program.is_none() {
                    return Err(INVALID);
                }
                (
                    Request::Enter {
                        rewind,
                        rewind_limit,
                        manifest,
                        deck,
                        code,
                        program: None,
                        // Sessions use signed Ready after the app terms check.
                        app_version: None,
                        has_program_seat: requested_program.is_some(),
                        requested_program,
                        post_game_reveal: None,
                    },
                    Some((name, timer, program_deck)),
                )
            }
            // A registered app can inspect installed versions before publishing.
            Request::SessionCatalog { .. } => {
                return self.session_request(request, owner, None, delivery).await;
            }
            Request::SessionAct { .. }
            | Request::SessionRead { .. }
            | Request::SessionClaim { .. } => {
                if program_id.is_some() {
                    return Err(Status::FORBIDDEN);
                }
                return self.session_request(request, owner, None, delivery).await;
            }
            other => (other, None),
        };
        let rematch = matches!(request, Request::Rematch { .. });
        // A writer builds its next position privately. While it waits, a
        // confirmed seat can still read the same committed view as a push.
        // Only the writer can publish a move or decide an expiry.
        if let Request::Read { key } | Request::Status { key } = &request {
            let mut rooms = self.rooms.lock().await;
            if let Some(room) = rooms.get_mut(&key.code)
                && room.state.is_some() && !room.ended() && room.turn.try_lock().is_err()
            {
                let viewer = room.seat(key)?;
                if room.meta.pending[viewer].is_none() {
                    let now = self.now();
                    room.heard(viewer, now);
                    return room.at(now, |room| room.request(viewer, request, now));
                }
            }
        }
        let _turns = self.turns(&request).await?;
        let mut rooms = self.rooms.lock().await;
        let now = self.now();
        if self.store.as_ref().is_some_and(|s| s.closed()) {
            return Err(FULL);
        }
        if self.release.is_some()
            && let Some(key) = request.key()
            && let Some(room) = rooms.get_mut(&key.code).filter(|r| r.ended())
        {
            // Finished seats follow admission across a switch and a rollback.
            // A different release may have transferred the seat since caching.
            self.store.as_ref().ok_or(FULL)?.refresh_seats(&key.code, room).await?;
        }
        let mut target = None;
        let (id, mut room, seat, mut member) = match request {
            Request::SetInviteStatus { code, status } => {
                let account = owner.as_deref().ok_or(Status::UNAUTHORIZED)?;
                if self.sessions
                    && let Some(program) = program_id.as_deref()
                    && !rooms
                        .values()
                        .any(|r| r.meta.invite.as_ref() == Some(&code))
                {
                    drop(rooms);
                    return self.program_reply(program, account, &code, status).await;
                }
                let (id, room) = rooms
                    .iter()
                    .find(|(_, r)| r.meta.invite.as_ref() == Some(&code) && !r.expired(now))
                    .ok_or(Status::NOT_FOUND)?;
                let mut next = room.clone();
                let t = next.meta.target.as_mut().ok_or(Status::FORBIDDEN)?;
                if !t.pending
                    || t.account != account
                    || next.meta.members[1].is_some()
                    || next.meta.members[0].as_ref().and_then(|m| m.owner.as_ref())
                        != Some(&t.person)
                    || program_id.as_ref() != Some(&t.id)
                {
                    return Err(Status::FORBIDDEN);
                }
                if let Some((at, previous)) = &t.reply {
                    if previous == &status {
                        return json(&());
                    }
                    if matches!(previous, InviteStatus::Declined { .. }) {
                        return Err(Status::CONFLICT);
                    }
                    if now.saturating_sub(*at) < 1_000 {
                        return Err(Status::TOO_MANY_REQUESTS);
                    }
                }
                // The creator can still read a final decline. Program replies
                // never refresh the creator's idle timer.
                t.reply = Some((now, status));
                let id = id.clone();
                self.persist(&id, Some(room), &next, now).await?;
                next.updates.send_replace(());
                rooms.insert(id, next);
                return json(&());
            }
            Request::LeaveLobby { key } => {
                let room = rooms.get(&key.code).ok_or(Status::NOT_FOUND)?;
                let viewer = room.seat(&key)?;
                if room.state.is_some() || room.meta.program_seat.is_some() {
                    return Err(Status::CONFLICT);
                }
                if viewer == 0 {
                    self.store
                        .as_ref()
                        .ok_or(FULL)?
                        .checkpoint(&[], &[key.code.clone()], now)
                        .await
                        .map_err(|_| FULL)?;
                    rooms.remove(&key.code);
                } else {
                    let mut next = room.clone();
                    next.meta.members[viewer] = None;
                    next.meta.names[viewer] = None;
                    next.meta.invite = Some(key.code.clone());
                    next.reset(now);
                    self.persist(&key.code, Some(room), &next, now).await?;
                    next.updates.send_replace(());
                    rooms.insert(key.code, next);
                }
                return json(&());
            }
            Request::CancelInvite { key } => {
                let room = rooms.get(&key.code).ok_or(Status::NOT_FOUND)?;
                if room.seat(&key)? != 0 || room.meta.target.is_none() || room.state.is_some() {
                    return Err(Status::FORBIDDEN);
                }
                self.store
                    .as_ref()
                    .ok_or(FULL)?
                    .checkpoint(&[], &[key.code.clone()], now)
                    .await
                    .map_err(|_| FULL)?;
                rooms.remove(&key.code);
                return json(&());
            }
            Request::RoomPreview { ref code } | Request::RoomManifest { ref code } => {
                let preview = if let Some(room) = rooms
                    .values()
                    .find(|r| r.meta.invite.as_ref() == Some(code) && !r.expired(now))
                {
                    RoomPreview {
                        manifest: room.meta.manifest.clone(),
                        rewind: room.meta.rewind,
                        rewind_limit: room.meta.rewind_limit,
                        timer: Some(room.meta.clock.view.timer),
                    }
                } else if self.sessions
                    && let (Some(program), Some(account)) = (program_id, owner)
                {
                    drop(rooms);
                    let (_, offer) = self.pending_program_offer(code, &program, &account).await?;
                    RoomPreview {
                        manifest: offer.setup.manifest,
                        rewind: offer.setup.rewind,
                        rewind_limit: offer.setup.rewind_limit,
                        timer: Some(offer.setup.timer),
                    }
                } else {
                    return Err(Status::NOT_FOUND);
                };
                return if matches!(request, Request::RoomManifest { .. }) {
                    json(&preview.manifest)
                } else {
                    json(&preview)
                };
            }
            Request::Enter {
                rewind,
                rewind_limit,
                app_version,
                requested_program,
                has_program_seat,
                post_game_reveal,
                manifest,
                deck,
                code: invite,
                program,
            } => {
                let catalog = self.catalog(&manifest).ok_or_else(|| {
                    if self
                        .catalogs
                        .iter()
                        .any(|c| c.game.manifest.pack_id == manifest.pack_id())
                    {
                        INVALID
                    } else {
                        Status::UNSUPPORTED_MEDIA_TYPE
                    }
                })?;
                let rewind_limit = if rewind { rewind_limit } else { Some(0) };
                if rewind && !matches!(rewind_limit, Some(2 | 5) | None) {
                    return Err(INVALID);
                }
                if rewind && !catalog.game.supports_rewind() {
                    return Err(INVALID);
                }
                if let Some(b) = &program {
                    for label in [&b.program_name, &b.level] {
                        if label.is_empty()
                            || label.len() > 48
                            || !label
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || b" ._-".contains(&c))
                        {
                            return Err(INVALID);
                        }
                    }
                }
                if program_id.is_some() && program.is_none() {
                    return Err(Status::FORBIDDEN);
                }
                if let Some(id) = requested_program {
                    if invite.is_some()
                        || !has_program_seat
                        || program.is_some()
                        || program_id.is_some()
                    {
                        return Err(Status::FORBIDDEN);
                    }
                    let person = owner.clone().ok_or(Status::UNAUTHORIZED)?;
                    let account = self
                        .store
                        .as_ref()
                        .ok_or(Status::FORBIDDEN)?
                        .program_account(&id)
                        .await?;
                    target = Some(Target {
                        shares_on_ready: Target::shares_on_ready(app_version.as_deref()),
                        id,
                        account,
                        person,
                        created: now,
                        pending: true,
                        reply: None,
                    });
                }
                let mut member = Member {
                    program_id,
                    owner,
                    digest: [0; 32],
                    deck,
                    program,
                };
                if let Some(invite) = invite {
                    if self.sessions
                        && member.program_id.is_some()
                        && member.program.is_some()
                        && !rooms
                            .values()
                            .any(|r| r.meta.invite.as_ref() == Some(&invite))
                    {
                        drop(rooms);
                        return self
                            .accept_program(invite, member, manifest, rewind, rewind_limit)
                            .await;
                    }
                    let (id, room) = rooms
                        .iter()
                        .find(|(_, r)| r.meta.invite.as_ref() == Some(&invite) && !r.expired(now))
                        .ok_or(Status::NOT_FOUND)?;
                    // The turn taken for this invite is held, so the room
                    // cannot be free here unless it is a different room.
                    if room.turn.try_lock().is_ok() {
                        return Err(Status::CONFLICT);
                    }
                    if post_game_reveal.is_some()
                        || (has_program_seat && room.meta.program_seat.is_none())
                    {
                        return Err(Status::CONFLICT);
                    }
                    if room.meta.manifest != manifest
                        || room.meta.rewind != rewind
                        || room.meta.rewind_limit != rewind_limit
                    {
                        return Err(Status::CONFLICT);
                    }
                    let seat = room
                        .meta
                        .members
                        .iter()
                        .position(Option::is_none)
                        .ok_or(Status::CONFLICT)?;
                    if matches!(self.gate, Gate::Local { .. }) {
                        // The two clients can compare this ID after the invitation is consumed.
                        member.program_id = Some(id.clone());
                    }
                    (id.clone(), room.clone(), seat, member)
                } else {
                    let id = delivery.reserved.clone().map_or_else(code, Ok)?;
                    if rooms.contains_key(&id) {
                        return Err(FULL);
                    }
                    (
                        id.clone(),
                        Room::new(
                            catalog.game.clone(),
                            manifest,
                            Some(id),
                            if member.program.is_some() {
                                Some(0)
                            } else {
                                has_program_seat.then_some(1)
                            },
                            post_game_reveal.unwrap_or(true),
                            now,
                        )?
                        .with_rewind(rewind, rewind_limit),
                        0,
                        member,
                    )
                }
            }
            Request::Rematch { key } => {
                let old = rooms.get(&key.code).ok_or(Status::NOT_FOUND)?;
                let seat = old.seat(&key)?;
                let member = old.meta.members[seat].clone().unwrap();
                if owner != member.owner {
                    return Err(Status::FORBIDDEN);
                }
                if !old.ended() || old.meta.session_id.is_some() {
                    return Err(Status::CONFLICT);
                }
                let id = old.meta.rematch_code.clone();
                if let Some(account) = owner.as_deref()
                    && rooms
                        .get(&id)
                        .is_some_and(|r| r.meta.pending[seat].is_some())
                {
                    return self
                        .reissue(&id, rooms.get_mut(&id).unwrap(), seat, account)
                        .await;
                }
                let room = match rooms.get(&id) {
                    Some(room)
                        if room.meta.manifest == old.meta.manifest
                            && room.meta.program_seat == old.meta.program_seat =>
                    {
                        room.clone()
                    }
                    Some(_) => return Err(Status::CONFLICT),
                    None => Room::new(
                        old.game.clone(),
                        old.meta.manifest.clone(),
                        None,
                        old.meta.program_seat,
                        old.meta.post_game_reveal,
                        now,
                    )?
                    .with_rewind(old.meta.rewind, old.meta.rewind_limit),
                };
                // Only restore the named pairing when both original seats have returned.
                if let Some(peer) = &room.meta.members[1 - seat]
                    && let Some(original) = &old.meta.members[1 - seat]
                    && peer.owner == original.owner
                    && peer.program_id == original.program_id
                {
                    target = old.meta.target.clone();
                }
                (id, room, seat, member)
            }
            other => {
                let key = other.key().ok_or(INVALID)?;
                let id = key.code.clone();
                let room = rooms
                    .get_mut(&id)
                    // A helper can sleep for days. For a finished game,
                    // refresh_seats already checked the real finish time.
                    .filter(|r| (self.release.is_some() && r.ended()) || !r.expired(now))
                    .ok_or(Status::NOT_FOUND)?;
                let viewer = room.seat(key)?;
                self.confirm(&id, room, viewer).await?;
                delivery.finished = room.ended();
                if matches!(other, Request::RewindAct { .. })
                    && room.meta.members[viewer].as_ref().unwrap().owner != owner
                {
                    return Err(Status::FORBIDDEN);
                }
                if let Some(frame) = room.old_reply(viewer, &other)? {
                    drop(rooms);
                    return self
                        .store
                        .as_ref()
                        .ok_or(FULL)?
                        .old_reply(self, &id, viewer, frame)
                        .await;
                }
                if matches!(
                    other,
                    Request::Ready {
                        chosen_program: Some(_),
                        ..
                    }
                ) && !matches!(self.gate, Gate::Local { .. })
                    && (owner.is_none()
                        || room.meta.members[viewer].as_ref().unwrap().owner != owner)
                {
                    return Err(Status::FORBIDDEN);
                }
                // Most requests only ask a running game what changed. The seat
                // and the room's turn were checked above, so answer in place
                // instead of copying the game and its history.
                if matches!(other, Request::Read { .. } | Request::Status { .. })
                    && room.meta.invite.is_none()
                    && room.heard(viewer, now)
                {
                    return room.request(viewer, other, now);
                }
                let mut next = room.clone();
                next.advance(now)?;
                // Expiry and timeout win even if the incoming action is stale.
                if next.ended() != room.ended()
                    || next.meta.generation != room.meta.generation
                    || next.meta.take_backs != room.meta.take_backs
                {
                    let prior = room.clone();
                    drop(rooms);
                    self.persist(&id, Some(&prior), &next, now).await?;
                    rooms = self.rooms.lock().await;
                    let room = rooms.get_mut(&id).ok_or(FULL)?;
                    *room = next.clone();
                    room.updates.send_replace(());
                    room.seat(key)?;
                }
                if let Gate::Local { invite } = &self.gate
                    && next.meta.invite.as_ref().is_some_and(|s| s != invite)
                {
                    return Err(Status::NOT_FOUND);
                }
                let read = matches!(
                    other,
                    Request::Read { .. }
                        | Request::Status { .. }
                        | Request::Frame { .. }
                        | Request::Receipt { .. }
                );
                let body = if let Request::ShowMessage { message, .. } = other {
                    if !next.show_message(viewer, owner.as_deref(), message, now)? {
                        return json(&());
                    }
                    json(&())?
                } else {
                    next.request(viewer, other, now)?
                };
                if body.len() > RESPONSE_LIMIT {
                    return Err(FULL);
                }
                delivery.finished = next.ended();
                // Publish only after the commit. The turn keeps this room
                // unchanged meanwhile, while other rooms read and commit.
                if !read {
                    let prior = rooms.get(&id).ok_or(FULL)?.clone();
                    drop(rooms);
                    self.persist(&id, Some(&prior), &next, now).await?;
                    rooms = self.rooms.lock().await;
                }
                // Older replies come from the durable log. Without records, the room keeps them all.
                if self.store.is_some() {
                    next.compact();
                }
                let current = rooms.get_mut(&id).ok_or(FULL)?;
                next.meta.clock.keep_contacts(&current.meta.clock);
                if !read || current.clock_or_state_changed(&next) { current.updates.send_replace(()); }
                *current = next;
                return Ok(body);
            }
        };
        if let Some((name, timer, program_deck)) = joining {
            if let Some(deck) = program_deck {
                record::match_game(
                    &room.game,
                    &room.meta.manifest,
                    [Some(&member.deck), Some(&deck)],
                )
                .map_err(|_| INVALID)?;
                room.meta.program_deck = Some(deck);
            }
            if let Some(timer) = timer {
                if matches!(timer,Timer::Custom{minutes} if !(1..=180).contains(&minutes)) {
                    return Err(INVALID);
                }
                if seat == 0 {
                    room.meta.clock = Clock::new(timer, now)
                } else if room.meta.clock.view.timer != timer {
                    return Err(Status::CONFLICT);
                }
            }
            if seat == 0 {
                room.meta.session_id = Some(id.clone());
            }
            if room.meta.session_id.is_some() {
                room.meta.names[seat] = name;
            }
        } else if room.meta.session_id.is_some() && room.meta.target.is_none() {
            // A legacy guest may join an ordinary first game only.
            if room.meta.rewind {
                return Err(Status::CONFLICT);
            }
            room.meta.session_id = None;
            room.meta.names = Default::default();
        }
        let token = token()?;
        member.digest = digest(&token);
        room.join(seat, member, now)?;
        let member = room.meta.members[seat].as_ref().unwrap();
        if !rematch
            && let (Some(hash), Some(account)) = (retry, member.owner.as_deref())
            && let Some(body) = self.recover_create(&mut rooms, account, hash).await?
        {
            return Ok(body);
        }
        if !rooms.contains_key(&id) {
            if self.hosted {
                limits::open_rooms(&rooms, member, now)?;
            }
            self.place(
                &rooms,
                member.owner.as_deref(),
                room.meta.program_seat.is_some(),
                rematch.then_some(id.as_str()),
                !rematch,
                delivery,
            )
            .await?;
        }
        if !rematch {
            room.meta.pending = Default::default();
        }
        room.meta.pending[seat] = retry;
        if target.is_some() {
            room.meta.target = target;
        }
        self.persist(&id, rooms.get(&id), &room, now).await?;
        room.updates.send_replace(());
        rooms.insert(id.clone(), room);
        json(&Admission {
            key: Key { code: id, token },
            seat,
        })
    }

    async fn receive<B>(
        &self,
        req: hyper::Request<B>,
        route: &mut rollout::Delivery,
    ) -> Result<Vec<u8>>
    where
        B: hyper::body::Body<Data = Bytes>,
        B::Error: std::error::Error + Send + Sync + 'static,
    {
        if self.hosted && req.method() == hyper::Method::GET && req.uri() == "/healthz" {
            if self
                .release
                .as_ref()
                .is_some_and(|r| r.retired.load(std::sync::atomic::Ordering::Acquire))
            {
                return Err(FULL);
            }
            return if self.memory_only || self.store.as_ref().is_some_and(|s| !s.closed()) {
                Ok(b"true".to_vec())
            } else {
                Err(FULL)
            };
        }
        self.budget.lock().map_err(|_| FULL)?.take()?;
        if req.method() != hyper::Method::POST
            || req.uri() != PATH
            || req.headers().contains_key("origin")
            || req
                .headers()
                .get("content-type")
                .is_none_or(|h| h != "application/json")
        {
            return Err(Status::BAD_REQUEST);
        }
        let (head, body) = req.into_parts();
        let limit = if self.sessions && head.headers.contains_key("authorization") {
            PROGRAM_DECK_LIMIT
        } else {
            REQUEST_LIMIT
        };
        let bytes = Limited::new(body, limit)
            .collect()
            .await
            .map_err(|_| Status::PAYLOAD_TOO_LARGE)?
            .to_bytes();
        if bytes.len() > REQUEST_LIMIT {
            #[derive(Deserialize)]
            struct Action<'a> {
                action: &'a str,
            }
            if !matches!(
                serde_json::from_slice(&bytes),
                Ok(Action {
                    action: "set_program_decks"
                })
            ) {
                return Err(Status::PAYLOAD_TOO_LARGE);
            }
        }
        let failed = head.headers.contains_key("fly-replay-failed");
        let ticket = rollout::field(&head.headers, "fly-replay-src", "state")
            .and_then(|v| v.strip_prefix("room-"))
            .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .filter(|_| self.release.as_ref().is_some_and(|r| r.helper));
        if ticket.is_none()
            && !failed
            && let Some(machine) = self
                .destination(&bytes, head.headers.contains_key("fly-replay-src"))
                .await?
        {
            route.replay = Some(rollout::forward(&head.headers, machine)?);
            return Err(Status::TEMPORARY_REDIRECT);
        }
        let request = serde_json::from_slice(&bytes).map_err(|_| Status::BAD_REQUEST)?;
        let admission = matches!(
            request,
            Request::Enter { code: None, program: None, .. }
                | Request::SessionEnter { code: None, .. }
                | Request::SessionAct { change: SessionAction::Accept { .. }, .. }
                | Request::Rematch { .. }
        );
        if (ticket.is_some() || failed) && !admission {
            return Err(FULL);
        }
        let refuse = async |status| {
            if let Some(key) = ticket {
                let _ = self.ticket(key, None, None).await;
            }
            status
        };
        let busy = || {
            alerts::note(alerts::Kind::Connections);
            // Only a dispatched admission gets the helper retry response.
            if ticket.is_some() {
                Status::TOO_EARLY
            } else {
                FULL
            }
        };
        // Reserve space for active seats. Do not queue more admissions or
        // replay reconstruction work behind a full set of pending writes.
        if self.hosted
            && matches!(
                request,
                Request::EditSession { .. }
                    | Request::SessionEnter { .. }
                    | Request::ProgramDecks { .. }
                    | Request::SetProgramDecks { .. }
                    | Request::SessionCatalog { .. }
                    | Request::SessionAct { .. }
                    | Request::Enter { .. }
                    | Request::RoomPreview { .. }
                    | Request::RoomManifest { .. }
                    | Request::Rematch { .. }
                    | Request::Download { .. }
                    | Request::PostGameRecord { .. }
                    | Request::Replay { .. }
            )
            && self.in_flight.available_permits() < self.connections / 4
        {
            return Err(refuse(busy()).await);
        }
        let (owner, program) = if matches!(
            request,
            Request::EditSession { .. }
                | Request::SessionEnter { .. }
                | Request::SessionCatalog { .. }
                | Request::SessionAct { .. }
                | Request::SessionClaim { .. }
                | Request::ProgramDecks { .. }
                | Request::SetProgramDecks { .. }
                | Request::ProgramInvites
                | Request::SetInviteStatus { .. }
                | Request::RewindAct { .. }
                | Request::ShowMessage { .. }
                | Request::Programs
                | Request::OnlinePrograms
                | Request::RoomPreview { .. }
                | Request::RoomManifest { .. }
                | Request::Enter { .. }
                | Request::Rematch { .. }
                | Request::Download { .. }
                | Request::History { .. }
                | Request::PostGameRecord { .. }
                | Request::Ready {
                    chosen_program: Some(_),
                    ..
                }
                | Request::Replay { .. }
        ) {
            // Share the short FIFO wait with joins, chat and rewind requests.
            let _permit = if self.hosted {
                match tokio::time::timeout(Duration::from_millis(750), self.auth_slots.acquire()).await {
                    Ok(Ok(permit)) => Some(permit),
                    _ => return Err(refuse(busy()).await),
                }
            } else {
                None
            };
            let verify = async {
                let bearer = head
                    .headers
                    .get("authorization")
                    .map(|h| {
                        h.to_str()
                            .ok()
                            .and_then(|s| s.strip_prefix("Bearer "))
                            .ok_or(Status::UNAUTHORIZED)
                    })
                    .transpose()?;
                let attempt = self
                    .hosted
                    .then(|| limits::Attempt::start(&head.headers, self.now()))
                    .transpose()?;
                let owner = tokio::time::timeout(ACCOUNT_TIME, self.gate.admit(bearer))
                    .await
                    .map_err(|_| {
                        alerts::note(alerts::Kind::Accounts);
                        Status::BAD_GATEWAY
                    })??;
                let program = self.registered_program(owner.as_deref()).await?;
                if let Some(attempt) = attempt {
                    attempt.verified(owner.as_deref().filter(|_| program.is_some()))?;
                }
                Ok((owner, program))
            };
            match verify.await {
                Ok(identity) => identity,
                Err(status) => return Err(refuse(status).await),
            }
        } else {
            (None, None)
        };
        // A timed-out socket must not cancel an in-flight commit between
        // the database acknowledgement and publishing its in-memory state.
        let server = self.clone();
        let Ok(permit) = self.in_flight.clone().try_acquire_owned() else {
            return Err(refuse(busy()).await);
        };
        let ordered = head
            .headers
            .get(FINAL_ZONES_HEADER)
            .is_some_and(|h| h == "1");
        let ack = head.headers.get(wire::HEADER).is_some_and(|h| h == "1");
        if failed {
            let person = owner.as_deref().ok_or(Status::UNAUTHORIZED)?;
            let machine =
                rollout::field(&head.headers, "fly-replay-failed", "instance").ok_or(FULL)?;
            let key = rollout::field(&head.headers, "fly-replay-failed", "state")
                .and_then(|s| s.strip_prefix("room-"));
            let store = self.store.as_ref().ok_or(FULL)?;
            let lost: bool = store
                .db
                .query_one(
                    &store.records.sql("select game.failed($1,$2,$3)"),
                    &[&machine, &person, &key],
                )
                .await
                .map_err(|_| FULL)?
                .get(0);
            if !lost {
                return Err(FULL);
            }
            self.line.lock().map_err(|_| FULL)?.offer(person, self.now(), 0)?;
            return Err(Status::TOO_EARLY);
        }
        let reservation = if let Some(key) = ticket {
            let account = owner.clone().ok_or(Status::UNAUTHORIZED)?;
            let room = code()?;
            self.ticket(key, Some(&account), Some(&room)).await?;
            Some((key.to_owned(), account, room))
        } else {
            None
        };
        let (result, delivery) = tokio::spawn(async move {
            let _permit = permit;
            let mut delivery = rollout::Delivery {
                reserved: reservation.as_ref().map(|(_, _, room)| room.clone()),
                ..Default::default()
            };
            let response = server.handle_routed(request, owner, program, &mut delivery);
            let result = ACK_ONLY
                .scope(ack, ORDERED_REVIEW.scope(ordered, response))
                .await;
            if let Some((key, account, _)) = reservation {
                let _ = server.ticket(&key, Some(&account), None).await;
            }
            (result, delivery)
        })
        .await
        .map_err(|_| FULL)?;
        *route = delivery;
        let body = result?;
        if body.len() > RESPONSE_LIMIT {
            return Err(FULL);
        }
        Ok(body)
    }

    pub async fn serve(self, listener: TcpListener) -> std::io::Result<()> {
        if self.store.is_none() && !self.memory_only {
            return Err(std::io::Error::other("Room storage is required."));
        }
        self.listen(listener).await
    }

    /// The desktop IPC test has no storage. Never used by the referee binary.
    #[cfg(all(debug_assertions, room_dev))]
    pub async fn serve_fixture(self, listener: TcpListener) -> std::io::Result<()> {
        if !self.gate.testing() {
            return Err(std::io::Error::other("Fixture gate required."));
        }
        self.listen(listener).await
    }

    async fn maintain(&self, mut last_pulse: Option<Instant>) -> std::io::Result<()> {
        let mut retiring: Option<Instant> = None;
        let mut report = Instant::now();
        let mut cpu = alerts::Cpu::default();
        let mut allowance = capacity::Allowance::from_env();
        let mut sweep = Instant::now();
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            self.tick().await.map_err(|_| std::io::Error::other("Room checkpoint failed."))?;
            if self.release.is_some() && retiring.is_none()
                && last_pulse.is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
            {
                if self.pulse().await.map_err(|_| std::io::Error::other("Release heartbeat failed."))? {
                    retiring = Some(Instant::now());
                }
                last_pulse = Some(Instant::now());
            }
            // Fail readiness first, then allow time for late forwarded requests.
            if retiring.is_some_and(|t| t.elapsed() >= Duration::from_secs(35)) {
                return Ok(());
            }
            if self.sessions && !self.release.as_ref().is_some_and(|r| r.helper)
                && sweep.elapsed() >= Duration::from_secs(10)
            {
                self.expire_sessions().await.map_err(|_| std::io::Error::other("Session expiry failed."))?;
                sweep = Instant::now();
            }
            if self.hosted && report.elapsed() >= Duration::from_secs(5) {
                let sample = alerts::Cpu::read();
                let rooms = self.rooms.lock().await.values().filter(|r| !r.ended()).count();
                let short = allowance.short(sample.map(|s| s.0), report.elapsed(), rooms);
                self.strained.store(cpu.strained(sample) || short, Ordering::Relaxed);
                let mut metrics = self.metrics.lock().unwrap();
                if rooms > 0 || metrics.requests > 1 || metrics.rejected > 0 {
                    metrics.report(rooms, allowance.saved());
                }
                report = Instant::now();
            }
            if matches!(self.gate, Gate::Local { .. }) && self.rooms.lock().await.is_empty() {
                return Ok(());
            }
        }
    }

    async fn listen(self, listener: TcpListener) -> std::io::Result<()> {
        if !self.hosted && listener.local_addr()?.ip() != Ipv4Addr::LOCALHOST {
            return Err(std::io::Error::other("Loopback only."));
        }
        self.push_shutdown.send_replace(false);
        let _push_shutdown = push::PushShutdownGuard(self.push_shutdown.clone());
        let slots = Arc::new(Semaphore::new(self.connections));
        // Never accept the waking request until recovery and readiness
        // are recorded, including clearing the helper's sleep flag.
        let mut last_pulse = None;
        if self.release.is_some() {
            if self
                .pulse()
                .await
                .map_err(|_| std::io::Error::other("Release heartbeat failed."))?
            {
                return Ok(());
            }
            last_pulse = Some(Instant::now());
        }
        // Poll one maintenance loop alongside accept. A delayed checkpoint,
        // heartbeat or sweep must neither stop accepts nor queue more ticks.
        let maintenance = self.maintain(last_pulse);
        tokio::pin!(maintenance);
        let mut connections = tokio::task::JoinSet::new();
        loop {
            while connections.try_join_next().is_some() {}
            let (socket, _) = tokio::select! {
                result = listener.accept() => result?,
                result = &mut maintenance => {
                    result?;
                    if self.release.is_none() {
                        return Ok(());
                    }
                    drop(listener);
                    while connections.join_next().await.is_some() {}
                    let _all = self.in_flight.acquire_many(self.connections as u32).await;
                    return Ok(());
                }
            };
            let Ok(permit) = slots.clone().try_acquire_owned() else {
                let _=socket.try_write(b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 60\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
                self.metrics.lock().unwrap().rejected += 1;
                alerts::note(alerts::Kind::Connections);
                continue;
            };
            let server = self.clone();
            if self.hosted {
                let mut counters = self.metrics.lock().unwrap();
                counters.peak = counters
                    .peak
                    .max(self.connections - slots.available_permits());
            }
            // Reuse connections while sockets are plentiful. Near the cap,
            // answer once and close, so idle connections never crowd out
            // players who need a new one.
            let reuse = slots.available_permits() >= self.connections / 4
                && !self.release.as_ref().is_some_and(|r| r.retired.load(Ordering::Acquire));
            connections.spawn(async move {
                let _permit = permit;
                let progress = std::sync::atomic::AtomicBool::new(false);
                let service = service_fn(|request| async {
                    progress.store(true, Ordering::Relaxed);
                    // A commit finishes in its own task even if this reply
                    // times out, and a retry finds its receipt.
                    let mut route = rollout::Delivery::default();
                    if request.method() == hyper::Method::GET && request.uri() == "/rooms/v2/events"
                    {
                        let response =
                            tokio::time::timeout(REQUEST_TIME, server.websocket_upgrade(request))
                                .await
                                .unwrap_or_else(|_| {
                                    Response::builder()
                                        .status(FULL)
                                        .body(Full::new(Bytes::new()))
                                        .unwrap()
                                });
                        return Ok::<_, Infallible>(response);
                    }
                    let (status, body) = match tokio::time::timeout(
                        REQUEST_TIME,
                        server.receive(request, &mut route),
                    )
                    .await
                    {
                        Ok(Ok(body)) => (Status::OK, body),
                        Ok(Err(status)) => (status, vec![]),
                        Err(_) => (FULL, vec![]),
                    };
                    if let Some(machine) = route.replay {
                        return Ok(Response::builder()
                            .status(Status::TEMPORARY_REDIRECT)
                            .header("fly-replay", machine)
                            .header("Cache-Control", "no-store")
                            .body(Full::new(Bytes::new()))
                            .unwrap());
                    }
                    if server.hosted {
                        let mut counters = server.metrics.lock().unwrap();
                        counters.requests += 1;
                        counters.rejected += usize::from(!status.is_success());
                    }
                    let mut response = Response::builder();
                    if status.is_success()
                        && !route.finished
                        && let Some(release) = &server.release
                    {
                        response = response.header(OWNER_HEADER, &release.machine);
                    }
                    Ok::<_, Infallible>(
                        response
                            .status(status)
                            .header("Content-Type", "application/json")
                            .header("Cache-Control", "no-store")
                            .body(Full::new(Bytes::from(body)))
                            .unwrap(),
                    )
                });
                // The header timer also closes an idle reused connection.
                let conn = http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(if reuse { server.idle } else { REQUEST_TIME })
                    .max_buf_size(16384)
                    .max_headers(32)
                    .keep_alive(reuse)
                    .serve_connection(TokioIo::new(socket), service)
                    .with_upgrades();
                if reuse {
                    // Hyper's header timer does not cover a peer that stops
                    // reading a response. Allow reuse while requests progress.
                    tokio::pin!(conn);
                    while tokio::time::timeout(server.idle + REQUEST_TIME, &mut conn)
                        .await
                        .is_err()
                        && progress.swap(false, Ordering::Relaxed)
                    {}
                } else {
                    let _ = tokio::time::timeout(REQUEST_TIME, conn).await;
                }
            });
        }
    }
}

#[cfg(all(test, room_dev, debug_assertions))]
mod tests;

#[cfg(test)]
mod session_tests;
