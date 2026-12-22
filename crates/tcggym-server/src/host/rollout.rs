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
        let cacheable = req.key.is_some() || req.action.is_none();
        let code = match req.action.as_deref() {
            Some(
                "rematch" | "session_act" | "session_claim" | "session_read" | "post_game_record",
            ) => None,
            _ => req.key.map(|k| k.code).or(req.code),
        };
        if let Some(id) = &code {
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
        let row = store
            .db
            .query_one(&store.records.sql("select * from game.route($1)"), &[&code])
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

    pub(super) async fn pulse(&self) -> Result<bool> {
        let Some(release) = &self.release else {
            return Ok(false);
        };
        let store = self.store.as_ref().ok_or(FULL)?;
        // The same lock covers admission through publication. A late create
        // can never slip between the empty check and dropping readiness.
        let rooms = self.rooms.lock().await;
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
        let phase: String = store
            .db
            .query_one(
                &store.records.sql("select game.report($1,$2,$3)"),
                &[&(n as i32), &ready, &idle],
            )
            .await
            .map_err(|_| FULL)?
            .get(0);
        if matches!(phase.as_str(), "retired" | "sleep") {
            release.retired.store(true, Ordering::Release);
            return Ok(true);
        }
        drop(rooms);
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
            if let Err(e) = store.commit(id, Some(room), &next, now).await {
                if e.downcast_ref::<tokio_postgres::Error>()
                    .and_then(|e| e.code())
                    == Some(&tokio_postgres::error::SqlState::T_R_SERIALIZATION_FAILURE)
                {
                    continue;
                }
                return Err(FULL);
            }
            *room = next;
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

// Fly starts the target on demand. Return to the dispatcher if it fails,
// within the released client's five-second request deadline.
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

    pub(super) async fn ticket(&self, key: &str, account: &str, room: Option<&str>) -> Result<()> {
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

    /// Called under the rooms lock, only for a new room. A rematch's
    /// second player must find the same helper even if space opened here.
    pub(super) async fn place(
        &self,
        rooms: &HashMap<String, Room>,
        person: Option<&str>,
        program: bool,
        pair: Option<&str>,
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
        let local = free.min(release.share.saturating_sub(n));
        if program || (local > 0 && pair.is_none()) {
            return self.line.lock().map_err(|_| FULL)?.offer(
                person,
                now,
                if program { free } else { local },
            );
        }
        // Never reserve ahead of the waiting line. A zero cap still
        // finds a partner's existing rematch, which needs no new room.
        let next = self.line.lock().map_err(|_| FULL)?.next(person, now);
        let cap = if next { self.max_rooms as i32 } else { 0 };
        let key = token()?;
        let store = self.store.as_ref().ok_or(FULL)?;
        let target: Option<String> = store
            .db
            .query_one(
                &store.records.sql("select game.reserve($1,$2,$3,$4,$5)"),
                &[&key, &person, &pair, &cap, &(local > 0)],
            )
            .await
            .map_err(|_| FULL)?
            .get(0);
        if target.as_deref() == Some("local") {
            return self
                .line
                .lock()
                .map_err(|_| FULL)?
                .offer(person, now, local);
        }
        if next || target.is_none() {
            self.line.lock().map_err(|_| FULL)?.offer(
                person,
                now,
                usize::from(target.is_some()),
            )?;
        }
        let machine = target.filter(|s| valid_machine(s)).ok_or(FULL)?;
        delivery.replay = Some(wake(&machine, &key));
        Err(Status::TEMPORARY_REDIRECT)
    }
}
