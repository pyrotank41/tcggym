//! Local program connections and online rooms. The webview knows a process-local ID, never a seat token.
//! Seat frames are always filtered. Two-sided playback requires a separate
//! authorized post-game record, reconstructed inside the native process.
use crate::{AppState, Res, with_shell};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tcggym_engine::{Choice, Game};
use tcggym_server::{SessionAction, Decision, Deck, Manifest, Position, RoomOptions, Seat, Timer, host::LocalRoom};

mod departure;
use tcggym_server::Departure;

fn no_rewind() -> Option<u8> { Some(0) }

#[derive(Clone, Default)]
pub struct Rooms(Arc<tokio::sync::Mutex<Registry>>, Arc<tokio::sync::Mutex<()>>);

impl Rooms {
    pub(crate) async fn in_room(&self) -> bool {
        !self.0.lock().await.active.is_empty()
    }
}

#[derive(Clone)]
struct StoredSeat {
    owner: String,
    entry: Arc<keyring::Entry>,
    value: String,
}

#[derive(Default)]
struct Registry {
    next: u32,
    previous: Option<u64>,
    unavailable: Option<(u64, StoredSeat, Arc<Seat>)>,
    jobs: Vec<Arc<departure::Job>>,
    // One online seat, independent of the selected game and of completed replay handles.
    live: Option<(u64, Option<StoredSeat>)>,
    local: HashMap<u64, LocalRoom>,
    active: HashMap<u64, (Arc<Seat>, Arc<RoomCatalog>)>,
    records: HashMap<u64, tcggym_server::RecordReplay>,
    clocks: HashMap<u64, Checkpoint>,
    // Where each server's history goes on after a merged page, by account and the page's last match.
    history: HashMap<(String, String), [Page; 2]>,
}

/// One server's place in the merged online history.
#[derive(Clone, Debug, PartialEq)]
enum Page {
    From(Option<String>),
    Done,
}

const HISTORY_PAGE: usize = 50;

/// The main server's and the beta server's history pages, newest first, as one page of at most
/// `HISTORY_PAGE` games. Each server goes on from the last of its own games on this page.
fn merge_history(pages: [Option<Vec<Value>>; 2], at: &[Page; 2]) -> (Vec<Value>, [Page; 2]) {
    let mut all: Vec<(usize, Value)> = pages
        .iter()
        .enumerate()
        .flat_map(|(i, page)| page.iter().flatten().map(move |row| (i, row.clone())))
        .collect();
    let key = |row: &Value| (row["finished_at"].as_str().map(str::to_owned), row["code"].as_str().map(str::to_owned));
    all.sort_by(|a, b| key(&b.1).cmp(&key(&a.1)));
    all.truncate(HISTORY_PAGE);
    let next = std::array::from_fn(|i| {
        let shown: Vec<&Value> = all.iter().filter(|(s, _)| *s == i).map(|(_, row)| row).collect();
        match &pages[i] {
            None => Page::Done,
            Some(page) if shown.len() == page.len() && page.len() < HISTORY_PAGE => Page::Done,
            Some(_) => match shown.last() {
                Some(row) => Page::From(row["code"].as_str().map(str::to_owned)),
                None => at[i].clone(),
            },
        }
    });
    let rows = all
        .into_iter()
        .map(|(channel, mut row)| {
            if let Some(fields) = row.as_object_mut() {
                fields.insert("beta".into(), json!(channel == 1));
            }
            row
        })
        .collect();
    (rows, next)
}

// The board counts the clock between referee checkpoints, so an unchanged
// position reuses a recent one instead of asking again on every poll.
const CLOCK_REFRESH: Duration = Duration::from_millis(1900);

struct Checkpoint {
    session_id: Option<String>,
    names: [Option<String>;2],
    at: Instant,
    revision: u64,
    clock: Value,
    programs: Value,
    rewind: bool,
    take_back: Option<tcggym_server::RewindView>,
    chat_enabled: bool,
    messages: Vec<tcggym_server::Annotation>,
    match_log: Option<Vec<tcggym_server::MatchLine>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomGame {
    manifest: Option<Manifest>,
    program_deck: Option<Deck>,
    requested_program: Option<String>,
    version: String,
    format: Option<String>,
}

// Keep the exact files used at admission until the last seat closes.
// Changing the selected game in the library cannot affect a rematch or replay.
struct RoomCatalog {
    game: Arc<Game>,
    files: Vec<(String, String)>,
}

impl RoomCatalog {
    async fn load(
        s: &AppState,
        pack: &str,
        required: Option<&Manifest>,
        selection: Option<&RoomGame>,
    ) -> Res<Arc<Self>> {
        if required.is_some_and(|m| m.pack_id() != pack) {
            return Err("Choose the same game as the host before joining.".into());
        }
        let local = with_shell(s, |app| {
            if !app.hub.catalog(pack)?.supports_online_rooms() {
                return Err(tcggym_server::UNSUPPORTED_GAME.into());
            }
            Ok(match required {
                Some(pin) => app.hub.version_files(pack, &pin.pack_version),
                None => app.hub.catalog_files(pack),
            }
            .ok()
            .map(|files| files.to_vec()))
        })?;
        let (base, format) = if let Some(pin) = required {
            let unavailable = || {
                format!(
                    "This room needs game version {} and format {}. That exact game is unavailable. You haven't joined.",
                    crate::game_updates::describe(&pin.pack_version),
                    pin.format_id().unwrap_or("Open")
                )
            };
            let files = match local {
                Some(files) => files,
                None if !crate::game_updates::has_feed(pack) => return Err(unavailable()),
                None => {
                    // `R+cards.V`: fetch the rules and the card list from their per-version feeds.
                    let rules = pin.pack_version.split('+').next().unwrap_or_default();
                    let (data, have_rules) = with_shell(s, |app| {
                        Ok((app.data.clone(), app.hub.version_files(pack, rules).is_ok()))
                    })?;
                    crate::card_data::fetch_for_room(&data, &pin.pack_version, have_rules, &crate::game_updates::Web)
                        .await
                        .map_err(|e| format!("{} {e}", unavailable()))?;
                    with_shell(s, |app| {
                        app.retain_versions()?;
                        Ok(app.hub.version_files(pack, &pin.pack_version)?.to_vec())
                    })?
                }
            };
            (files, pin.format_id())
        } else {
            (
                local.ok_or("Load the game before creating a room.")?,
                selection.and_then(|v| v.format.as_deref()),
            )
        };
        let mut files = tcggym_server::for_format(&base, format)?;
        let mut game = Arc::new(Game::load(&files).map_err(|e| e.to_string())?);
        if let Some(pin) = required {
            if !pin.matches(&game) {
                return Err(format!(
                    "This room needs game version {} and format {}. Your copy doesn't match. You haven't joined.",
                    crate::game_updates::describe(&pin.pack_version),
                    pin.format_id().unwrap_or("Open")
                ));
            }
        } else if selection.is_some_and(|choice| choice.version != game.manifest.pack_version) {
            return Err(
                "The selected game version changed. Reopen game setup before creating a room."
                    .into(),
            );
        } else if game.manifest.pack_version.contains("-beta.")
            && !tcggym_server::beta_format(&game)
        {
            // The main server accepts only stable rules and card lists. Recheck the
            // deck against that exact catalog before sending a room request.
            let stable = with_shell(s, |app| {
                Ok(stable_twin(&app.hub, pack, &game.manifest.pack_version))
            })?
            .ok_or("This format needs the stable rules, which aren't on this computer yet. Turn off Beta rules in Game settings to create this room.")?;
            files = tcggym_server::for_format(&stable, format)?;
            game = Arc::new(Game::load(&files).map_err(|e| e.to_string())?);
        }
        if !game.supports_online_rooms() {
            return Err(tcggym_server::UNSUPPORTED_GAME.into());
        }
        Ok(Arc::new(Self { game, files }))
    }
}

/// Keep an exact stable card list. For a preview list, use the newest
/// compatible stable list on this computer, never a community substitute.
fn stable_twin(hub: &crate::hub::Hub, pack: &str, version: &str) -> Option<Vec<(String, String)>> {
    let cards = version.split_once('+').map(|(_, cards)| cards);
    let preview = cards.is_some_and(|c| c.starts_with("cards.") && c.contains("-beta."));
    hub.retained(pack)
        .filter_map(|(v, files)| {
            let (rules, with) = match v.split_once('+') {
                Some((rules, cards)) => (rules, Some(cards)),
                None => (v, None),
            };
            let rules = semver::Version::parse(rules).ok()?;
            let list = if preview {
                Some(tcggym_app::cards::stable(with?.strip_prefix("cards.")?).ok()?)
            } else if with == cards {
                None
            } else {
                return None;
            };
            rules.pre.is_empty().then_some(((rules, list), files))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, files)| files.to_vec())
}

/// Shown to a player without beta rules who enters the code of a room on the beta server.
pub(crate) const BETA_ROOM: &str =
    "This room uses a beta format. Turn on Beta rules in Game settings to join.";

/// The beta server refused a new room: it doesn't have these beta rules or this card list yet.
const BETA_BEHIND: &str =
    "The online server doesn't have this beta version yet. Try again later, or play offline.";

/// The beta server that pairs with a room server: only the hosted one has one.
fn beta_server(address: &str) -> Option<&'static str> {
    (address == tcggym_server::HOSTED_ADDRESS).then_some(tcggym_server::BETA_ADDRESS)
}

/// Where a room lives. A new room in a beta format goes to the beta server; every other new room to
/// `address`. A code is looked up on `address` first, then on the beta server.
async fn find_room(
    address: &str,
    beta: Option<&str>,
    invite: &str,
    access: Option<&str>,
    beta_rules: bool,
) -> Res<(String, Manifest)> {
    match Seat::room_manifest(address, invite, access).await {
        Ok(manifest) => Ok((address.to_owned(), manifest)),
        Err(missing) if missing == tcggym_server::NO_ROOM => {
            let Some(beta) = beta else { return Err(missing) };
            let manifest = Seat::room_manifest(beta, invite, access).await?;
            if !beta_rules {
                return Err(BETA_ROOM.into());
            }
            Ok((beta.to_owned(), manifest))
        }
        Err(error) => Err(error),
    }
}

impl Registry {
    fn next_id(&mut self) -> Res<u64> {
        // Outside local u32 game IDs.
        self.next = self.next.checked_add(1).ok_or("No room IDs left.")?;
        Ok(u32::MAX as u64 + u64::from(self.next))
    }

    fn register(&mut self, seat: Seat, catalog: Arc<RoomCatalog>) -> Res<Value> {
        let id = self.next_id()?;
        let board =
            crate::hub::decorate(tcggym_app::pack_info(&catalog.game, false), &catalog.files);
        let reply = json!({"game_id":id,"code":seat.code(),"seat":seat.number(),"board":board});
        self.active.insert(id, (Arc::new(seat), catalog));
        Ok(reply)
    }
}

fn default_rewind_limit() -> Option<u8> { Some(2) }

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    NewSession { id: u64, deck: Deck, name: Option<String> },
    EditSession { id: u64, generation: u64, setup: tcggym_server::SessionSetup, beta: bool, deck: Deck },
    SessionCatalog { pack: String, beta: bool },
    ProgramDecks { program: String, manifest: Manifest, beta: bool },
    SessionRead { id: u64, beta: bool, known: Option<i32> },
    SessionAct { id: u64, change: SessionAction, beta: bool, manifest: Option<Manifest> },
    SessionNext { id: u64, next: String, beta: bool, manifest: Manifest },
    StayLobby { id: u64 },
    LeaveLobby { id: u64 },
    Abandon { id: u64, revision: u64 },
    Programs {
        #[serde(default)]
        beta: bool,
        #[serde(default)]
        online_only: bool,
    },
    Connect {
        #[serde(default = "no_rewind")]
        rewind_limit: Option<u8>,
        format: Option<String>,
        pack: String,
        deck: Deck,
    },
    History {
        before: Option<String>,
    },
    Download {
        code: String,
        dest: Option<String>,
        beta: Option<bool>,
    },
    PreviewRoom { address: String, code: String },
    RewindRoom { id: u64, op: tcggym_server::RewindAction },
    Enter {
        session_name: Option<String>,
        #[serde(default = "default_rewind_limit")]
        rewind_limit: Option<u8>,
        reviewed_timer: Option<Timer>,
        #[serde(default)]
        rewind: bool,
        address: String,
        pack: String,
        selection: Option<RoomGame>,
        deck: Deck,
        code: Option<String>,
        #[serde(default)]
        has_program_seat: bool,
    },
    Restore,
    FlushLeave,
    Rematch {
        id: u64,
    },
    Message {
        id: u64,
        message_id: u32,
        text: String,
        name: Option<String>,
    },
    Wait { id: u64 },
    Status {
        id: u64,
    },
    Ready {
        id: u64,
        generation: u64,
    },
    ChooseProgram {
        id: u64,
        generation: u64,
        program: String,
    },
    OpenFinished { id: u64, #[serde(default)] final_only: bool },
    OpenRecord {
        id: u64,
    },
    RecordFrame {
        id: u64,
        step: usize,
        seat: usize,
    },
    Configure {
        id: u64,
        generation: u64,
        deck: Deck,
        timer: Timer,
    },
    Read {
        id: u64,
    },
    Choose {
        id: u64,
        revision: u64,
        choice: Choice,
    },
    Concede {
        id: u64,
        revision: u64,
    },
    Frame {
        id: u64,
        step: u64,
    },
    Close {
        id: u64,
    },
}

/// Creating a room for a card version the server doesn't have yet. The desktop already checked the deck
/// against the same catalog, so a refusal at creation means the server lacks that game version.
fn missing_cards(error: String, creating: bool, pack_version: &str) -> String {
    match pack_version.split_once("+cards.") {
        Some((_, version)) if creating && error == tcggym_server::MISMATCH => format!(
            "The online server doesn't have card list {version} yet. Try again later, or play offline."
        ),
        _ => error,
    }
}

fn hosted() -> bool {
    option_env!("VITE_TCGGYM_ONLINE") == Some("1")
}

fn endpoint() -> &'static str {
    if hosted() {
        tcggym_server::HOSTED_ADDRESS
    } else {
        "127.0.0.1:8787"
    }
}

const OCCUPIED: &str = "You’re already in a room. Return to it or leave it first.";
const STORE: &str = "Cannot access the saved room. Unlock the system credential store and try again.";

async fn credential<T: Send + 'static>(
    entry: Arc<keyring::Entry>,
    op: impl FnOnce(&keyring::Entry) -> keyring::Result<T> + Send + 'static,
) -> Res<Option<T>> {
    match tokio::task::spawn_blocking(move || op(&entry)).await.map_err(|_| STORE)? {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(STORE.into()),
    }
}

impl Registry {
    async fn release(&mut self, id: u64) {
        if self.live.as_ref().is_some_and(|live| live.0 == id) {
            if let Some((_, Some(saved))) = self.live.take() {
                departure::forget_if_current(saved.entry, &saved.value).await.ok();
            }
        }
    }

    async fn remember(&mut self, id: u64, entry: Option<(Arc<keyring::Entry>, String)>) -> Res<()> {
        let saved = if let Some((entry, owner)) = entry {
            let seat = &self.active.get(&id).ok_or("Room closed.")?.0;
            let value = serde_json::to_string(&seat.credential()?).map_err(|_| STORE)?;
            departure::save(&entry, &value).await?;
            Some(StoredSeat { entry, owner, value })
        } else { None };
        self.unavailable = None;
        self.previous = self.live.as_ref().map(|live| live.0);
        self.live = Some((id, saved));
        Ok(())
    }
}

// Only an authenticated native session can choose the slot. No seat key crosses IPC.
async fn restore(s: &AppState, rooms: &Rooms, saved: StoredSeat) -> Res<Value> {
    let Some(seat) = serde_json::from_str(&saved.value).ok().and_then(|v| Seat::from_credential(v).ok()) else {
        let _guard = rooms.0.lock().await;
        departure::forget_if_current(saved.entry, &saved.value).await?;
        return Ok(Value::Null);
    };
    let check = async {
        let status = seat.status().await?;
        if status.started && seat.read().await?.is_some_and(|position| position.finished())
            && (status.session_id.is_none() || seat.session_read(endpoint()).await?.ending.is_some()) {
            return Err(tcggym_server::NO_ROOM.to_owned());
        }
        let pack = status.manifest.pack_id();
        with_shell(s, |app| app.ensure_pack(pack))?;
        let catalog = RoomCatalog::load(s, pack, Some(&status.manifest), None).await?;
        Ok((catalog, status))
    };
    let checked = check.await;
    let mut registry = rooms.0.lock().await;
    let (id, seat, error) = match checked {
        Ok((catalog, status)) => {
            let mut reply = registry.register(seat, catalog)?;
            let id = reply["game_id"].as_u64().ok_or("Missing room ID.")?;
            let entry = Some((saved.entry.clone(), saved.owner.clone()));
            if let Err(error) = registry.remember(id, entry).await {
                (id, registry.active.remove(&id).ok_or("Room closed.")?.0, error)
            } else {
                reply["status"] = json!(status);
                return Ok(reply);
            }
        }
        Err(e) if departure::gone(&e) => {
            departure::forget_if_current(saved.entry, &saved.value).await?;
            return Err(e);
        }
        Err(e) => (registry.next_id()?, Arc::new(seat), e),
    };
    // Keep the original seat for Leave even if its catalog or store failed.
    registry.unavailable = Some((id, saved, seat));
    Ok(json!({ "unavailable": id, "error": error }))
}

#[tauri::command]
pub async fn online_room(
    s: tauri::State<'_, AppState>,
    rooms: tauri::State<'_, Rooms>,
    accounts: tauri::State<'_, crate::accounts::Accounts>,
    action: Action,
) -> Res<Value> {
    // An explicit departure needs neither a token refresh nor a network lock.
    if matches!(action, Action::SessionAct { change: SessionAction::Leave, .. }) {
        return dispatch(&s, &rooms, action, None).await;
    }
    if matches!(action, Action::FlushLeave) {
        departure::flush(&rooms, &accounts).await?;
        return Ok(Value::Null);
    }
    if let Action::OpenFinished { id, final_only } = action {
        let seat = {
            let registry = rooms.0.lock().await;
            if registry.local.contains_key(&id) {
                return Ok(Value::Null);
            }
            registry.active.get(&id).ok_or("Room closed.")?.0.clone()
        };
        let (access, owner) = accounts.room_session().await?.ok_or(crate::accounts::REQUIRED)?;
        let owner = owner.ok_or(crate::accounts::REQUIRED)?;
        let bytes = seat.download_finished(&access).await?;
        return accounts.with_replay_owner(&owner, || {
            if final_only {
                return Ok(json!({ "cards": crate::replay_file::finished_download_cards(&bytes, seat.number())? }));
            }
            with_shell(&s, |shell| shell.open_room_download(&bytes, seat.number()))
        }).await;
    }
    // Only online admission needs accounts. Never borrow a bearer for a
    // desktop listener, even in a signed-in development build.
    let local = match &action {
        Action::Connect { .. } => true,
        Action::NewSession { .. } | Action::ProgramDecks { .. } | Action::SessionCatalog { .. } | Action::EditSession { .. } | Action::SessionAct { .. } | Action::SessionNext { .. }
        | Action::Message { .. }
        | Action::Programs { .. }
        | Action::Restore | Action::FlushLeave
        | Action::PreviewRoom { .. }
        | Action::Enter { .. }
        | Action::History { .. }
        | Action::Download { .. } => false,
        Action::RewindRoom { id, .. } | Action::Rematch { id } | Action::ChooseProgram { id, .. } | Action::OpenRecord { id } => {
            rooms.0.lock().await.local.contains_key(id)
        }
        _ => return dispatch(&s, &rooms, action, None).await,
    };
    if local {
        return dispatch(&s, &rooms, action, None).await;
    }
    if !hosted() && !cfg!(debug_assertions) {
        return Err("Test rooms require a development build.".into());
    }
    if matches!(action, Action::NewSession { .. } | Action::Enter { .. } | Action::Rematch { .. } | Action::Restore) {
        // Serialize admissions across both channels, including simultaneous IPC calls.
        let _guard = rooms.1.lock().await;
        if rooms.0.lock().await.live.is_some() {
            return Err(OCCUPIED.into());
        }
        if matches!(action, Action::Restore) && !hosted() {
            return Ok(Value::Null);
        }
        let session = accounts.room_session().await?;
        let access = session.as_ref().map(|s| s.0.as_str());
        if let Action::Enter { address, .. } = &action {
            if (hosted() || access.is_some()) && address != endpoint() {
                return Err("Use the room server configured for this build.".into());
            }
        }
        let entry = if hosted() {
            let owner = session.as_ref().and_then(|s| s.1.as_deref()).ok_or(crate::accounts::REQUIRED)?;
            let slot = Arc::new(keyring::Entry::new("org.tcggym.desktop.room", owner).map_err(|_| STORE)?);
            Some((slot, owner.to_owned()))
        } else { None };
        if let Some((slot, owner)) = &entry {
            let saved = departure::load(&rooms, slot.clone(), owner, |raw| {
                Ok(Arc::new(Seat::from_credential(serde_json::from_str(raw).map_err(|_| STORE)?)?))
            }).await?;
            departure::before_admission(&rooms, owner, access).await;
            if matches!(action, Action::Restore) {
                let Some(value) = saved else { return Ok(Value::Null) };
                return restore(&s, &rooms, StoredSeat { entry: slot.clone(), owner: owner.clone(), value }).await;
            }
        }
        let reply = match dispatch(&s, &rooms, action, access).await {
            Err(e) if e == tcggym_server::OPEN_SESSION && let Some((_, owner)) = &entry
                && departure::pending(&rooms, owner).await => {
                return Err("Still leaving your last room. Try again in a moment.".into());
            }
            result => result?,
        };
        if let Some(id) = reply["game_id"].as_u64() {
            let mut registry = rooms.0.lock().await;
            if let Err(error) = registry.remember(id, entry).await {
                let removed = registry.active.remove(&id);
                drop(registry);
                if let Some((seat, _)) = removed {
                    let main = endpoint();
                    let _ = Departure::Lobby.deliver(&seat, access, main, beta_server(main).unwrap_or(main)).await;
                }
                return Err(error);
            }
        }
        return Ok(reply);
    }
    if matches!(action, Action::History { .. } | Action::Download { .. }) {
        let (access, owner) = accounts.room_session().await?.ok_or(crate::accounts::REQUIRED)?;
        let owner = owner.ok_or(crate::accounts::REQUIRED)?;
        if let Action::Download { code, dest, beta } = action {
            let bytes = fetch_download(&code, beta, &access).await?;
            return accounts.with_replay_owner(&owner, || {
                with_shell(&s, |shell| match dest {
                    Some(dest) => shell.save_download(&dest, &bytes).map(|()| Value::Null),
                    None => shell.open_download(&bytes),
                })
            }).await;
        }
        if let Action::History { before } = action {
            let rows = history_page(&rooms, &owner, &access, before).await?;
            return accounts.with_replay_owner(&owner, || Ok(rows)).await;
        }
        unreachable!("handled online history action");
    }
    let access = if matches!(
        action,
        Action::NewSession { .. } | Action::ProgramDecks { .. } | Action::SessionCatalog { .. } | Action::EditSession { .. } | Action::SessionAct { .. } | Action::SessionNext { .. }
        | Action::Message { .. }
        | Action::PreviewRoom { .. } | Action::RewindRoom { .. }
            | Action::Programs { .. }
            | Action::Rematch { .. }
            | Action::ChooseProgram { .. }
            | Action::OpenRecord { .. }
    ) {
        accounts.room_access().await?
    } else {
        None
    };
    if let Action::PreviewRoom { address, .. } = &action {
        if (hosted() || access.is_some()) && address != endpoint() {
            return Err("Use the room server configured for this build.".into());
        }
    }
    dispatch(&s, &rooms, action, access.as_deref()).await
}

async fn history_page(rooms: &Rooms, owner: &str, access: &str, before: Option<String>) -> Res<Value> {
    let Some(beta) = beta_server(endpoint()) else {
        return Ok(Value::Array(
            tcggym_server::download::history(endpoint(), access, before).await?,
        ));
    };
    // Beta games are kept by the beta server: list both, newest first.
    let at = match &before {
        None => [Page::From(None), Page::From(None)],
        Some(code) => rooms.0.lock().await.history.get(&(owner.to_owned(), code.clone())).cloned().unwrap_or_else(|| {
            let code = code.split_once(':').map_or(code.as_str(), |(_, code)| code);
            [Page::From(Some(code.to_owned())), Page::From(Some(code.to_owned()))]
        }),
    };
    let page = |address: &'static str, at: Page| async move {
        match at {
            Page::From(before) => Some(tcggym_server::download::history(address, access, before).await),
            Page::Done => None,
        }
    };
    let (main, beta) = tokio::join!(page(endpoint(), at[0].clone()), page(beta, at[1].clone()));
    // The main history decides; without the beta server, show the main games.
    let main = main.transpose()?;
    let (rows, next) = merge_history([main, beta.and_then(Result::ok)], &at);
    if let Some(last) = rows.last().and_then(|row| row["code"].as_str()) {
        let channel = if rows.last().is_some_and(|row| row["beta"] == true) { "beta" } else { "main" };
        rooms.0.lock().await.history.insert((owner.to_owned(), format!("{channel}:{last}")), next);
    }
    Ok(Value::Array(rows))
}

async fn fetch_download(code: &str, beta: Option<bool>, access: &str) -> Res<Vec<u8>> {
    let address = if beta == Some(true) {
        beta_server(endpoint()).ok_or("Beta replays are unavailable here.")?
    } else {
        endpoint()
    };
    match tcggym_server::download::fetch(address, access, code).await {
        Err(error) if beta.is_none() => match beta_server(endpoint()) {
            Some(beta) => tcggym_server::download::fetch(beta, access, code).await.map_err(|_| error),
            None => Err(error),
        },
        result => result,
    }
}

async fn current_seat(rooms: &Rooms, id: u64) -> Res<(Arc<Seat>, Arc<RoomCatalog>)> {
    let registry = rooms.0.lock().await;
    if registry.live.as_ref().is_none_or(|live| live.0 != id) {
        return Err("This session is no longer active.".into());
    }
    registry.active.get(&id).cloned().ok_or_else(|| "Session closed.".into())
}

async fn dispatch(s: &AppState, rooms: &Rooms, action: Action, access: Option<&str>) -> Res<Value> {
    // The seat client bounds each request independently (5 s, or 20 s
    // for a sleeping beta server). A position and its clock can need both.
    use Action::*;
    match action {
        Programs { beta, online_only } => {
            let address = if beta { beta_server(endpoint()).unwrap_or(endpoint()) } else { endpoint() };
            let access = access.ok_or("Sign in to choose a program.")?;
            return Ok(json!(if online_only {
                Seat::online_programs(address, access).await?
            } else {
                Seat::programs(address, access).await?
            }));
        }
        _ => {}
    }
    if let PreviewRoom { address, code } = &action {
        let preview = match Seat::room_preview(address, code, access).await {
            Err(e) if e == tcggym_server::NO_ROOM => {
                let Some(beta) = beta_server(address) else { return Err(e) };
                Seat::room_preview(beta, code, access).await?
            }
            other => other?,
        };
        return Ok(json!(preview));
    }
    if let Enter {
        session_name,
        rewind_limit,
        reviewed_timer,
        rewind,
        address,
        pack,
        selection,
        deck,
        code,
        has_program_seat,
    } = action
    {
        let beta = beta_server(&address);
        return enter_friend(s, rooms, &address, beta, pack, selection, deck, code, has_program_seat, rewind, access, session_name, rewind_limit, reviewed_timer).await;
    }
    let server = |beta| if beta {
        beta_server(endpoint()).ok_or("Beta formats are unavailable on this server.")
    } else { Ok(endpoint()) };
    if let ProgramDecks { program, manifest, beta } = action {
        let access = access.ok_or("Sign in to view recommended decks.")?;
        return Ok(json!(Seat::program_decks(server(beta)?, access, &program, manifest).await?));
    }
    if let Wait { id } = action {
        let events = {
            let registry = rooms.0.lock().await;
            registry.active.get(&id).map(|(seat, _)| seat.events()).ok_or("Room closed.")?
        };
        let Some(update) = events.wait().await else { return Ok(Value::Null) };
        let mut registry = rooms.0.lock().await;
        let seat = &registry.active.get(&id).ok_or("Room closed.")?.0;
        let Some(update) = seat.validate_update(&events, update) else { return Ok(Value::Null) };
        let Some(position) = update.position else {
            return Ok(json!({ "lobby": update.status }));
        };
        if registry.clocks.get(&id).is_some_and(|c| c.revision > position.revision) {
            return Ok(Value::Null);
        }
        let board = render_position(&mut registry, id, position, Some(update.status)).await?;
        return Ok(json!({ "board": board }));
    }
    if let SessionCatalog { pack, beta } = action {
        return Ok(json!(Seat::session_catalog(server(beta)?, &pack, access).await?));
    }
    // Clone the authenticated handle, then release the registry before I/O.
    // Closing or leaving a seat must not queue behind a dead socket.
    let lookup = |id| async move {
        rooms.0.lock().await.active.get(&id).cloned().ok_or("Room closed.")
    };
    let polled = matches!(action, Read { .. });
    let (id, position, pushed) = match action {
        Connect { pack, deck, format, rewind_limit } => {
            let files = with_shell(s, |app| {
                tcggym_server::for_format(app.hub.catalog_files(&pack)?, format.as_deref())
            })?;
            let game = Arc::new(Game::load(&files).map_err(|e| e.to_string())?);
            let (listener, seat) = LocalRoom::open_with_rewind(files.clone(), deck, rewind_limit).await?;
            let mut registry = rooms.0.lock().await;
            let mut reply = registry.register(seat, Arc::new(RoomCatalog { game, files }))?;
            let id = reply["game_id"].as_u64().ok_or("Missing room ID.")?;
            reply["address"] = json!(listener.address());
            registry.local.insert(id, listener);
            return Ok(reply);
        }
        NewSession { id, deck, name } => {
            let (old,catalog)=lookup(id).await?;
            let summary=old.session_read(endpoint()).await?;
            if summary.ending.is_none() {return Err(OCCUPIED.into())}
            let program_deck = if summary.program_id.is_some() {
                old.status().await.ok().and_then(|s| s.program_deck)
            } else { None };
            let seat=Seat::enter_session_with(server(summary.beta)?,&catalog.game,deck,None,name,access,
                summary.setup.rewind,summary.setup.rewind_limit,Some(summary.setup.timer),summary.program_id,program_deck).await?;
            return rooms.0.lock().await.register(seat,catalog);
        }
        SessionRead { id, beta, known } => {
            let seat=lookup(id).await?.0;
            let view=match seat.session_changes(server(beta)?,known).await {
                Err(_) if beta=>seat.session_changes(endpoint(),known).await?,
                result=>result?,
            };
            if view.ending.is_some() { rooms.0.lock().await.release(id).await; }
            return Ok(json!(view));
        }
        SessionAct { id, change: SessionAction::Leave, .. } => return departure::queue(rooms, id, Departure::Between).await,
        SessionAct { id, change, beta, manifest } => {
            let (seat, current)=lookup(id).await?;
            let pack=&current.game.manifest.pack_id;
            let pin=match &change {
                SessionAction::Offer { setup, .. } => Some(&setup.manifest),
                SessionAction::Accept { .. } => Some(manifest.as_ref().ok_or("Check the proposed game version.")?),
                _ => None,
            };
            if let Some(pin)=pin {
                // Resolve the same signed release *before* consenting. No settings
                // or files from the other player are trusted.
                let game=RoomCatalog::load(s,pack,Some(pin),None).await?;
                if tcggym_server::beta_format(&game.game)!=beta {return Err("Check the selected format.".into())}
            }
            seat.session_act(server(beta)?,change,access).await?;
            return Ok(Value::Null);
        }
        EditSession {id, generation, setup, beta, deck} => {
            let (seat, current) = current_seat(rooms, id).await?;
            let catalog = RoomCatalog::load(s, &current.game.manifest.pack_id, Some(&setup.manifest), None).await?;
            if tcggym_server::beta_format(&catalog.game) != beta { return Err("Check the selected format.".into()); }
            let updated = seat.edit_session(server(beta)?, generation, setup, deck, access).await?;
            let moved = updated.code() != seat.code();
            let mut registry = rooms.0.lock().await;
            let Some((_, saved)) = registry.live.as_ref().filter(|(active,_)| *active == id) else {
                drop(registry);
                if moved { let _ = updated.leave_lobby().await; }
                return Err("This session is no longer active.".into());
            };
            let entry = saved.as_ref().map(|saved| (saved.entry.clone(), saved.owner.clone()));
            let reply = registry.register(updated, catalog)?;
            let next_id = reply["game_id"].as_u64().ok_or("Missing session ID.")?;
            if let Err(error) = registry.remember(next_id, entry).await {
                if let Some((new_seat, _)) = registry.active.remove(&next_id) {
                    drop(registry);
                    if moved { let _ = new_seat.leave_lobby().await; }
                }
                return Err(error);
            }
            if let Some((old, _)) = registry.active.remove(&id) {
                drop(registry);
                if moved { let _ = old.leave_lobby().await; }
            }
            return Ok(reply);
        }
        SessionNext {id, next, beta, manifest} => {
            let (seat, current)=current_seat(rooms, id).await?;
            let next_catalog=RoomCatalog::load(s,&current.game.manifest.pack_id,Some(&manifest),None).await?;
            if tcggym_server::beta_format(&next_catalog.game)!=beta {return Err("Check the game version.".into())}
            let next=seat.session_next(server(beta)?,&next,manifest,access).await?;
            let mut registry = rooms.0.lock().await;
            let entry=registry.live.as_ref().filter(|(active,_)|*active==id)
                .ok_or("This session is no longer active.")?.1.as_ref().map(|saved| (saved.entry.clone(), saved.owner.clone()));
            let reply=registry.register(next,next_catalog)?;
            let next_id=reply["game_id"].as_u64().ok_or("Missing room ID.")?;
            if let Err(error)=registry.remember(next_id,entry).await {
                registry.active.remove(&next_id);
                return Err(error);
            }
            return Ok(reply);
        }
        StayLobby {id} => return Ok(json!(lookup(id).await?.0.stay_lobby().await?)),
        LeaveLobby {id} => return departure::queue(rooms, id, Departure::Lobby).await,
        Abandon {id, revision} => return departure::queue(rooms, id, Departure::Game { revision }).await,
        ProgramDecks {..} | SessionCatalog {..} | PreviewRoom {..} | Restore | FlushLeave | Programs { .. } | Enter { .. } | History { .. } | Download { .. } | OpenFinished { .. } => {
            return Err("This room request was already handled.".into())
        }
        Rematch { id } => {
            let (seat, catalog) = lookup(id).await?;
            let seat = seat.rematch(access).await?;
            return rooms.0.lock().await.register(seat, catalog);
        }
        Message { id, message_id, text, name } => {
            if rooms.0.lock().await.local.contains_key(&id) {
                return Err("Chat is only available in online games.".into());
            }
            let message = tcggym_server::RoomMessage { id: message_id, text, name, action: None };
            lookup(id).await?.0.show_message(access.ok_or("Sign in to send a message.")?, message).await?;
            if let Some(last) = rooms.0.lock().await.clocks.get_mut(&id) {
                last.at -= CLOCK_REFRESH;
            }
            return Ok(Value::Null);
        }
        ChooseProgram {
            id,
            generation,
            program,
        } => {
            if access.is_none() && !rooms.0.lock().await.local.contains_key(&id) {
                return Err("Sign in before choosing a program.".into());
            }
            return Ok(json!(
                lookup(id).await?.0
                    .ready_with_program(generation, program, access)
                    .await?
            ));
        }
        OpenRecord { id } => {
            if access.is_none() && !rooms.0.lock().await.local.contains_key(&id) {
                return Ok(Value::Null);
            };
            let (seat, catalog) = lookup(id).await?;
            let record = seat.post_game_record(access).await?;
            let replay = record.rebuild(&catalog.files)?;
            let steps = replay.steps();
            let mut registry = rooms.0.lock().await;
            if !registry.active.contains_key(&id) { return Err("Room closed.".into()); }
            registry.records.insert(id, replay);
            return Ok(json!(steps));
        }
        RecordFrame { id, step, seat } => {
            if seat > 1 {
                return Err("Unknown seat.".into());
            }
            let registry = rooms.0.lock().await;
            let replay = registry.records.get(&id).ok_or("No post-game record.")?;
            let (observation, reveals) = replay.frame(step, seat)?;
            let history = replay.match_logs.as_ref().map(|logs| logs[seat].as_slice());
            let (log, messages) = timeline(history, &reveals, &replay.messages, step as u64);
            let mut frame = json!({"replay_id":id,"step":step,"observation":observation,"log":log,
                "messages":messages});
            if step == replay.steps() && let Some(zones) = replay.final_zones() {
                frame["final_zones"] = json!(zones);
            }
            return Ok(frame);
        }
        RewindRoom { id, op } => {
            let reply = lookup(id).await?.0.rewind(op, access).await;
            if let Some(last) = rooms.0.lock().await.clocks.get_mut(&id) { last.at -= CLOCK_REFRESH; }
            reply?;
            return Ok(Value::Null);
        }
        Wait { .. } => unreachable!("handled before locking the registry"),
        Status { id } => return Ok(json!(lookup(id).await?.0.status().await?)),
        Ready { id, generation } => return Ok(json!(lookup(id).await?.0.ready(generation).await?)),
        Configure {
            id,
            generation,
            deck,
            timer,
        } => {
            return Ok(json!(
                lookup(id).await?.0.configure_deck(generation, deck, timer).await?
            ));
        }
        Close { id } => {
            let mut registry = rooms.0.lock().await;
            registry.release(id).await;
            registry.records.remove(&id);
            registry.clocks.remove(&id);
            let removed = registry.active.remove(&id);
            registry.local.remove(&id);
            drop(registry);
            if let Some((seat, _)) = removed {
                // A connection loss is covered by server-side invitation expiry.
                let _ = seat.cancel_invite().await;
            }
            return Ok(Value::Null);
        }
        Read { id } => match lookup(id).await?.0.read().await? {
            None => return Ok(Value::Null),
            Some(pos) => (id, pos, None),
        },
        Choose { id, revision, .. } | Concede { id, revision } => {
            let decision = match action {
                Choose { choice, .. } => Decision::Choose(choice),
                _ => Decision::Concede,
            };
            let (pos, status) = lookup(id).await?.0.play_live(revision, decision).await?;
            (id, pos, status)
        }
        Frame { id, step } => {
            let pos = lookup(id).await?.0.frame(step).await?;
            let registry = rooms.0.lock().await;
            let checkpoint = registry.clocks.get(&id);
            let (log, messages) = timeline(
                checkpoint.and_then(|c| c.match_log.as_deref()), &pos.reveals,
                checkpoint.map_or(&[][..], |c| &c.messages), step,
            );
            return Ok(with_reveal(
                &pos,
                json!({"replay_id":id,"step":step,"log":log,"observation":pos.observation,"messages":messages}),
            ));
        }
    };
    let revision = position.revision;
    // A move may already have its own clock and log. A missed fallback
    // poll must never turn a confirmed move into a retry.
    let recent = rooms.0.lock().await.clocks.get(&id).is_some_and(|c| {
        polled && c.revision == revision && c.at.elapsed() < if c.rewind { Duration::from_millis(650) } else { CLOCK_REFRESH }
    });
    let status = if pushed.is_some() || recent { pushed } else {
        match lookup(id).await?.0.status().await {
            Err(e) if polled && departure::gone(&e) => return Err(e),
            result => result.ok(),
        }
    };
    let mut registry = rooms.0.lock().await;
    if !registry.active.contains_key(&id) { return Err("Room closed.".into()); }
    let stale = registry.clocks.get(&id).is_some_and(|c| c.revision > revision);
    render_position(&mut registry, id, position, if stale { None } else { status }).await
}

// Live frames and recovery reads go through one visibility and rendering path.
async fn render_position(registry: &mut Registry, id: u64, position: Position,
    status: Option<tcggym_server::RoomStatus>) -> Res<Value> {
    let revision = position.revision;
    let mut result = snapshot(id, &position);
    // The board shows the format's own spots (the Double DON!!) from the start, as offline.
    if let Some((_, catalog)) = registry.active.get(&id) {
        result["online"]["format"] = json!(Manifest::new(&catalog.game).format);
    }
    if let Some(status) = status {
        let checkpoint = Checkpoint {
            session_id:status.session_id,
            names:status.names,
            at: Instant::now(),
            revision,
            clock: json!(status.clock),
            programs: json!(status.programs),
            rewind: status.rewind,
            take_back: status.take_back,
            chat_enabled: status.chat_enabled,
            messages: status.messages,
            match_log: status.match_log,
        };
        registry.clocks.insert(id, checkpoint);
    }
    // Keep the last successful poll across a missed checkpoint. The status
    // request may also have raced ahead of the position we just received.
    let checkpoint = registry.clocks.get(&id);
    let (log, messages) = timeline(
        checkpoint.and_then(|c| c.match_log.as_deref()), &position.reveals,
        checkpoint.map_or(&[][..], |c| &c.messages), revision,
    );
    result["log"] = log;
    if let Some(c) = checkpoint {
        result["online"]["clock"] = c.clock.clone();
        result["online"]["programs"] = c.programs.clone();
        result["online"]["session_id"]=json!(c.session_id);
        result["online"]["names"]=json!(c.names);
        if c.rewind {
            result["online"]["rewind"] = json!(true);
            if let Some(view) = &c.take_back && view.revision == revision {
                result["online"]["take_back"] = json!(view);
            }
        }
        result["online"]["chat_enabled"] = json!(c.chat_enabled);
        if !messages.is_empty() {
            result["online"]["messages"] = json!(messages);
        }
    }
    if position.finished() && result["online"]["session_id"].is_null() {
        registry.release(id).await;
    }
    Ok(result)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
async fn enter(
    s: &AppState,
    rooms: &Rooms,
    address: &str,
    beta: Option<&str>,
    pack: String,
    selection: Option<RoomGame>,
    deck: Deck,
    code: Option<String>,
    has_program_seat: bool,
    rewind: bool,
    access: Option<&str>,
) -> Res<Value> {
    enter_friend(s,rooms,address,beta,pack,selection,deck,code,has_program_seat,rewind,access,None,default_rewind_limit(),None).await
}

#[allow(clippy::too_many_arguments)]
async fn enter_friend(
    s: &AppState,
    rooms: &Rooms,
    address: &str,
    beta: Option<&str>,
    pack: String,
    selection: Option<RoomGame>,
    deck: Deck,
    code: Option<String>,
    has_program_seat: bool,
    rewind: bool,
    access: Option<&str>,
    session_name: Option<String>,
    rewind_limit: Option<u8>,
    reviewed_timer: Option<Timer>,
) -> Res<Value> {
    let (mut address, required) = match &code {
        Some(invite) => {
            let beta_rules = with_shell(s, |app| {
                let game = app.hub.catalog(&pack)?;
                if !game.supports_online_rooms() {
                    return Err(tcggym_server::UNSUPPORTED_GAME.into());
                }
                Ok(if crate::game_updates::has_feed(&pack) {
                    crate::game_updates::beta_enabled(&app.data)
                } else {
                    game.formats.iter().any(|f| f.beta)
                })
            })?;
            let (address, manifest) = find_room(address, beta, invite, access, beta_rules).await?;
            (address, Some(manifest))
        }
        None => (address.to_owned(), None),
    };
    let pin = required.as_ref().or_else(|| selection.as_ref()?.manifest.as_ref());
    let catalog = RoomCatalog::load(s, &pack, pin, selection.as_ref()).await?;
    let program_deck = selection.as_ref().and_then(|s| s.program_deck.clone());
    let game = &catalog.game;
    if match &deck {
        Deck::Registered(id) => game.deck_index(id).is_none(),
        Deck::List { cards } => cards
            .iter()
            .any(|(id, _)| !game.card_index.contains_key(id)),
    } {
        return Err("Choose a deck available in this game version and format.".into());
    }
    let options = RoomOptions {
        rewind,
        rewind_limit,
        requested_program: selection.and_then(|s| s.requested_program),
        has_program_seat,
        ..Default::default()
    };
    let creating = code.is_none();
    if let Some(beta) = beta.filter(|_| code.is_none() && tcggym_server::beta_format(game)) {
        address = beta.to_owned();
    }
    let on_beta = beta == Some(address.as_str());
    let seat = if let Some(name)=session_name.filter(|_| (!has_program_seat || options.requested_program.is_some()) && access.is_some()) {
        match Seat::enter_session_with(&address,game,deck.clone(),code.clone(),
            (!name.is_empty()).then_some(name),access,rewind,rewind_limit,reviewed_timer,
            options.requested_program.clone(),program_deck.clone()).await {
            Err(e) if e==tcggym_server::SESSION_UNSUPPORTED && options.requested_program.is_none() && program_deck.is_none() => Seat::enter_room(&address,game,deck,code,None,access,options).await,
            result => result,
        }
    } else {
        Seat::enter_room(&address, game, deck, code, None, access, options).await
    }
        .map_err(|e| match e {
            // The installed game opted in. A refusal here is about this server's catalog.
            e if e == tcggym_server::UNSUPPORTED_GAME => "This server doesn't host this game. You can play it on this computer.".into(),
            // The beta server is redeployed for each beta rules release; it may briefly lag behind.
            e if on_beta && creating && e == tcggym_server::MISMATCH => BETA_BEHIND.into(),
            e => missing_cards(e, creating, &game.manifest.pack_version),
        })?;
    rooms.0.lock().await.register(seat, catalog)
}

// A status poll can be ahead of the board. Bound both streams by the same
// revision, then translate the old reveal offsets to this viewer’s line count.
pub(crate) fn timeline(
    history: Option<&[tcggym_server::MatchLine]>,
    reveals: &[(usize, String)],
    annotations: &[tcggym_server::Annotation],
    step: u64,
) -> (Value, Vec<tcggym_server::Annotation>) {
    let mut messages = annotations[..annotations.partition_point(|m| m.revision <= step)].to_vec();
    let Some(history) = history else {
        // Older referees and files have only public reveals.
        let log = reveals.iter().map(|(seat, card)| {
            json!({"seat":seat,"text":format!("Player {} revealed {card}.",seat+1)})
        }).collect();
        return (Value::Array(log), messages);
    };
    let lines = &history[..history.partition_point(|line| line.revision <= step)];
    for message in &mut messages {
        message.after = lines.partition_point(|line| line.revision <= message.revision);
    }
    (json!(lines), messages)
}

pub(crate) fn with_reveal(pos: &Position, mut reply: Value) -> Value {
    if pos.finished() {
        if let Some(cards) = &pos.post_game_reveal {
            reply["post_game_reveal"] = json!(cards);
        }
        if let Some(zones) = &pos.final_zones {
            reply["final_zones"] = json!(zones);
        }
    }
    reply
}

fn snapshot(id: u64, pos: &Position) -> Value {
    let view = &pos.observation.view;
    let turn = view.turn;
    let outcome = if let Some(end) = &pos.timeout {
        json!({"winner":end.winner,"reason":{"kind":"timeout","cutoff":end.cutoff,"comparison":end.comparison},"turn":turn,"decks":[]})
    } else if let Some(seat) = pos.conceded_by {
        json!({"winner":1-seat,"reason":{"kind":"conceded"},"turn":turn,"decks":[]})
    } else if let Some(end) = &view.result {
        json!({"winner":end.winner,"reason":end.reason,"turn":turn,"decks":[]})
    } else {
        Value::Null
    };
    let status = if pos.finished() {
        "over"
    } else if view.decision_maker == Some(view.viewer) {
        "your-move"
    } else {
        "waiting-for-opponent"
    };
    with_reveal(
        pos,
        json!({"game_id":id,"human_seat":view.viewer,"pack_id":pos.observation.pack_id,
        "online":{"revision":pos.revision},"status":status,"observation":pos.observation,
        "outcome":outcome}),
    )
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::DesktopApp;
    use Action::*;
    use tcggym_app::dto::PackSource;
    use tcggym_server::host::Server;

    #[tokio::test]
    async fn only_the_current_seat_can_remove_its_relaunch_credential() {
        let entry = Arc::new(keyring::Entry::new_with_credential(Box::<keyring::mock::MockCredential>::default()));
        entry.set_password("test seat").unwrap();
        let saved = StoredSeat { owner: "owner".into(), entry: entry.clone(), value: "test seat".into() };
        let mut registry = Registry { live: Some((12, Some(saved))), ..Default::default() };
        registry.release(11).await;
        assert_eq!(entry.get_password().unwrap(), "test seat");
        registry.release(12).await;
        assert!(registry.live.is_none());
        assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
    }

    #[test]
    fn chat_uses_the_visible_move_prefix_even_when_status_runs_ahead() {
        let history = [1, 2, 2, 5].map(|revision| tcggym_server::MatchLine {
            revision, seat: 1, text: format!("Move {revision}"),
        });
        let annotations = [0, 2, 3, 5].map(|revision| tcggym_server::Annotation {
            seat: 0, program_id: None, revision, turn: 1, timestamp_ms: 0, after: 0,
            message: tcggym_server::RoomMessage {
                id: revision as u32, text: "Hello".into(), name: None, action: None,
            },
        });
        let (log, chat) = timeline(Some(&history), &[], &annotations, 3);
        assert_eq!(log, json!(&history[..3]));
        assert_eq!(chat.iter().map(|m| m.after).collect::<Vec<_>>(), [0, 3, 3]);
        let (log, chat) = timeline(None, &[(1, "test".into())], &annotations, 2);
        assert_eq!(log[0]["text"], "Player 2 revealed test.");
        assert_eq!(chat, annotations[..2]);
    }

    #[test]
    fn online_history_merges_beta_games_newest_first_and_pages_each_server() {
        let rows = |prefix: &str, times: &[u32]| {
            let row = |t: &u32| json!({"code": format!("{prefix}{t:03}"), "finished_at": format!("2027-01-01T00:{t:03}")});
            times.iter().map(row).collect::<Vec<_>>()
        };
        let codes = |page: &[Value]| page.iter().map(|r| r["code"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let start = [Page::From(None), Page::From(None)];
        // 50 of 60 main games and 3 beta games: the first page interleaves them by time.
        let main: Vec<u32> = (10..60).rev().map(|t| t * 2).collect();
        let (page, next) = merge_history([Some(rows("M", &main)), Some(rows("B", &[101, 51, 1]))], &start);
        let shown = codes(&page);
        assert_eq!(shown.len(), HISTORY_PAGE);
        assert_eq!(shown[0], "M118");
        assert!(shown.contains(&"B101".into()) && shown.contains(&"B051".into()));
        assert!(!shown.contains(&"B001".into()));
        let last_main = shown.iter().rev().find(|c| c.starts_with('M')).cloned();
        assert_eq!(next, [Page::From(last_main), Page::From(Some("B051".into()))]);
        // A server whose last games were all shown is done; no beta server leaves the main history.
        let (page, next) = merge_history([Some(rows("M", &[4, 2])), Some(rows("B", &[3]))], &start);
        assert_eq!(codes(&page), ["M004", "B003", "M002"]);
        assert_eq!(page[0]["beta"], false);
        assert_eq!(page[1]["beta"], true);
        assert_eq!(next, [Page::Done, Page::Done]);
        let (page, next) = merge_history([Some(rows("M", &[4])), None], &start);
        assert_eq!(codes(&page), ["M004"]);
        assert_eq!(next, [Page::Done, Page::Done]);
    }

    #[test]
    fn room_and_replay_address_matches_the_build_switch() {
        let expected = match option_env!("VITE_TCGGYM_ONLINE") {
            Some("1") => "https://tcggym-rooms.fly.dev",
            _ => "127.0.0.1:8787",
        };
        assert_eq!(endpoint(), expected);
    }

    async fn run(s: &AppState, rooms: &Rooms, action: Action) -> Res<Value> {
        dispatch(s, rooms, action, None).await
    }

    #[tokio::test]
    async fn desktop_can_host_a_local_program_without_accounts_or_storage() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = DesktopApp::new(temp.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        let state = AppState(std::sync::Mutex::new(app));
        let rooms = Rooms::default();
        let opened = run(
            &state,
            &rooms,
            Connect {
                rewind_limit: Some(0),
                format: None,
                pack: "onepiece-ruleset".into(),
                deck: Deck::Registered("test-red".into()),
            },
        )
        .await
        .unwrap();
        assert!(!opened.to_string().contains("token"));
        let id = opened["game_id"].as_u64().unwrap();
        let status = run(&state, &rooms, Status { id }).await.unwrap();
        let game = with_shell(&state, |app| app.hub.catalog("onepiece-ruleset")).unwrap();
        let guest = Seat::enter_as(
            opened["address"].as_str().unwrap(),
            &game,
            "test-green".into(),
            Some(status["invite"].as_str().unwrap().into()),
            Some(tcggym_server::Program {
                program_name: "Example".into(),
                level: "1".into(),
            }),
            None,
        )
        .await
        .unwrap();
        let status = run(&state, &rooms, Status { id }).await.unwrap();
        assert_eq!(status["program_id"], guest.code());
        let generation = status["generation"].as_u64().unwrap();
        guest.ready(generation).await.unwrap();
        run(
            &state,
            &rooms,
            ChooseProgram {
                id,
                generation,
                program: guest.code().into(),
            },
        )
        .await
        .unwrap();
        let start = run(&state, &rooms, Read { id }).await.unwrap();
        assert_eq!(start["online"]["programs"][1]["program_name"], "Example");
        assert!(run(&state, &rooms, OpenRecord { id }).await.is_err());
        run(&state, &rooms, Concede { id, revision: 0 })
            .await
            .unwrap();
        assert_eq!(run(&state, &rooms, OpenRecord { id }).await.unwrap(), 0);
        let final_frame = run(&state, &rooms, RecordFrame { id, step: 0, seat: 0 }).await.unwrap();
        assert!(final_frame["final_zones"][1]["hand"].is_array());
        assert!(final_frame["final_zones"][1]["deck"].is_array());
        assert!(guest.post_game_record(None).await.is_ok());
        run(&state, &rooms, Close { id }).await.unwrap();
        assert!(rooms.0.lock().await.local.is_empty());
    }

    const DOUBLE: &str = "double-test-2026-11-27";

    /// Beta rules: the included game relabelled `0.1.2-beta.1`, plus an invented beta format with a Double DON!!.
    fn beta_rules() -> Vec<(String, String)> {
        let mut files = tcggym_server::host::one_piece_test_files().unwrap();
        let (_, manifest) = files.iter_mut().find(|(p, _)| p == "manifest.json").unwrap();
        let mut data: Value = serde_json::from_str(manifest).unwrap();
        data["pack_version"] = json!("0.1.2-beta.1");
        *manifest = data.to_string();
        let standard = &files.iter().find(|(p, _)| p == "formats/standard-2026-11-27.json").unwrap().1;
        let mut double: Value = serde_json::from_str(standard).unwrap();
        double["id"] = json!(DOUBLE);
        double["name"] = json!("Double test (beta)");
        double["beta"] = json!(true);
        double["resource_variants"] = json!([{"id": "TX-DDON", "name": "Test Double", "kind": "don", "copies": 1,
            "attach_bonus": 2000, "first": true, "text": "Invented test variant."}]);
        files.push((format!("formats/{DOUBLE}.json"), double.to_string()));
        files
    }

    async fn join_room(s: &AppState, rooms: &Rooms, main: &str, beta: &str, code: &str) -> Res<Value> {
        let deck = Deck::Registered("test-green".into());
        enter(s, rooms, main, Some(beta), "onepiece-ruleset".into(), None, deck, Some(code.into()), false, false, None).await
    }

    async fn create_room(s: &AppState, rooms: &Rooms, main: &str, beta: &str, format: &str) -> Res<Value> {
        let selection = RoomGame { manifest: None, program_deck: None, requested_program: None, version: "0.1.2-beta.1".into(), format: Some(format.into()) };
        let deck = Deck::Registered("test-red".into());
        enter(s, rooms, main, Some(beta), "onepiece-ruleset".into(), Some(selection), deck, None, false, false, None).await
    }

    #[tokio::test]
    async fn main_rooms_use_stable_cards_even_with_preview_updates_installed() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = DesktopApp::new(dir.path().to_owned());
        let preview = "0.1.1+cards.1.2.0-beta.1";
        for version in ["0.1.1+cards.1.0.0", "0.1.1+cards.1.1.0", "0.1.1+community.abc", preview] {
            let mut files = tcggym_server::host::one_piece_test_files().unwrap();
            let manifest = &mut files.iter_mut().find(|(p, _)| p == "manifest.json").unwrap().1;
            *manifest = manifest.replace("0.1.1", version);
            app.hub.retain(files.clone()).unwrap();
            app.hub.install(files).unwrap();
        }
        let state = AppState(std::sync::Mutex::new(app));
        let selection = RoomGame { manifest: None, program_deck: None, requested_program: None, version: preview.into(), format: Some("standard-2026-11-27".into()) };
        let room = RoomCatalog::load(&state, "onepiece-ruleset", None, Some(&selection)).await.unwrap();
        assert_eq!(room.game.manifest.pack_version, "0.1.1+cards.1.1.0");
    }

    #[tokio::test]
    async fn folder_rooms_use_their_own_declaration_and_never_fetch_another_feed() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = DesktopApp::new(dir.path().to_owned());
        let mut files = crate::hub::public_files(&PackSource::GinRummy).unwrap();
        let text = &mut files.iter_mut().find(|(p, _)| p == "manifest.json").unwrap().1;
        let mut manifest: Value = serde_json::from_str(text).unwrap();
        manifest["online_rooms"] = json!(true);
        manifest["pack_id"] = json!("example-rules");
        manifest["game"] = json!("example");
        *text = manifest.to_string();
        app.hub.install(files).unwrap();
        let state = AppState(std::sync::Mutex::new(app));
        let room = RoomCatalog::load(&state, "example-rules", None, None).await.unwrap();
        let host = |server: Server| async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap().to_string();
            tokio::spawn(server.loopback_test().serve_fixture(listener));
            address
        };
        let rooms = Rooms::default();
        let address = host(Server::from_catalogs([room.files.clone()]).unwrap()).await;
        let deck = || Deck::Registered("standard".into());
        let opened = enter(&state, &rooms, &address, None, "example-rules".into(), None, deck(), None, false, false, None).await.unwrap();
        let code = opened["code"].as_str().unwrap().to_owned();
        let joined = enter(&state, &rooms, &address, None, "example-rules".into(), None, deck(), Some(code), false, false, None).await.unwrap();
        assert_eq!(joined["seat"], 1);
        let other = host(Server::public_packs().unwrap()).await;
        let refused = enter(&state, &rooms, &other, None, "example-rules".into(), None, deck(), None, false, false, None).await.unwrap_err();
        assert_eq!(refused, "This server doesn't host this game. You can play it on this computer.");
        let mut pin = Manifest::new(&room.game);
        RoomCatalog::load(&state, "example-rules", Some(&pin), None).await.unwrap();
        pin.pack_version = "1.2.3".into();
        let err = RoomCatalog::load(&state, "example-rules", Some(&pin), None).await.err().unwrap();
        assert!(err.contains("That exact game is unavailable."), "{err}");
    }

    #[tokio::test]
    async fn unsupported_room_games_are_refused_before_loading_a_release() {
        let dir = tempfile::tempdir().unwrap();
        let mut desktop = DesktopApp::new(dir.path().to_owned());
        desktop.install(&PackSource::GinRummy).unwrap();
        let app = AppState(std::sync::Mutex::new(desktop));
        assert_eq!(RoomCatalog::load(&app, "gin-rummy", None, None).await.err().unwrap(), tcggym_server::UNSUPPORTED_GAME);
    }

    #[tokio::test]
    async fn beta_format_rooms_use_the_beta_server_and_stable_formats_the_main_one() {
        let main = Server::public_packs().unwrap().loopback_test();
        let beta = Server::from_catalogs_where([tcggym_server::host::one_piece_test_files().unwrap(), beta_rules()], true)
            .unwrap()
            .loopback_test();
        let mut addresses = Vec::new();
        for server in [main, beta] {
            let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            addresses.push(socket.local_addr().unwrap().to_string());
            tokio::spawn(server.serve_fixture(socket));
        }
        let (main, beta) = (addresses[0].as_str(), addresses[1].as_str());
        let temp = tempfile::tempdir().unwrap();
        let desktop = |name: &str, beta_on: bool| {
            let mut app = DesktopApp::new(temp.path().join(name));
            app.install(&PackSource::Onepiece).unwrap();
            if beta_on {
                crate::game_updates::set_beta(&app.data, true).unwrap();
                app.hub.retain(beta_rules()).unwrap();
                app.hub.install(beta_rules()).unwrap();
            }
            (AppState(std::sync::Mutex::new(app)), Rooms::default())
        };
        let (a, a_rooms) = desktop("a", true);
        let (b, b_rooms) = desktop("b", false);
        let (c, c_rooms) = desktop("c", true);
        // A beta format: on the beta server only.
        let room = create_room(&a, &a_rooms, main, beta, DOUBLE).await.unwrap();
        let code = room["code"].as_str().unwrap().to_owned();
        assert_eq!(Seat::room_manifest(main, &code, None).await.unwrap_err(), tcggym_server::NO_ROOM);
        let pin = Seat::room_manifest(beta, &code, None).await.unwrap();
        assert_eq!((pin.format_id(), pin.pack_version.as_str()), (Some(DOUBLE), "0.1.2-beta.1"));
        // Without beta rules, a clear message; with them, the room opens.
        assert_eq!(join_room(&b, &b_rooms, main, beta, &code).await.unwrap_err(), BETA_ROOM);
        assert!(b_rooms.0.lock().await.active.is_empty());
        let guest = join_room(&c, &c_rooms, main, beta, &code).await.unwrap();
        // The board knows the format from the first position.
        for (s, rooms, id) in [(&a, &a_rooms, room["game_id"].as_u64().unwrap()), (&c, &c_rooms, guest["game_id"].as_u64().unwrap())] {
            let generation = run(s, rooms, Status { id }).await.unwrap()["generation"].as_u64().unwrap();
            run(s, rooms, Ready { id, generation }).await.unwrap();
        }
        let id = room["game_id"].as_u64().unwrap();
        let mut position = Value::Null;
        for _ in 0..50 {
            position = run(&a, &a_rooms, Read { id }).await.unwrap();
            if !position.is_null() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(position["online"]["format"], DOUBLE);

        // A stable format stays on the main server, even with beta rules on: the stable rules play it.
        let room = create_room(&a, &a_rooms, main, beta, "standard-2026-11-27").await.unwrap();
        let code = room["code"].as_str().unwrap().to_owned();
        let pin = Seat::room_manifest(main, &code, None).await.unwrap();
        assert_eq!((pin.format_id(), pin.pack_version.as_str()), (Some("standard-2026-11-27"), "0.1.1"));
        assert_eq!(room["board"]["pack_version"], "0.1.1");
        assert!(join_room(&b, &b_rooms, main, beta, &code).await.is_ok());
        // A player with beta rules joins a stable room with the stable rules too.
        let room = create_room(&a, &a_rooms, main, beta, "standard-2026-11-27").await.unwrap();
        let joined = join_room(&c, &c_rooms, main, beta, room["code"].as_str().unwrap()).await.unwrap();
        assert_eq!(joined["board"]["pack_version"], "0.1.1");
        // An unknown code is unknown on both.
        assert_eq!(join_room(&c, &c_rooms, main, beta, "ABCDEFGHJKLM").await.unwrap_err(), tcggym_server::NO_ROOM);
    }

    #[tokio::test]
    async fn a_beta_server_without_these_beta_rules_says_so() {
        // A beta server that has only the stable rules.
        let server = Server::public_packs().unwrap().loopback_test();
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let beta = socket.local_addr().unwrap().to_string();
        tokio::spawn(server.serve_fixture(socket));
        let temp = tempfile::tempdir().unwrap();
        let mut app = DesktopApp::new(temp.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        crate::game_updates::set_beta(&app.data, true).unwrap();
        app.hub.retain(beta_rules()).unwrap();
        app.hub.install(beta_rules()).unwrap();
        let (state, rooms) = (AppState(std::sync::Mutex::new(app)), Rooms::default());
        let error = create_room(&state, &rooms, "127.0.0.1:9", &beta, DOUBLE).await.unwrap_err();
        assert_eq!(error, BETA_BEHIND);
    }

    #[test]
    fn only_the_hosted_server_has_a_beta_server() {
        assert_eq!(beta_server(tcggym_server::HOSTED_ADDRESS), Some(tcggym_server::BETA_ADDRESS));
        assert_eq!(beta_server("127.0.0.1:8787"), None);
        assert_eq!(beta_server(tcggym_server::BETA_ADDRESS), None);
    }

    #[tokio::test]
    async fn beta_and_stable_rooms_need_the_same_rules_version() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = DesktopApp::new(temp.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        let mut files = tcggym_server::host::one_piece_test_files().unwrap();
        let (_, manifest) = files.iter_mut().find(|(p, _)| p == "manifest.json").unwrap();
        let mut data: Value = serde_json::from_str(manifest).unwrap();
        data["pack_version"] = json!("0.1.2-beta.1");
        *manifest = data.to_string();
        let host = Game::load(&tcggym_server::for_format(&files, Some("standard-2026-11-27")).unwrap()).unwrap();
        let pin = Manifest::new(&host);
        // A copy labelled with the same beta version but different contents, like stable vs beta rules.
        let mut other = files.clone();
        let standard = other.iter().find(|(p, _)| p == "formats/standard-2026-11-27.json").unwrap().1.clone();
        other.push(("formats/preview-2026-11-27.json".into(), standard.replace("standard-2026-11-27", "preview-2026-11-27")));
        app.hub.retain(other).unwrap();
        let state = AppState(std::sync::Mutex::new(app));
        let Err(error) = RoomCatalog::load(&state, "onepiece-ruleset", Some(&pin), None).await else {
            panic!("a different catalog must not join");
        };
        assert!(error.contains("game version 0.1.2-beta.1 (Preview cards beta)") && error.contains("doesn't match"), "{error}");
        state.0.lock().unwrap().hub.retain(files).unwrap();
        assert!(RoomCatalog::load(&state, "onepiece-ruleset", Some(&pin), None).await.is_ok());
    }

    #[tokio::test]
    async fn a_card_version_the_server_lacks_is_named_when_creating_a_room() {
        assert_eq!(missing_cards(tcggym_server::MISMATCH.into(), false, "0.1.1+cards.1.0.0"), tcggym_server::MISMATCH);
        assert_eq!(missing_cards(tcggym_server::MISMATCH.into(), true, "0.1.1"), tcggym_server::MISMATCH);
        // A referee with the rules only, and a desktop with card list 1.0.0.
        let server = Server::from_catalogs([tcggym_server::host::one_piece_test_files().unwrap()]).unwrap().loopback_test();
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap().to_string();
        tokio::spawn(server.serve_fixture(socket));
        let temp = tempfile::tempdir().unwrap();
        let feeds = crate::card_data::tests::Feeds::new();
        feeds.publish("1.0.0", &[]);
        crate::card_data::fetch_channel(temp.path(), None, false, &feeds).await.unwrap();
        let mut app = DesktopApp::new(temp.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        let version = app.app.pack_info("onepiece-ruleset").unwrap().pack_version;
        assert!(version.ends_with("+cards.1.0.0"));
        let red: Value = serde_json::from_str(
            &tcggym_server::host::one_piece_test_files().unwrap().iter().find(|(p, _)| p.ends_with("decks/test-red.json")).unwrap().1,
        )
        .unwrap();
        let cards = red["cards"].as_array().unwrap().iter()
            .map(|e| (if e["id"] == "TC-DON" { "DON".to_owned() } else { e["id"].as_str().unwrap().to_owned() }, e["count"].as_u64().unwrap() as u32))
            .collect();
        let state = AppState(std::sync::Mutex::new(app));
        let rooms = Rooms::default();
        let error = run(&state, &rooms, Enter {
            session_name: None,
            rewind_limit: None,
            reviewed_timer: None,
            address,
            pack: "onepiece-ruleset".into(),
            selection: Some(RoomGame { manifest: None, program_deck: None, requested_program: None, version, format: Some("standard-2026-11-27".into()) }),
            deck: Deck::List { cards },
            code: None,
            rewind: false,
            has_program_seat: false,
        })
        .await
        .unwrap_err();
        assert_eq!(error, "The online server doesn't have card list 1.0.0 yet. Try again later, or play offline.");
    }

    #[tokio::test]
    async fn two_desktops_agree_to_rewind_and_resume_at_a_fresh_revision() {
        let server = Server::public_packs().unwrap().loopback_test();
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap().to_string();
        tokio::spawn(server.serve_fixture(socket));
        let temp = tempfile::tempdir().unwrap();
        let desktop = |name: &str| {
            let mut app = DesktopApp::new(temp.path().join(name));
            app.install(&PackSource::Onepiece).unwrap();
            (AppState(std::sync::Mutex::new(app)), Rooms::default())
        };
        let (a, host) = desktop("a");
        let (b, guest) = desktop("b");
        let enter = |code| Enter {
            session_name: None,
            rewind_limit: Some(2),
            reviewed_timer: None,
            address: address.clone(),
            pack: "onepiece-ruleset".into(),
            selection: Some(RoomGame {
                manifest: None,
                program_deck: None,
                requested_program: None,
                version: "0.1.1".into(),
                format: Some("standard-2026-11-27".into()),
            }),
            deck: Deck::Registered("test-red".into()),
            code,
            rewind: true,
            has_program_seat: false,
        };

        let created = run(&a, &host, enter(None)).await.unwrap();
        let code = created["code"].as_str().unwrap().to_owned();
        let info = run(
            &b,
            &guest,
            PreviewRoom {
                address: address.clone(),
                code: code.clone(),
            },
        )
        .await
        .unwrap();
        assert_eq!(info["rewind"], true);
        let joined = run(&b, &guest, enter(Some(code))).await.unwrap();
        let id = created["game_id"].as_u64().unwrap();
        assert_eq!(joined["game_id"], id);
        let clients = [(&a, &host), (&b, &guest)];
        let setup = run(&a, &host, Status { id }).await.unwrap();
        let generation = setup["generation"].as_u64().unwrap();
        for (app, rooms) in clients {
            run(app, rooms, Ready { id, generation }).await.unwrap();
        }
        for _ in 0..12 {
            let board = run(&a, &host, Read { id }).await.unwrap();
            let actor = board["observation"]["view"]["decision_maker"]
                .as_u64()
                .unwrap() as usize;
            let (app, rooms) = clients[actor];
            let turn = run(app, rooms, Read { id }).await.unwrap();
            let revision = turn["online"]["revision"].as_u64().unwrap();
            let choices: Vec<tcggym_engine::Choice> =
                serde_json::from_value(turn["observation"]["view"]["legal_choices"].clone())
                    .unwrap();
            use tcggym_engine::Choice;
            let choice = choices
                .into_iter()
                .find(|c| {
                    matches!(
                        c,
                        Choice::Seat { seat: 0 }
                            | Choice::Answer { yes: false }
                            | Choice::Attach { .. }
                    )
                })
                .unwrap_or(Choice::EndPhase);
            let played = run(
                app,
                rooms,
                Choose {
                    id,
                    revision,
                    choice,
                },
            )
            .await
            .unwrap();
            if played["online"]["take_back"]["timeline"]
                .as_array()
                .is_none_or(|steps| steps.len() < 7)
            {
                continue;
            }
            let ask = &played["online"]["take_back"];
            let revision = ask["revision"].as_u64().unwrap();
            let target_revision = ask["timeline"][2].as_u64().unwrap();
            let preview = run(
                app,
                rooms,
                Frame {
                    id,
                    step: target_revision,
                },
            )
            .await
            .unwrap();
            assert_eq!(preview["observation"]["view"]["viewer"], actor);
            use tcggym_server::RewindAction;
            run(
                app,
                rooms,
                RewindRoom {
                    id,
                    op: RewindAction::Ask {
                        revision,
                        target_revision,
                    },
                },
            )
            .await
            .unwrap();
            let (peer, other) = clients[1 - actor];
            let status = run(peer, other, Status { id }).await.unwrap();
            let pending = &status["take_back"]["pending"];
            assert_eq!(pending["mine"], false);
            let request = pending["request"].as_str().unwrap().to_owned();
            assert_eq!(status["clock"]["paused"], true);
            let target = pending["target_revision"].as_u64().unwrap();
            let other_preview = run(peer, other, Frame { id, step: target }).await.unwrap();
            assert_eq!(other_preview["observation"]["view"]["viewer"], 1 - actor);
            assert_eq!(
                other_preview["observation"]["view"]["turn"],
                preview["observation"]["view"]["turn"]
            );
            run(
                peer,
                other,
                RewindRoom {
                    id,
                    op: RewindAction::Accept {
                        request,
                        reason: None,
                    },
                },
            )
            .await
            .unwrap();
            let corrected = run(app, rooms, Read { id }).await.unwrap();
            assert!(corrected["online"]["revision"].as_u64().unwrap() > revision);
            assert_eq!(
                corrected["log"].as_array().unwrap().last().unwrap()["text"],
                "Rewind accepted. Returned to the agreed position."
            );
            assert_eq!(corrected["online"]["take_back"]["remaining"], 1);
            assert_eq!(
                corrected["observation"]["view"]["turn"],
                preview["observation"]["view"]["turn"]
            );
            assert_eq!(corrected["online"]["clock"]["paused"], false);
            return;
        }
        panic!("No timeline was available");
    }

    #[tokio::test]
    async fn two_desktops_play_and_read_only_personal_frames() {
        let server = Server::public_packs().unwrap().loopback_test();
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap().to_string();
        tokio::spawn(server.serve_fixture(socket));
        let temp = tempfile::tempdir().unwrap();
        let desktop = |name: &str| {
            let mut app = DesktopApp::new(temp.path().join(name));
            app.install(&PackSource::Onepiece).unwrap();
            (AppState(std::sync::Mutex::new(app)), Rooms::default())
        };
        let (a, host) = desktop("a");
        let (b, guest) = desktop("b");
        let enter = |code| Enter {
            session_name: None,
            rewind_limit: None,
            reviewed_timer: None,
            address: address.clone(),
            pack: "onepiece-ruleset".into(),
            selection: Some(RoomGame {
                manifest: None,
                program_deck: None,
                requested_program: None,
                version: "0.1.1".into(),
                format: Some("standard-2026-11-27".into()),
            }),
            deck: Deck::Registered("test-red".into()),
            code,
            rewind: false,
            has_program_seat: false,
        };
        let mut stale = enter(None);
        if let Enter {
            selection: Some(selection),
            ..
        } = &mut stale
        {
            selection.version = "other".into();
        }
        assert!(
            run(&a, &host, stale)
                .await
                .unwrap_err()
                .contains("version changed")
        );
        let created = run(&a, &host, enter(None)).await.unwrap();
        assert_eq!(created["board"]["pack_version"], "0.1.1");
        assert_eq!(created["board"]["ruleset_version"], "0.1.0");
        let (wrong, wrong_rooms) = desktop("wrong");
        let mut files = tcggym_server::host::one_piece_test_files().unwrap();
        for (path, content) in &mut files {
            if matches!(path.as_str(), "manifest.json" | "ruleset/ruleset.json") {
                let mut data: Value = serde_json::from_str(content).unwrap();
                if path == "manifest.json" {
                    data["pack_version"] = json!("0.2.0");
                    data["ruleset_version"] = json!("0.2.0");
                } else {
                    data["version"] = json!("0.2.0");
                }
                *content = data.to_string();
            }
        }
        let mut mismatched = files.clone();
        let (_, manifest) = mismatched
            .iter_mut()
            .find(|(p, _)| p == "manifest.json")
            .unwrap();
        let mut data: Value = serde_json::from_str(manifest).unwrap();
        data["pack_version"] = json!("0.1.1");
        *manifest = data.to_string();
        wrong.0.lock().unwrap().hub.retain(mismatched).unwrap();
        let error = run(
            &wrong,
            &wrong_rooms,
            enter(Some(created["code"].as_str().unwrap().into())),
        )
        .await
        .unwrap_err();
        assert!(error.contains("game version 0.1.1") && error.contains("standard-2026-11-27"));
        assert!(wrong_rooms.0.lock().await.active.is_empty());
        let id = created["game_id"].as_u64().unwrap();
        assert!(run(&a, &host, Read { id }).await.unwrap().is_null());
        assert_eq!(run(&a, &host, Wait { id }).await.unwrap()["lobby"]["joined"], json!([true, false]));
        let wait = run(&a, &host, Wait { id });
        let join = run(&b, &guest, enter(Some(created["code"].as_str().unwrap().into())));
        let (waited, joined) = tokio::join!(tokio::time::timeout(Duration::from_secs(1), wait), join);
        let joined = joined.unwrap();
        assert_eq!(joined["game_id"], id);
        assert_eq!(waited.unwrap().unwrap()["lobby"]["joined"], json!([true, true]));
        // Switch the library while the room is open. The match and the next
        // deal still use the catalog chosen when the invitation was made.
        a.0.lock().unwrap().hub.install(files).unwrap();
        assert!(run(&a, &host, Frame { id, step: 0 }).await.is_err());
        let clients = [(&a, &host), (&b, &guest)];
        let setup = run(&a, &host, Status { id }).await.unwrap();
        assert_eq!(setup["clock"]["timer"]["preset"], "store");
        let g = setup["generation"].as_u64().unwrap();
        for (app, rooms) in clients {
            run(app, rooms, Ready { id, generation: g }).await.unwrap();
        }
        let first = run(&a, &host, Read { id }).await.unwrap();
        let pushed = tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                let frame = run(&a, &host, Wait { id }).await.unwrap();
                if frame["board"].is_object() { break frame; }
            }
        }).await.unwrap();
        assert_eq!(pushed["board"]["observation"], first["observation"]);
        assert_eq!(pushed["board"]["online"]["revision"], first["online"]["revision"]);
        assert!(pushed["board"].get("post_game_reveal").is_none());
        assert!(first.get("post_game_reveal").is_none());
        let actor = first["observation"]["view"]["decision_maker"]
            .as_u64()
            .unwrap() as usize;
        let (app, rooms) = clients[actor];
        let start = run(app, rooms, Read { id }).await.unwrap();
        let choice =
            serde_json::from_value(start["observation"]["view"]["legal_choices"][0].clone())
                .unwrap();
        run(
            app,
            rooms,
            Choose {
                id,
                revision: 0,
                choice,
            },
        )
        .await
        .unwrap();
        let receipt = run(app, rooms, Concede { id, revision: 1 }).await.unwrap();
        assert!(receipt["post_game_reveal"]["deck"].is_array());
        for (viewer, (app, rooms)) in clients.into_iter().enumerate() {
            let end = run(app, rooms, Read { id }).await.unwrap();
            assert_eq!(end["outcome"]["winner"], 1 - actor);
            assert_eq!(end["status"], "over");
            assert!(end["outcome"].get("seed").is_none());
            assert_eq!(end["final_zones"].as_array().unwrap().len(), 2);
            assert_eq!(end["final_zones"][1-viewer]["deck_list"], end["post_game_reveal"]["deck"]);
            let frame = run(app, rooms, Frame { id, step: 0 }).await.unwrap();
            assert_eq!(frame["observation"]["view"]["viewer"], viewer);
            assert!(frame.get("post_game_reveal").is_none());
            assert!(frame.get("final_zones").is_none());
            let step = end["online"]["revision"].as_u64().unwrap();
            let last = run(app, rooms, Frame { id, step }).await.unwrap();
            let cards = &end["post_game_reveal"];
            assert!(!cards["deck"].as_array().unwrap().is_empty());
            assert!(cards["hand"].is_array() && cards["life"].is_array());
            assert_eq!(last["post_game_reveal"], *cards);
            assert_eq!(frame["log"], json!([]));
            assert!(!end["log"].as_array().unwrap().is_empty());
            assert_eq!(last["log"], end["log"]);
            for value in [created.clone(), end, frame, last] {
                assert!(!value.to_string().contains("\"seed\""));
                assert!(!value.to_string().contains("token"));
            }
        }
        let next = run(&a, &host, Rematch { id }).await.unwrap();
        assert_eq!(
            next["board"]["pack_version"],
            created["board"]["pack_version"]
        );
        assert_eq!(next["board"]["ruleset_version"], "0.1.0");
        assert_eq!(
            a.0.lock()
                .unwrap()
                .hub
                .catalog("onepiece-ruleset")
                .unwrap()
                .ruleset
                .version,
            "0.2.0"
        );
    }
}

#[cfg(all(test, debug_assertions))]
mod recovery_tests;
