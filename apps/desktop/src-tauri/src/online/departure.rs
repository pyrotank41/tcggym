//! Keep the live seat and the latest departure in one account credential.
//! Older departures continue in memory. Network I/O never holds the registry.
use super::*;
use serde::Serialize;
use tcggym_server::{NO_ROOM, SEAT_REPLACED};

pub(super) fn gone(error: &str) -> bool {
    matches!(error, NO_ROOM | SEAT_REPLACED)
}

#[derive(Serialize, Deserialize)]
struct Pending {
    leaving: Departure,
    credential: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    current: Option<String>,
    pending: Option<Pending>,
}

impl Slot {
    async fn read(entry: &Arc<keyring::Entry>) -> Res<Self> {
        let Some(raw) = credential(entry.clone(), |e| match e.get_password() {
            Err(keyring::Error::BadEncoding(_)) => Ok(String::new()),
            result => result,
        }).await? else {
            return Ok(Self::default());
        };
        // 0.3.11 stored the live credential directly.
        Ok(serde_json::from_str(&raw).unwrap_or(Self { current: Some(raw), pending: None }))
    }

    fn mark(&mut self, leaving: Departure) {
        self.pending = self.current.take().map(|credential| Pending { credential, leaving });
    }

    async fn write(&self, entry: &Arc<keyring::Entry>) -> Res<()> {
        let raw = if self.pending.is_none() {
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

impl StoredSeat {
    pub(super) async fn mark(&self, leaving: Departure) -> Res<()> {
        let mut slot = Slot::read(&self.entry).await?;
        if slot.current.as_ref() == Some(&self.value) {
            slot.mark(leaving);
            slot.write(&self.entry).await?;
        }
        Ok(())
    }

    async fn clear(&self) -> Res<()> {
        let mut slot = Slot::read(&self.entry).await?;
        if slot.pending.as_ref().is_some_and(|p| p.credential == self.value) {
            slot.pending = None;
        } else if slot.current.as_ref() == Some(&self.value) {
            slot.current = None;
        } else {
            return Ok(());
        }
        slot.write(&self.entry).await
    }
}

pub(super) struct Job {
    saved: Option<StoredSeat>,
    seat: Arc<Seat>,
    leaving: Departure,
    running: tokio::sync::Mutex<Progress>,
}

#[derive(Default)]
struct Progress {
    delivered: bool,
    store_retry: Option<Instant>,
}

impl Progress {
    fn store_failed(&mut self) {
        self.store_retry = Some(Instant::now() + Duration::from_secs(60));
    }
}

impl Job {
    fn new(saved: Option<StoredSeat>, seat: Arc<Seat>, leaving: Departure) -> Self {
        Self { saved, seat, leaving, running: Default::default() }
    }

    #[cfg(test)]
    pub(super) async fn retry_store_now(&self) {
        self.running.lock().await.store_retry = Some(Instant::now());
    }

    fn owner(&self) -> Option<&str> {
        self.saved.as_ref().map(|s| s.owner.as_str())
    }

    fn matches(&self, owner: &str, value: &str) -> bool {
        self.saved.as_ref().is_some_and(|s| s.owner == owner && s.value == value)
    }

    async fn run(self: &Arc<Self>, rooms: &Rooms, access: Option<&str>) -> Res<()> {
        let mut progress = self.running.lock().await;
        {
            let registry = rooms.0.lock().await;
            if !registry.jobs.iter().any(|j| Arc::ptr_eq(j, self)) { return Ok(()); }
            if !progress.delivered && progress.store_retry.is_some_and(|at| Instant::now() >= at)
                && let Some(saved) = &self.saved {
                progress.store_retry = None;
                if saved.mark(self.leaving).await.is_err() { progress.store_failed(); }
            }
        }
        if !progress.delivered {
            let main = endpoint();
            let beta = beta_server(main).unwrap_or(main);
            let limit = if self.seat.on_beta() || access.is_some() { 40 } else { 15 };
            tokio::time::timeout(Duration::from_secs(limit), self.leaving.deliver(&self.seat, access, main, beta))
                .await.map_err(|_| tcggym_server::TROUBLE)??;
            progress.delivered = true;
        }
        if progress.store_retry.is_some_and(|at| Instant::now() < at) { return Ok(()); }
        let mut registry = rooms.0.lock().await;
        if let Some(saved) = &self.saved && saved.clear().await.is_err() {
            progress.store_failed();
            return Ok(());
        }
        registry.jobs.retain(|j| !Arc::ptr_eq(j, self));
        Ok(())
    }
}

pub(super) async fn pending(rooms: &Rooms, owner: &str) -> bool {
    rooms.0.lock().await.jobs.iter().any(|j|
        j.owner() == Some(owner) && !j.running.try_lock().is_ok_and(|p| p.delivered))
}

pub(super) async fn queue(rooms: &Rooms, id: u64, leaving: Departure) -> Res<Value> {
    let mut registry = rooms.0.lock().await;
    let mut job = if let Some((current, saved)) = &registry.live {
        // Only the immediate predecessor can leave a newly installed successor.
        let leaving = if *current == id { leaving }
            else if registry.previous == Some(id) { Departure::Lobby }
            else { return Ok(Value::Null) };
        let current = *current;
        let seat = registry.active.get(&current).ok_or("Room closed.")?.0.clone();
        let job = Job::new(saved.clone(), seat, leaving);
        registry.live = None;
        registry.previous = None;
        registry.active.remove(&current);
        registry.active.remove(&id);
        job
    } else if let Some((_, saved, seat)) = registry.unavailable.take_if(|(key, ..)| *key == id) {
        Job::new(Some(saved), seat, Departure::Lobby)
    } else {
        return Ok(Value::Null);
    };
    if let Some(saved) = &job.saved && saved.mark(job.leaving).await.is_err() {
        job.running.get_mut().store_failed();
    }
    let job = Arc::new(job);
    registry.jobs.push(job.clone());
    let rooms = rooms.clone();
    tokio::spawn(async move { let _ = job.run(&rooms, None).await; });
    Ok(Value::Null)
}

pub(super) async fn load(
    rooms: &Rooms,
    entry: Arc<keyring::Entry>,
    owner: &str,
    decode: impl Fn(&str) -> Res<Arc<Seat>>,
) -> Res<Option<String>> {
    let mut registry = rooms.0.lock().await;
    let mut slot = Slot::read(&entry).await?;
    if let Some(p) = &slot.pending && !registry.jobs.iter().any(|j| j.matches(owner, &p.credential)) {
        if let Ok(seat) = decode(&p.credential) {
            let saved = StoredSeat { entry: entry.clone(), value: p.credential.clone(), owner: owner.into() };
            registry.jobs.push(Arc::new(Job::new(Some(saved), seat, p.leaving)));
        } else {
            slot.pending = None;
            slot.write(&entry).await?;
        }
    }
    if let Some(value) = &slot.current && let Some(job) = registry.jobs.iter().find(|j| j.matches(owner, value)) {
        // The store was locked when the player left. Never restore this seat.
        slot.mark(job.leaving);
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
        if error == tcggym_server::NEEDS_ACCOUNT && let Some(owner) = job.owner()
            && accounts.room_owner().await.as_deref() == Some(owner)
            && let Ok(Some((access, Some(signed_in)))) = accounts.room_session().await
            && signed_in == owner {
            let _ = job.run(rooms, Some(&access)).await;
        }
    }
    if rooms.0.lock().await.jobs.is_empty() { Ok(()) } else { Err(tcggym_server::TROUBLE.into()) }
}

pub(super) async fn before_admission(rooms: &Rooms, owner: &str, access: Option<&str>) {
    let mut tasks = tokio::task::JoinSet::new();
    for job in rooms.0.lock().await.jobs.iter().filter(|j| j.owner() == Some(owner)) {
        let (rooms, job, access) = (rooms.clone(), job.clone(), access.map(str::to_owned));
        tasks.spawn(async move { job.run(&rooms, access.as_deref()).await });
    }
    let _ = tokio::time::timeout(Duration::from_millis(1800), async {
        while tasks.join_next().await.is_some() {}
    }).await;
    tasks.detach_all();
}
