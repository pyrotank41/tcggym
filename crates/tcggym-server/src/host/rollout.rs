//! A release owns only the games it admitted. Fly replays the original
//! request, including its authorization, for the destination to verify.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone)]
pub(super) struct Release {
    pub slot: i32,
    pub machine: String,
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
            retired: Default::default(),
        });
        Ok(self)
    }

    pub(super) async fn destination(&self, body: &[u8]) -> Result<Option<String>> {
        let Some(release) = &self.release else {
            return Ok(None);
        };
        let store = self.store.as_ref().ok_or(FULL)?;
        // Inspect only the envelope. Older ingress versions need not know
        // the new admission protocol, deck format or choice variants.
        #[derive(Deserialize)]
        struct Envelope {
            code: Option<String>,
            key: Option<Seat>,
        }
        #[derive(Deserialize)]
        struct Seat {
            code: String,
        }
        let req: Envelope = serde_json::from_slice(body).map_err(|_| Status::BAD_REQUEST)?;
        let code = req.key.map(|k| k.code).or(req.code);
        if let Some(id) = &code
            && self
                .rooms
                .lock()
                .await
                .get(id)
                .is_some_and(|r| !r.ended() && r.state.is_some())
        {
            return Ok(None);
        }
        let machine = store
            .db
            .query_one(&store.records.sql("select game.destination($1)"), &[&code])
            .await
            .map_err(|_| FULL)?
            .get::<_, Option<String>>(0)
            .filter(|s| valid_machine(s))
            .ok_or(FULL)?;
        Ok((machine != release.machine).then_some(machine))
    }

    pub(super) async fn pulse(&self) -> Result<bool> {
        let Some(release) = &self.release else {
            return Ok(false);
        };
        let store = self.store.as_ref().ok_or(FULL)?;
        let phase: String = store
            .db
            .query_one(&store.records.sql("select game.pulse()"), &[])
            .await
            .map_err(|_| FULL)?
            .get(0);
        if phase == "retired" {
            release.retired.store(true, Ordering::Release);
            return Ok(true);
        }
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
