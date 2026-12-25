//! The live seat and its account's pending departures change in one credential
//! write. Requests run outside the registry lock, even during admission.
use super::*;
use serde::Serialize;
use tcggym_server::{NO_ROOM, SEAT_REPLACED};

// Even repeated admissions while another server is unreachable must fit
// in a small credential. Report overflow to the player instead of hiding it.
const MAX_PENDING: usize = 4;

pub(super) fn gone(error: &str) -> bool {
    matches!(error, NO_ROOM | SEAT_REPLACED)
}

#[derive(Serialize, Deserialize)]
struct Pending {
    leaving: Departure,
    credential: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Slot {
    current: Option<String>,
    pending: Vec<Pending>,
}

impl Slot {
    async fn read(entry: &Arc<keyring::Entry>) -> Res<Self> {
        let Some(raw) = credential(entry.clone(), |e| match e.get_password() {
            Err(keyring::Error::BadEncoding(_)) => Ok(String::new()),
            result => result,
        }).await? else {
            return Ok(Self::default());
        };
        // Also read the original single departure and plain live credential.
        if let Ok(marker) = serde_json::from_str::<Pending>(&raw) {
            return Ok(Self { current: None, pending: vec![marker] });
        }
        Ok(serde_json::from_str(&raw).unwrap_or_else(|_| Self {
            current: Some(raw),
            pending: Vec::new(),
        }))
    }

    fn mark(&mut self, value: &str, leaving: Departure) -> bool {
        self.current = None;
        let overflow = self.pending.len() >= MAX_PENDING;
        if overflow {
            self.pending.drain(..=self.pending.len() - MAX_PENDING);
        }
        self.pending.push(Pending { leaving, credential: value.into() });
        overflow
    }

    async fn write(&self, entry: &Arc<keyring::Entry>) -> Res<()> {
        let raw = if self.pending.is_empty() {
            let Some(current) = &self.current else {
                credential(entry.clone(), keyring::Entry::delete_credential).await?;
                return Ok(());
            };
            current.clone()
        } else {
            serde_json::to_string(self).map_err(|_| STORE)?
        };
        credential(entry.clone(), move |e| e.set_password(&raw)).await?.ok_or(STORE)?;
        Ok(())
    }
}

pub(super) async fn save(entry: &Arc<keyring::Entry>, value: &str) -> Res<()> {
    let mut slot = Slot::read(entry).await?;
    slot.current = Some(value.into());
    slot.write(entry).await
}

pub(super) async fn forget_if_current(entry: Arc<keyring::Entry>, saved: &str) -> Res<()> {
    let mut slot = Slot::read(&entry).await?;
    if slot.current.as_deref() == Some(saved) {
        slot.current = None;
        slot.write(&entry).await?;
    }
    Ok(())
}

pub(super) struct Job {
    saved: StoredSeat,
    seat: Arc<Seat>,
    leaving: Departure,
    running: tokio::sync::Mutex<()>,
}

impl Job {
    fn new(saved: StoredSeat, seat: Arc<Seat>, leaving: Departure) -> Arc<Self> {
        Arc::new(Self { saved, seat, leaving, running: Default::default() })
    }

    fn matches(&self, owner: &str, value: &str) -> bool {
        self.saved.owner == owner && self.saved.value == value
    }

    async fn run(&self, rooms: &Rooms, access: Option<&str>) -> Res<()> {
        let _guard = self.running.lock().await;
        if !rooms.0.lock().await.jobs.iter().any(|j| std::ptr::eq(j.as_ref(), self)) {
            return Ok(());
        }
        deliver(&self.seat, self.leaving, access).await?;
        let mut registry = rooms.0.lock().await;
        let mut slot = Slot::read(&self.saved.entry).await?;
        // A locked store may still contain the old live credential. Never
        // remove a seat admitted while this request was on the network.
        if slot.current.as_ref() == Some(&self.saved.value) {
            slot.current = None;
        }
        slot.pending.retain(|p| p.credential != self.saved.value);
        slot.write(&self.saved.entry).await?;
        registry.jobs.retain(|j| !std::ptr::eq(j.as_ref(), self));
        Ok(())
    }
}

async fn deliver(seat: &Seat, leaving: Departure, access: Option<&str>) -> Res<()> {
    let main = endpoint();
    let beta = beta_server(main).unwrap_or(main);
    // A claim can cross to a sleeping beta server even from a main game.
    let limit = if seat.on_beta() || access.is_some() { 40 } else { 15 };
    tokio::time::timeout(Duration::from_secs(limit), leaving.deliver(seat, access, main, beta))
        .await.map_err(|_| tcggym_server::TROUBLE)?
}

pub(super) async fn queue(rooms: &Rooms, id: u64, leaving: Departure) -> Res<Value> {
    let mut registry = rooms.0.lock().await;
    let Some((current, saved)) = &registry.live else { return Ok(Value::Null) };
    // SessionNext or EditSession may have installed its reply before the
    // webview saw it. Only the immediate predecessor can leave that seat.
    let leaving = if *current == id {
        leaving
    } else if registry.previous == Some(id) {
        Departure::Lobby
    } else {
        return Ok(Value::Null);
    };
    let current = *current;
    let seat = registry.active.get(&current).ok_or("Room closed.")?.0.clone();
    let mut overflow = false;
    if let Some(saved) = saved {
        let job = Job::new(saved.clone(), seat, leaving);
        if let Ok(mut slot) = Slot::read(&saved.entry).await {
            if slot.current.as_ref() != Some(&saved.value) { return Err(STORE.into()); }
            overflow = slot.mark(&saved.value, leaving);
            // A locked credential store must not undo an explicit departure.
            let _ = slot.write(&saved.entry).await;
        }
        if registry.jobs.iter().filter(|j| j.saved.owner == job.saved.owner).count() >= MAX_PENDING
            && let Some(i) = registry.jobs.iter().position(|j| j.saved.owner == job.saved.owner) {
            registry.jobs.remove(i);
            overflow = true;
        }
        registry.jobs.push(job.clone());
        let rooms = rooms.clone();
        tokio::spawn(async move { let _ = job.run(&rooms, None).await; });
    } else {
        // Development loopback seats have no relaunch credential.
        tokio::spawn(async move {
            while deliver(&seat, leaving, None).await.is_err() {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }
    registry.live = None;
    registry.previous = None;
    registry.active.remove(&current);
    registry.active.remove(&id);
    Ok(if overflow { json!({"overflow":true}) } else { Value::Null })
}

// Recover markers at sign-in. An unreadable entry must never prevent admission.
pub(super) async fn load(
    rooms: &Rooms,
    entry: Arc<keyring::Entry>,
    owner: &str,
    decode: impl Fn(&str) -> Res<Arc<Seat>>,
) -> Res<Option<String>> {
    let mut registry = rooms.0.lock().await;
    let mut slot = Slot::read(&entry).await?;
    let count = slot.pending.len();
    slot.pending.retain(|p| {
        if registry.jobs.iter().any(|j| j.matches(owner, &p.credential)) { return true; }
        let Ok(seat) = decode(&p.credential) else { return false };
        let saved = StoredSeat { entry: entry.clone(), value: p.credential.clone(), owner: owner.into() };
        registry.jobs.push(Job::new(saved, seat, p.leaving));
        true
    });
    if let Some(value) = slot.current.as_ref()
        && let Some(job) = registry.jobs.iter().find(|j| j.matches(owner, value)) {
        // The store was locked when the player left. Never restore this seat.
        slot.mark(&job.saved.value, job.leaving);
        slot.write(&entry).await?;
    } else if slot.pending.len() != count {
        slot.write(&entry).await?;
    }
    Ok(slot.current)
}

pub(super) async fn flush(rooms: &Rooms, accounts: &crate::accounts::Accounts) -> Res<()> {
    let jobs = rooms.0.lock().await.jobs.clone();
    let mut tasks = tokio::task::JoinSet::new();
    for job in jobs {
        let rooms = rooms.clone();
        tasks.spawn(async move {
            let result = job.run(&rooms, None).await;
            (job, result)
        });
    }
    while let Some(result) = tasks.join_next().await {
        let Ok((job, Err(error))) = result else { continue };
        if error == tcggym_server::NEEDS_ACCOUNT && accounts.room_owner().await.as_ref() == Some(&job.saved.owner)
            && let Ok(Some((access, Some(owner)))) = accounts.room_session().await
            && owner == job.saved.owner {
            let _ = job.run(rooms, Some(&access)).await;
        }
    }
    if rooms.0.lock().await.jobs.is_empty() { Ok(()) } else { Err(tcggym_server::TROUBLE.into()) }
}

pub(super) async fn before_admission(rooms: &Rooms, owner: &str, access: Option<&str>) {
    let mut tasks = tokio::task::JoinSet::new();
    for job in rooms.0.lock().await.jobs.iter().filter(|j| j.saved.owner == owner) {
        let (rooms, job, access) = (rooms.clone(), job.clone(), access.map(str::to_owned));
        tasks.spawn(async move { job.run(&rooms, access.as_deref()).await });
    }
    let _ = tokio::time::timeout(Duration::from_millis(1800), async {
        while tasks.join_next().await.is_some() {}
    }).await;
    tasks.detach_all();
}
