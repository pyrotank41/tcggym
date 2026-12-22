//! A release owns only the games it admitted. Fly replays the original
//! request, including its authorization, for the destination to verify.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone)]
pub(super) struct Release {
    pub slot: i32,
    pub machine: String,
    pub helper: bool,
    pub share: usize,
    pub sleep: Duration,
    empty_since: Arc<Mutex<Option<Instant>>>,
    owners: Arc<Mutex<HashMap<String, (Instant, String)>>>,
    // When the whole fleet last refused someone, and their place in line.
    pub(super) full: Arc<Mutex<Option<(Instant, usize)>>>,
    // People sent to a helper. Their next answer is about their own ticket or
    // lobby there, never about the fleet.
    pub(super) sent: Arc<Mutex<HashMap<String, Instant>>>,
    pub retired: Arc<AtomicBool>,
}
impl Server {
    pub fn with_release(mut self, slot: i32, machine: String) -> std::io::Result<Self> {
        if !(1..=100_000_000).contains(&slot) || !valid_machine(&machine) || self.store.is_some() {
            return Err(std::io::Error::other("Invalid deployment identity"));
        }
        self.release = Some(Release {
            slot,
            machine,
            helper: false,
            share: setting("TCGGYM_FRONT_ROOMS", usize::MAX)?,
            sleep: Duration::from_secs(setting("TCGGYM_HELPER_IDLE_SECONDS", 600)? as u64),
            empty_since: Default::default(),
            owners: Default::default(),
            full: Default::default(),
            sent: Default::default(),
            retired: Default::default(),
        });
        Ok(self)
    }

    pub(super) async fn destination(&self, body: &[u8], replayed: bool) -> Result<Option<String>> {
        let Some(release) = &self.release else {
            return Ok(None);
        };
        let store = self.store.as_ref().ok_or(FULL)?;
        // Inspect only the envelope. Older ingress versions need not know
        // the new admission protocol, deck format or choice variants.
        #[derive(Deserialize)]
        struct Envelope {
            action: Option<String>,
            code: Option<String>,
            key: Option<Seat>,
        }
        #[derive(Deserialize)]
        struct Seat {
            code: String,
        }
        let req: Envelope = serde_json::from_slice(body).map_err(|_| Status::BAD_REQUEST)?;
        // Only ordinary seat requests use the cache. A rematch and a
        // between-game proposal always start at the current front door.
        let session_read = req.action.as_deref() == Some("session_read");
        let cacheable = !session_read && (req.key.is_some() || req.action.is_none());
        let code = match req.action.as_deref() {
            Some("rematch" | "session_act" | "session_claim" | "post_game_record") => None,
            _ => req.key.map(|k| k.code).or(req.code),
        };
        if !session_read && let Some(id) = &code {
            if self.rooms.lock().await.get(id).is_some_and(|r| !r.ended()) {
                return Ok(None);
            }
            // A stale hit after completion may cost a hop. Always ask the
            // database on that hop, even if this was once our own game.
            if cacheable
                && !replayed
                && let Some((at, owner)) = release.owners.lock().map_err(|_| FULL)?.get(id)
                && at.elapsed() < Duration::from_secs(30)
            {
                return Ok(Some(owner.clone()));
            }
        }
        // A lobby session read proves receipt of the key too. Keep all
        // other session presence and proposals at the front.
        let query = if session_read {
            "select * from game.route((select match_id from session_hub.sessions where match_id=$1 and phase='waiting'))"
        } else {
            "select * from game.route($1)"
        };
        let row = store
            .db
            .query_one(&store.records.sql(query), &[&code])
            .await
            .map_err(|_| FULL)?;
        let machine = row
            .get::<_, Option<String>>(0)
            .filter(|s| valid_machine(s))
            .ok_or(FULL)?;
        if machine == release.machine {
            return Ok(None);
        }
        if cacheable
            && row.get::<_, bool>(1)
            && let Some(id) = code
        {
            let mut owners = release.owners.lock().map_err(|_| FULL)?;
            if owners.len() >= 4096 {
                owners.clear();
            }
            owners.insert(id, (Instant::now(), machine.clone()));
        }
        Ok(Some(machine))
    }

    /// Helpers wake and sleep all day. That is only news with games aboard.
    pub async fn woke_empty(&self) -> bool {
        self.release.as_ref().is_some_and(|r| r.helper) && self.rooms.lock().await.is_empty()
    }

    pub(super) async fn pulse(&self) -> Result<bool> {
        let Some(release) = &self.release else {
            return Ok(false);
        };
        let store = self.store.as_ref().ok_or(FULL)?;
        // The same lock covers admission through publication. A late create
        // can never slip between the empty check and dropping readiness.
        let mut rooms = self.rooms.lock().await;
        // A successful join elsewhere can close an unused invitation here.
        // The write guard already rejects changes to an abandoned row.
        let pending: Vec<_> = rooms
            .iter()
            .filter(|(_, r)| r.meta.pending[0].is_some() && r.meta.invite.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        if !pending.is_empty() {
            let sql = store
                .records
                .sql("select id from game.matches where id=any($1) and abandoned_at is not null");
            drop(rooms);
            let abandoned = store.db.query(&sql, &[&pending]).await.map_err(|_| FULL)?;
            rooms = self.rooms.lock().await;
            for row in abandoned {
                rooms.remove(row.get::<_, &str>(0));
            }
        }
        let n = rooms.values().filter(|r| !r.ended()).count();
        let idle = if release.helper && n == 0 {
            release
                .empty_since
                .lock()
                .map_err(|_| FULL)?
                .get_or_insert_with(Instant::now)
                .elapsed()
                >= release.sleep
        } else {
            *release.empty_since.lock().map_err(|_| FULL)? = None;
            false
        };
        let ready = self.vacancies(n) > 0;
        // Only an empty owner can go to sleep. Keep admission serialized
        // with that decision, but let live games run during a normal report.
        let empty = (n == 0).then_some(rooms);
        let sql = store.records.sql(
            "select game.report($1,$2,$3), array(select machine from game.deployments
             where machine is not null and phase in ('active','helper','draining') and not discarded)",
        );
        let n = n as i32;
        let args: [&(dyn tokio_postgres::types::ToSql + Sync); 3] = [&n, &ready, &idle];
        let mut report = store.db.query_one(&sql, &args).await;
        // The session holds the writer lock. While it is open, one lost lock
        // race or timeout is no reason to restart every game here.
        if report.is_err() && !store.db.is_closed() {
            report = store.db.query_one(&sql, &args).await;
        }
        let report = report.map_err(|_| FULL)?;
        let phase: &str = report.get(0);
        // Drop obsolete destinations on the normal pulse. Draining owners
        // keep their games across promotion and rollback.
        let active: Vec<&str> = report.get(1);
        release
            .owners
            .lock()
            .map_err(|_| FULL)?
            .retain(|_, (at, owner)| {
                at.elapsed() < Duration::from_secs(30) && active.contains(&owner.as_str())
            });
        if matches!(phase, "retired" | "sleep") {
            release.retired.store(true, Ordering::Release);
            return Ok(true);
        }
        drop(empty);
        if phase == "draining" {
            self.close_stalled().await?;
        }
        Ok(false)
    }

    async fn close_stalled(&self) -> Result<()> {
        let store = self.store.as_ref().ok_or(FULL)?;
        let candidates = store
            .db
            .query(
                &store.records.sql(
                    "select m.id,m.revision from game.matches m join game.deployments d using(slot)
              where m.slot=game.writer_slot() and d.phase='draining'
                and m.started_at is not null and m.finished_at is null and m.abandoned_at is null
                and greatest(d.draining_since,m.started_at,
                    (select max(created_at) from game.commands where match_id=m.id))
                    <= statement_timestamp()-interval '24 hours'",
                ),
                &[],
            )
            .await
            .map_err(|_| FULL)?;
        for row in candidates {
            let id: &str = row.get(0);
            let mut rooms = self.rooms.lock().await;
            let Some(room) = rooms.get_mut(id) else {
                continue;
            };
            let Ok(_turn) = room.turn.clone().try_lock_owned() else {
                continue;
            };
            if room.ended()
                || room.state.is_none()
                || room.meta.private_revision != row.get::<_, i32>(1) as u64
            {
                continue;
            }
            let mut next = room.clone();
            let now = self.now();
            next.advance(now)?;
            if !next.ended() {
                next.cancel_request();
                next.meta.timeout = Some(Timeout {
                    winner: None,
                    reason: "time ran out".into(),
                    cutoff: "No moves for 24 hours during a server update".into(),
                    comparison: "No result".into(),
                });
                next.meta.changed = now;
                next.meta.private_revision += 1;
                next.record(None);
            }
            // A rollback can win even after the scan. The SQL trigger checks
            // the deadline again while locking the same row as promotion.
            let prior = room.clone();
            drop(rooms);
            if let Err(e) = store.commit(id, Some(&prior), &next, now).await {
                if e.downcast_ref::<tokio_postgres::Error>()
                    .and_then(|e| e.code())
                    == Some(&tokio_postgres::error::SqlState::T_R_SERIALIZATION_FAILURE)
                {
                    continue;
                }
                return Err(FULL);
            }
            let mut rooms = self.rooms.lock().await;
            let room = rooms.get_mut(id).ok_or(FULL)?;
            *room = next;
            room.updates.send_replace(());
        }
        Ok(())
    }
}
fn valid_machine(id: &str) -> bool {
    id.len() == 14 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn setting(key: &str, default: usize) -> std::io::Result<usize> {
    std::env::var(key).map_or(Ok(default), |s| {
        s.parse()
            .map_err(|_| std::io::Error::other(format!("Invalid {key}")))
    })
}

/// One HTTP request. Only a single-use, account-bound reservation can
/// authorize an overflow admission. Neither routing header is a credential.
#[derive(Default)]
pub(super) struct Delivery {
    pub replay: Option<String>,
    pub finished: bool,
    pub reserved: Option<String>,
}

pub(super) fn field<'a>(headers: &'a hyper::HeaderMap, name: &str, key: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()?.split(';').find_map(|s| {
        let (k, v) = s.trim().split_once('=')?;
        (k == key).then_some(v.trim_matches('"'))
    })
}

pub(super) fn forward(headers: &hyper::HeaderMap, machine: String) -> Result<String> {
    if headers.contains_key("fly-replay-failed")
        || field(headers, "fly-replay-src", "state") == Some("last")
    {
        return Err(FULL);
    }
    let state = if headers.contains_key("fly-replay-src") {
        ";state=last"
    } else {
        ""
    };
    Ok(format!("instance={machine}{state}"))
}

// Fly may deliver this even after the client or fallback gives up.
fn wake(machine: &str, ticket: &str) -> String {
    format!("instance={machine};state=room-{ticket};timeout=3s;fallback=force_self")
}

impl Server {
    pub(super) fn vacancies(&self, n: usize) -> usize {
        if self.strained.load(Ordering::Relaxed)
            || self.hosted && capacity::pressure()
            || self
                .release
                .as_ref()
                .is_some_and(|r| r.retired.load(Ordering::Acquire))
        {
            0
        } else {
            self.max_rooms.saturating_sub(n)
        }
    }

    pub(super) async fn ticket(
        &self,
        key: &str,
        account: Option<&str>,
        room: Option<&str>,
    ) -> Result<()> {
        let store = self.store.as_ref().ok_or(FULL)?;
        let ok: bool = store
            .db
            .query_one(
                &store.records.sql("select game.ticket($1,$2,$3)"),
                &[&key, &account, &room],
            )
            .await
            .map_err(|_| FULL)?
            .get(0);
        ok.then_some(()).ok_or(Status::TOO_EARLY)
    }

    // The first valid use of a key closes the retry window durably.
    pub(super) async fn confirm(&self, id: &str, room: &mut Room, seat: usize) -> Result<()> {
        if room.meta.pending[seat].is_some() {
            let mut next = room.clone();
            next.meta.pending[seat] = None;
            self.persist(id, Some(room), &next, self.now()).await?;
            *room = next;
        }
        Ok(())
    }

    // The released client has no request ID. Only an unused seat belonging
    // to this verified account can be recovered. Store no plaintext keys.
    pub(super) async fn recover_create(
        &self,
        rooms: &mut HashMap<String, Room>,
        account: &str,
        request: [u8; 32],
    ) -> Result<Option<Vec<u8>>> {
        let Some((id, room)) = rooms.iter_mut().find(|(id, r)| {
            r.state.is_none()
                && r.meta.invite.as_ref() == Some(*id)
                && r.meta.members[1].is_none()
                && r.meta.pending[0].is_some()
                && r.meta.members[0].as_ref().and_then(|m| m.owner.as_deref()) == Some(account)
        }) else {
            return Ok(None);
        };
        let _turn = room
            .turn
            .clone()
            .try_lock_owned()
            .map_err(|_| Status::TOO_EARLY)?;
        if room.meta.pending[0] == Some(request) && !room.expired(self.now()) {
            match self.reissue(id, room, 0, account).await {
                Err(Status::NOT_FOUND) => {
                    let id = id.clone();
                    rooms.remove(&id);
                    return Ok(None);
                }
                result => return result.map(Some),
            }
        }
        // A changed deck or setup replaces the unclaimed invitation. Release
        // its session claim before admitting the replacement.
        let id = id.clone();
        self.store
            .as_ref()
            .ok_or(FULL)?
            .checkpoint(&[], std::slice::from_ref(&id), self.now())
            .await
            .map_err(|_| FULL)?;
        rooms.remove(&id);
        Ok(None)
    }

    pub(super) async fn reissue(
        &self,
        id: &str,
        room: &mut Room,
        seat: usize,
        account: &str,
    ) -> Result<Vec<u8>> {
        let mut next = room.clone();
        let member = next.meta.members[seat].as_mut().ok_or(Status::CONFLICT)?;
        if member.owner.as_deref() != Some(account)
            || next.meta.pending[seat].is_none()
            || next.state.is_some()
            || next.expired(self.now())
        {
            return Err(Status::CONFLICT);
        }
        let token = token()?;
        next.meta.members[seat].as_mut().unwrap().digest = digest(&token);
        self.persist(id, Some(room), &next, self.now()).await?;
        *room = next;
        json(&Admission {
            key: Key {
                code: id.to_owned(),
                token,
            },
            seat,
        })
    }

    /// Called under the rooms lock, only for a new room. A rematch's
    /// second player must find the same helper even if space opened here.
    pub(super) async fn place(
        &self,
        rooms: &HashMap<String, Room>,
        person: Option<&str>,
        program: bool,
        pair: Option<&str>,
        creating: bool,
        delivery: &mut Delivery,
    ) -> Result<()> {
        let now = self.now();
        let n = rooms
            .values()
            .filter(|r| !r.ended() && !r.expired(now))
            .count();
        let free = self.vacancies(n);
        let Some(release) = &self.release else {
            if self.hosted || self.sessions {
                return self.line.lock().map_err(|_| FULL)?.offer(
                    person.ok_or(Status::UNAUTHORIZED)?,
                    now,
                    free,
                );
            }
            return (free > 0).then_some(()).ok_or(FULL);
        };
        if release.helper {
            if delivery.reserved.is_none() || free == 0 || program {
                return Err(Status::TOO_EARLY);
            }
            // A short game can start and finish between two pulses.
            *release.empty_since.lock().map_err(|_| FULL)? = None;
            return Ok(());
        }
        let Some(person) = person else {
            return (free > 0 && !self.hosted).then_some(()).ok_or(FULL);
        };
        let local = if program {
            free
        } else {
            free.min(release.share.saturating_sub(n))
        };
        let ahead = self.line.lock().map_err(|_| FULL)?.ahead(person, now);
        // Everyone waiting keeps asking, and the database answer holds up
        // every room here. One refusal answers the line for a second. A known
        // pairing may already have its place elsewhere.
        let line = !program
            && pair.is_none()
            && local <= ahead
            && !release
                .sent
                .lock()
                .map_err(|_| FULL)?
                .get(person)
                .is_some_and(|at| at.elapsed().as_millis() < u128::from(LOBBY_IDLE_MS));
        let refused = *release.full.lock().map_err(|_| FULL)?;
        if line && refused.is_some_and(|(at, spot)| at.elapsed().as_secs() < 1 && spot <= ahead) {
            return self.line.lock().map_err(|_| FULL)?.offer(person, now, 0);
        }
        let cap = if program { 0 } else { self.max_rooms as i32 };
        let key = token()?;
        let store = self.store.as_ref().ok_or(FULL)?;
        let target: Option<String> = store
            .db
            .query_one(
                &store
                    .records
                    .sql("select game.reserve($1,$2,$3,$4,$5,$6,$7)"),
                &[
                    &key,
                    &person,
                    &pair,
                    &cap,
                    &(local as i32),
                    &(ahead as i32),
                    &creating,
                ],
            )
            .await
            .map_err(|_| FULL)?
            .get(0);
        if line {
            *release.full.lock().map_err(|_| FULL)? =
                target.is_none().then(|| (Instant::now(), ahead));
        }
        // reserve counted all vacancies under lock. A successful reservation
        // (including an existing pairing) removes this person from the line.
        self.line.lock().map_err(|_| FULL)?.offer(
            person,
            now,
            if target.is_some() { usize::MAX } else { 0 },
        )?;
        if target.as_deref() == Some("local") {
            return Ok(());
        }
        let machine = target.filter(|s| valid_machine(s)).ok_or(FULL)?;
        let mut sent = release.sent.lock().map_err(|_| FULL)?;
        sent.retain(|_, at| at.elapsed().as_millis() < u128::from(LOBBY_IDLE_MS));
        sent.insert(person.to_owned(), Instant::now());
        delivery.replay = Some(wake(&machine, &key));
        Err(Status::TEMPORARY_REDIRECT)
    }
}
