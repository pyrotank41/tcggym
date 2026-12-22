//! A direct Postgres session holds the single-writer lock. The durable log
//! contains choices, never observations or serialized engine state.
use super::*;
use native_tls::{Certificate, TlsConnector};
use postgres_native_tls::MakeTlsConnector;
use serde_json::{Value, json as value};
use tokio_postgres::{
    Client, Config, Row, Statement,
    config::{Host, SslMode},
};
type DbResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

// One prepared execution, one implicit transaction and one network round trip.
// A failed receipt insert rolls back both the match and the uptime watermark.
const WRITE: &str = "
with changed as (
 insert into game.matches as m
 (id,player0,player1,has_program_seat,seed,setup,revision,result,started_at,finished_at)
 values ($1,$2,$3,$4,$5,$6,$7,$8,case when $5::bigint is not null then now() end,
         case when $8::jsonb is not null then now() end)
 on conflict(id) do update set
  player0=$2, player1=$3, seed=$5, setup=$6, revision=$7, result=$8,
  started_at=coalesce(m.started_at,excluded.started_at), updated_at=now(),
  finished_at=excluded.finished_at
 where m.revision=$9 and m.has_program_seat=$4 and m.finished_at is null and m.abandoned_at is null
 returning id,started_at,session_id
), event as (
 insert into game.commands
 (match_id,revision,seat,command_id,decision_revision,decision,fingerprint,reply_frame,elapsed_ms)
 select id,$7,$10,$11,$12,$13,$14,$15,$16 from changed where $10::smallint is not null
), summary as (
 insert into game.summaries
 (match_id,player0,player1,has_program_seat,decks,leaders,result,turn_count,elapsed_ms,timer,manifest,started_at,finished_at,rewind_enabled,rewound,session_id,public_facts)
 select id,$2,$3,$4,$18::jsonb->'decks',$18->'leaders',$8,($18->>'turn_count')::bigint,
        $16,$18->'timer',$18->'manifest',started_at,now(),($18->>'rewind_enabled')::boolean,($18->>'rewound')::smallint,session_id,$18->'public_facts'
 from changed where $8 is not null
), watermark as (
 update game.referee set uptime_ms=greatest(uptime_ms,$17),
  last_finish_ms=case when $8::jsonb is not null then greatest(last_finish_ms,$17) else last_finish_ms end
 where exists(select from changed)
)
select id from changed";

const HEADER: &str = "select id,player0,player1,seed,setup,revision,result,
    to_char(finished_at at time zone 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') as finished from game.matches";
const CHECKPOINT: &str = "
with live as (
 update game.matches m set setup=c.setup, updated_at=now()
 from unnest($1::text[],$2::bytea[],$5::int[]) c(id,setup,revision)
 where m.id=c.id and m.revision=c.revision and m.finished_at is null and m.abandoned_at is null
), expired as (
 update game.matches set abandoned_at=now() where id=any($3::text[]) and seed is null
)
update game.referee set uptime_ms=greatest(uptime_ms,$4)";

/// Which game records a referee keeps. The beta referee (rooms in beta formats) has its
/// own schema, login, uptime row and writer lock: the main referee never loads a beta
/// game, and beta games never reach statistics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Records {
    Main,
    Beta,
}

impl Records {
    fn accepts(self, game: &Game) -> bool {
        game.supports_online_rooms() && on_channel(game, self == Self::Beta)
    }

    fn login(self) -> &'static str {
        match self {
            Records::Main => "tcggym_referee",
            Records::Beta => "tcggym_beta_referee",
        }
    }
    fn lock(self) -> i32 {
        match self {
            Records::Main => 1,
            Records::Beta => 2,
        }
    }
    /// The queries name the main schema; the beta referee uses its twin.
    pub(super) fn sql(self, query: &str) -> String {
        match self {
            Records::Main => query.to_owned(),
            Records::Beta => query.replace("game.", "game_beta."),
        }
    }
}

// Keep sequential seeks and chunks cheap without retaining an entire
// reconstructed match indefinitely after the last reader goes away.
const ARCHIVE_IDLE: Duration = Duration::from_secs(30);

struct CachedReplay {
    last_read: Instant,
    code: String,
    room: Arc<Room>,
    // One file at a time. Never reuse the other recipient's bytes.
    file: Option<((usize, bool), String)>,
}

pub(super) struct Store {
    pub(super) db: Client,
    pub(super) records: Records,
    write: Statement,
    checkpoint: Statement,
    // Finished games are lazy-loaded. Persist uptime across successive idle
    // restarts until their seat keys have all expired.
    recovered_until: AtomicU64,
    // Bound seek costs for sequential archive frames. Account membership
    // is checked in SQL even on cache hits.
    cache: AsyncMutex<Option<CachedReplay>>,
    waiters: Semaphore,
    #[cfg(test)]
    pub fail_before_commit: std::sync::atomic::AtomicBool,
}

#[derive(Debug)]
pub struct WriterHeld;

impl std::fmt::Display for WriterHeld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Another referee holds the writer lock.")
    }
}
impl std::error::Error for WriterHeld {}

impl Server {
    pub async fn postgres(self, url: &str, root_pem: Option<&[u8]>) -> DbResult<Self> {
        self.postgres_records(url, root_pem, Records::Main).await
    }

    pub async fn postgres_records(
        mut self,
        url: &str,
        root_pem: Option<&[u8]>,
        records: Records,
    ) -> DbResult<Self> {
        if matches!(self.gate, Gate::Closed) {
            return Err("Account gate required.".into());
        }
        if self.catalogs.iter().any(|c| !records.accepts(&c.game)) {
            return Err("The room catalog does not match the records channel.".into());
        }
        let mut config: Config = url.parse()?;
        if config.get_user().and_then(|u| u.split('.').next()) != Some(records.login())
            || config.get_ssl_mode() == SslMode::Disable
            || !matches!(config.get_hosts(), [Host::Tcp(_)])
        {
            return Err("Expected a dedicated referee TLS login.".into());
        }
        if self.gate.testing()
            && (!matches!(config.get_hosts(),[Host::Tcp(h)] if h=="127.0.0.1" || h=="localhost")
                || config.get_hostaddrs().iter().any(|ip| !ip.is_loopback()))
        {
            return Err("Developer rooms require disposable loopback Postgres.".into());
        }
        config
            .ssl_mode(SslMode::Require)
            .connect_timeout(Duration::from_secs(5));
        let mut tls = TlsConnector::builder();
        if let Some(pem) = root_pem {
            tls.disable_built_in_roots(true)
                .add_root_certificate(Certificate::from_pem(pem)?);
        }
        let (db, connection) = config.connect(MakeTlsConnector::new(tls.build()?)).await?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        db.batch_execute(
            "set statement_timeout='4s'; set search_path=pg_catalog; set synchronous_commit=on",
        )
        .await?;
        let mut lock = records.lock();
        if let Some(release) = &mut self.release {
            // A retired helper can be auto-started by the proxy. Its
            // first pulse exits cleanly before accepting any requests.
            let identity = records.sql(
                "select set_config('tcggym.slot',slot::text,false), front is not null
                 from game.deployments where slot=$1 and machine=$2
                 and (phase<>'retired' or front is not null)",
            );
            release.helper = db
                .query_opt(&identity, &[&release.slot, &release.machine])
                .await?
                .ok_or("Unknown deployment or retired front.")?
                .get(1);
            lock += 2 * release.slot;
        }
        let r = db
            .query_one(
                &records.sql(
                    "select uptime_ms,test_only,pg_try_advisory_lock(874310901,$1),last_finish_ms
            from game.referee where current_user=$2 and session_user=current_user",
                ),
                &[&lock, &records.login()],
            )
            .await?;
        if r.get::<_, bool>(1) != self.gate.testing() {
            return Err("Wrong database mode.".into());
        }
        if !r.get::<_, bool>(2) {
            return Err(WriterHeld.into());
        }
        if self.sessions {
            db.batch_execute("set tcggym.sessions='on'").await?;
        }
        self.base = r.get::<_, i64>(0).try_into()?;
        let recovered_until = r
            .get::<_, Option<i64>>(3)
            .map(|t| t as u64 + SEAT_LIFETIME_MS)
            .filter(|&until| until > self.base)
            .unwrap_or_default();
        let store = Store {
            recovered_until: recovered_until.into(),
            write: db.prepare(&records.sql(WRITE)).await?,
            checkpoint: db.prepare(&records.sql(CHECKPOINT)).await?,
            db,
            records,
            cache: AsyncMutex::new(None),
            waiters: Semaphore::new(4),
            #[cfg(test)]
            fail_before_commit: false.into(),
        };
        let mut rooms = HashMap::new();
        for row in store
            .db
            .query(
                &records.sql(&format!(
                    "{HEADER} where finished_at is null and abandoned_at is null"
                )),
                &[],
            )
            .await?
        {
            let mut room = store.rebuild(&self, &row).await?;
            if room.state.is_some() && !room.ended() {
                room.meta.clock.resume(self.base);
            }
            room.compact();
            rooms.insert(row.get(0), room);
        }
        self.rooms = Arc::new(AsyncMutex::new(rooms));
        self.store = Some(Arc::new(store));
        self.start = Instant::now();
        Ok(self)
    }
}

impl Room {
    pub(super) fn download(
        &self,
        viewer: usize,
        finished_at: String,
        both: bool,
    ) -> Result<String> {
        if !self.game.supports_online_rooms() {
            return Err(Status::UNSUPPORTED_MEDIA_TYPE);
        }
        if !self.ended() {
            return Err(Status::NOT_FOUND);
        }
        // Include board labels for generic playback without the pack. Never
        // embed a catalog, recipe, ban list, card art or source location.
        let mut board = tcggym_app::pack_info(&self.game, false);
        board.cards.clear();
        board.decks.clear();
        board.formats.clear();
        board.layout = None;
        board.card_face = None;
        board.art_source = None;
        board.art = "own-faces".into();
        // Board metadata is extensible in v1. The envelope, details, result
        // and each Position must retain the exact shape older readers require.
        let mut board = value!(board);
        if self.meta.rewind {
            board["rewind_enabled"] = value!(true);
            board["rewound"] = value!(self.rewound());
        }
        if !self.meta.messages.is_empty() {
            board["messages"] = value!(self.messages((!both).then_some(viewer)));
        }
        board["match_logs"] = if both {
            value!(self.streams.each_ref().map(|s| s.match_log(true)))
        } else {
            value!([self.streams[viewer].match_log(false)])
        };
        let details = download::Details {
            manifest: self.meta.manifest.clone(),
            timer: self.meta.clock.view.timer,
            seat: viewer,
            finished_at,
            result: self.result().ok_or(FULL)?,
            board,
        };
        if !both {
            let views = [self.streams[viewer]
                .frames
                .iter()
                .map(Arc::as_ref)
                .collect::<Vec<_>>()];
            return download::Replay { details, views }
                .encode()
                .map_err(|_| FULL);
        }
        // Match RecordReplay's engine-choice timeline, including decisions
        // invisible to the other seat. The saved file needs no deal seed.
        let state = self.state.as_ref().ok_or(FULL)?;
        let mut current = State::new(state.game().clone(), state.seed(), &state.deck_names())
            .map_err(|_| FULL)?;
        let mut views: [Vec<Position>; 2] = Default::default();
        let mut events: Vec<_> = self
            .streams
            .iter()
            .flat_map(|stream| stream.receipts.values())
            .filter_map(|r| {
                r.engine_choice
                    .map(|c| (r.private_revision, record::RecordStep::Choose(c)))
            })
            .collect();
        if let Some(journal) = &self.meta.take_backs {
            events.extend(
                journal
                    .restorations()
                    .into_iter()
                    .map(|e| (e.revision, record::RecordStep::Restore(e))),
            );
        }
        events.sort_by_key(|(revision, _)| *revision);
        for step in 0..=events.len() {
            if step > 0 {
                events[step - 1].1.apply(&mut current).map_err(|_| FULL)?;
            }
            let last = step == events.len();
            for (seat, stream) in views.iter_mut().enumerate() {
                let mut observation = current.observe(seat);
                let mut reveals = stream.last().map_or_else(Vec::new, |p| p.reveals.clone());
                if step == 0 || matches!(events[step - 1].1, record::RecordStep::Choose(_)) {
                    record::append_reveals(
                        &mut reveals,
                        stream.last().map(|p| &p.observation),
                        &observation,
                    );
                }
                if last {
                    observation.view.legal_choices.clear();
                    observation.view.decision_maker = None;
                    observation.view.prompt = None;
                }
                stream.push(Position {
                    revision: step as u64,
                    observation,
                    reveals,
                    post_game_reveal: None,
                    final_zones: last.then(|| record::review_zones(&current)).flatten(),
                    timeout: if last {
                        self.meta.timeout.clone()
                    } else {
                        None
                    },
                    conceded_by: self.meta.conceded_by.filter(|_| last),
                });
            }
        }
        download::Replay { details, views }
            .encode()
            .map_err(|_| FULL)
    }

    // Only at completion. Count cards by public ID so a custom deck and its
    // registered equivalent group together regardless of input order.
    fn summary(&self) -> DbResult<Option<Value>> {
        if !self.ended() {
            return Ok(None);
        }
        let state = self.state.as_ref().ok_or("Missing final state.")?;
        let game = state.game();
        if !game.supports_online_rooms() {
            return Err("Unsupported game record.".into());
        }
        // The wire format calls these "leaders". The game chooses the
        // primary unit zone and which cards start there, in any language.
        let primary = game.ruleset.roles.primary_unit;
        let mut decks = Vec::new();
        let mut leaders = Vec::new();
        for name in state.deck_names() {
            let deck = &game.decks[game.deck_index(&name).ok_or("Missing recipe.")?];
            let mut counts = std::collections::BTreeMap::new();
            let mut leader = None;
            for &i in &deck.cards {
                let card = &game.cards[i];
                *counts.entry(&card.id).or_insert(0u32) += 1;
                if primary.is_some() && game.ruleset.kinds[card.kind].start_zone == primary {
                    leader = Some(&card.id);
                }
            }
            decks.push(counts);
            leaders.push(leader);
        }
        // Only the public identity shown to both seats at the start of play.
        // Never infer an opponent's identity from a recipe or a final reveal.
        let visible = |viewer: usize, owner: usize| {
            let zone = self.streams[viewer]
                .frames
                .first()?
                .observation
                .view
                .players
                .iter()
                .find(|p| p.seat == owner)?
                .zones
                .get(primary?)?;
            let [card] = zone.cards.as_deref()? else {
                return None;
            };
            Some(&card.id)
        };
        let public_leaders =
            [0, 1].map(|seat| visible(0, seat).filter(|id| visible(1, seat) == Some(*id)));
        let app = self
            .meta
            .program_seat
            .and_then(|seat| self.meta.members[seat].as_ref());
        Ok(Some(value!({
            "public_facts": {
                "leaders": public_leaders, "app_seat": self.meta.program_seat,
                "program_id": app.and_then(|m| m.program_id.as_ref()),
                "app_name": app.and_then(|m| m.program.as_ref()).map(|p| &p.program_name)
            },
            "decks": decks, "leaders": leaders, "turn_count": state.turn(),
            "timer": self.meta.clock.view.timer, "manifest": self.meta.manifest,
            "rewind_enabled":self.meta.rewind,"rewound":self.rewound()
        })))
    }

    pub(super) fn result(&self) -> Option<Value> {
        let frame = self.streams[0].frames.last()?;
        if let Some(seat) = frame.conceded_by {
            let abandoned = self.streams[seat]
                .receipts
                .values()
                .any(|r| matches!(r.command.decision, Decision::Abandon));
            let reason = if abandoned { "abandoned" } else { "conceded" };
            return Some(value!({"winner":1-seat,"reason":reason}));
        }
        if let Some(timeout) = &frame.timeout {
            return Some(value!(timeout));
        }
        frame
            .observation
            .view
            .result
            .as_ref()
            .map(|result| value!(result))
    }
}

impl Store {
    pub(super) fn release_idle_archive(&self, now: Instant) -> bool {
        // Never delay live clock checkpoints behind a slow archive rebuild.
        let Ok(mut cache) = self.cache.try_lock() else {
            return false;
        };
        cache
            .take_if(|entry| now.saturating_duration_since(entry.last_read) >= ARCHIVE_IDLE)
            .is_some()
    }

    pub async fn programs(&self) -> Result<Vec<String>> {
        self.db
            .query(
                &self
                    .records
                    .sql("select id from game.programs order by id limit 100"),
                &[],
            )
            .await
            .map(|rows| rows.iter().map(|r| r.get(0)).collect())
            .map_err(|_| FULL)
    }

    pub async fn program_account(&self, id: &str) -> Result<String> {
        self.db
            .query_opt(
                &self
                    .records
                    .sql("select account_id from game.programs where id=$1"),
                &[&id],
            )
            .await
            .map_err(|_| FULL)?
            .map(|r| r.get(0))
            .ok_or(Status::FORBIDDEN)
    }

    pub async fn program(&self, owner: &str) -> Result<Option<String>> {
        self.db
            .query_opt(
                &self
                    .records
                    .sql("select id from game.programs where account_id=$1"),
                &[&owner],
            )
            .await
            .map(|r| r.map(|r| r.get(0)))
            .map_err(|_| FULL)
    }

    pub async fn record(
        &self,
        server: &Server,
        code: &str,
        key: Option<&Key>,
        owner: &str,
    ) -> Result<Vec<u8>> {
        if key.is_some_and(|k| k.code != code) {
            return Err(Status::FORBIDDEN);
        }
        let query = format!(
            "{HEADER} where id=$1 and finished_at is not null and has_program_seat
            and expires_at > now() and (player0=$2 or player1=$2)"
        );
        let row = self
            .db
            .query_opt(&self.records.sql(&query), &[&code, &owner])
            .await
            .map_err(|_| FULL)?
            .ok_or(Status::NOT_FOUND)?;
        let viewer = usize::from(row.get::<_, Option<&str>>("player1") == Some(owner));
        let meta: Meta = serde_json::from_slice(row.get("setup")).map_err(|_| FULL)?;
        let program = meta.program_seat.ok_or(Status::FORBIDDEN)?;
        let hash = key.map(|k| digest(&k.token));
        if hash.is_some_and(|h| meta.members[viewer].as_ref().is_none_or(|p| p.digest != h))
            || (viewer == program
                && (key.is_none()
                    || meta.chosen_program.is_none()
                    || server.now().saturating_sub(meta.changed) >= SEAT_LIFETIME_MS))
        {
            return Err(Status::FORBIDDEN);
        }

        // Reuse the same validated reconstruction as crash recovery. Produce a
        // new allowlisted payload, never the database row or a live session.
        let body = self.finished(server, &row).await?.room.record_bytes()?;
        // Recheck current credentials and commit the audit before returning
        // any bytes, even for a previously logged request.
        self.log_release(server, code, owner, hash).await?;
        Ok(body)
    }

    async fn log_release(
        &self,
        server: &Server,
        code: &str,
        owner: &str,
        hash: Option<[u8; 32]>,
    ) -> Result<()> {
        let ok = self
            .db
            .query_one(
                &self.records.sql("select game.release_record($1,$2,$3,$4)"),
                &[
                    &code,
                    &owner,
                    &hash.map(|h| value!(h)),
                    &(server.now() as i64),
                ],
            )
            .await
            .map_err(|_| FULL)?
            .get::<_, bool>(0);
        if !ok {
            return Err(Status::FORBIDDEN);
        }
        Ok(())
    }

    pub fn closed(&self) -> bool {
        self.db.is_closed()
    }
    pub async fn commit(
        &self,
        id: &str,
        previous: Option<&Room>,
        room: &Room,
        now: u64,
    ) -> DbResult<()> {
        let m = &room.meta;
        if !self.records.accepts(&room.game) {
            return Err("The room does not belong in these records.".into());
        }
        let setup = serde_json::to_vec(m)?;
        if let Some(previous) = previous.filter(|p| p.ended()) {
            // The only post-game mutation is key rotation. An identical
            // command retry already has an immutable receipt.
            if previous
                .meta
                .members
                .each_ref()
                .map(|p| p.as_ref().map(|p| p.digest))
                != m.members.each_ref().map(|p| p.as_ref().map(|p| p.digest))
            {
                // Compare both old capabilities in the write itself. A
                // concurrent transfer on another release must win only once.
                let old = previous
                    .meta
                    .members
                    .each_ref()
                    .map(|member| member.as_ref().map(|m| value!(m.digest)));
                self.db.query_one(
                    &self.records.sql("update game.matches set setup=$2 where id=$1 and finished_at is not null
                        and convert_from(setup,'UTF8')::jsonb #> '{members,0,digest}' is not distinct from $3::jsonb
                        and convert_from(setup,'UTF8')::jsonb #> '{members,1,digest}' is not distinct from $4::jsonb returning id"),
                    &[&id, &setup, &old[0], &old[1]],
                ).await?;
            }
            return Ok(());
        }
        let prior = previous.map_or(-1, |p| p.meta.private_revision as i32);
        let revision = i32::try_from(m.private_revision)?;
        let owners = m
            .members
            .each_ref()
            .map(|p| p.as_ref().and_then(|p| p.owner.as_deref()));
        let has_program_seat = m.program_seat.is_some();
        let seed = room.state.as_ref().map(|s| s.seed() as i64);
        let event = room.streams.iter().enumerate().find_map(|(seat, s)| {
            s.receipts
                .values()
                .find(|r| revision > prior && r.private_revision == m.private_revision)
                .map(|r| (seat, r))
        });
        let seat = event.map(|(seat, _)| seat as i16);
        let receipt = event.map(|(_, r)| r);
        let cmd = receipt.map(|r| r.command);
        let decision = cmd.map(|c| serde_json::to_vec(&c.decision)).transpose()?;
        let fingerprint = receipt.map(|r| r.fingerprint.as_slice());
        // Force the receipt constraint to fail inside the transaction.
        #[cfg(test)]
        let fingerprint = if self.fail_before_commit.load(Ordering::Relaxed) {
            None
        } else {
            fingerprint
        };
        let saved = self
            .db
            .query_opt(
                &self.write,
                &[
                    &id,
                    &owners[0],
                    &owners[1],
                    &has_program_seat,
                    &seed,
                    &setup,
                    &revision,
                    &room.result(),
                    &prior,
                    &seat,
                    &cmd.map(|c| c.id as i64),
                    &cmd.map(|c| c.revision as i32),
                    &decision,
                    &fingerprint,
                    &receipt.map(|r| r.frame as i32),
                    &(m.clock.view.elapsed_ms as i64),
                    &(now as i64),
                    &room.summary()?,
                ],
            )
            .await?;
        if saved.is_none() {
            // A successful join elsewhere can abandon this solo invitation
            // before its owner receives the next heartbeat.
            if previous.is_some_and(|r| r.state.is_none() && r.meta.pending[0].is_some()) {
                return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
            }
            return Err("Room revision changed.".into());
        }
        Ok(())
    }

    pub fn has_recovered_sessions(&self) -> bool {
        self.recovered_until.load(Ordering::Relaxed) != 0
    }

    pub async fn checkpoint(
        &self,
        active: &[(String, Vec<u8>, u64)],
        abandoned: &[String],
        now: u64,
    ) -> DbResult<()> {
        let ids = active.iter().map(|(id, ..)| id.as_str()).collect::<Vec<_>>();
        let meta = active
            .iter()
            .map(|(_, m, _)| m.as_slice())
            .collect::<Vec<_>>();
        // A clock checkpoint never overwrites a newer committed move.
        let revisions = active
            .iter()
            .map(|(.., r)| i32::try_from(*r))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        self.db
            .execute(
                &self.checkpoint,
                &[&ids, &meta, &abandoned, &(now as i64), &revisions],
            )
            .await?;
        if now >= self.recovered_until.load(Ordering::Relaxed) {
            self.recovered_until.store(0, Ordering::Relaxed);
        }
        Ok(())
    }

    async fn rebuild(&self, server: &Server, row: &Row) -> DbResult<Room> {
        let rows = if row.get::<_, Option<i64>>("seed").is_some() {
            let id: &str = row.get("id");
            self.db.query(
                &self.records.sql("select revision,seat,command_id,decision_revision,decision,fingerprint,reply_frame,elapsed_ms
                 from game.commands where match_id=$1 and revision <= $2 order by revision"),
                &[&id,&row.get::<_, i32>("revision")],
            ).await?
        } else {
            Vec::new()
        };
        let (server, row) = (server.clone(), row.clone());
        tokio::task::spawn_blocking(move || Self::reconstruct(&server, &row, rows)).await?
    }

    fn reconstruct(server: &Server, row: &Row, rows: Vec<Row>) -> DbResult<Room> {
        let mut saved: Meta = serde_json::from_slice(row.get("setup"))?;
        for (i, m) in saved.members.iter_mut().enumerate() {
            if let Some(member) = m {
                member.owner = row.get(i + 1);
            }
        }
        let catalog = server
            .catalog(&saved.manifest)
            .ok_or("The recorded game version and format are not installed.")?;
        if saved.program_seat.is_some_and(|i| i > 1)
            || saved.members.iter().enumerate().any(|(i, p)| {
                p.as_ref()
                    .is_some_and(|p| p.program.is_some() != (saved.program_seat == Some(i)))
            })
            || saved.private_revision != row.get::<_, i32>("revision") as u64
        {
            return Err("Incompatible game record.".into());
        }
        let mut room = Room {
            points: Vec::new(),
            game: catalog.game.clone(),
            meta: saved.clone(),
            state: None,
            streams: Default::default(),
            turn: Default::default(),
            updates: tokio::sync::watch::channel(()).0,
            listeners: listeners(),
        };
        if let Some(seed) = row.get::<_, Option<i64>>("seed") {
            // Never run a wall clock during reconstruction. The saved clock
            // replaces this one below, and the saved ruling is authoritative
            // even if it occurred mid-effect.
            room.meta.private_revision = 0;
            room.meta.clock = Clock::new(Timer::Off, 0);
            room.meta.conceded_by = None;
            room.meta.timeout = None;
            room.deal(seed as u64).map_err(|_| "Invalid deal.")?;
            for event in rows {
                let revision = event.get::<_, i32>(0) as u64;
                let seat = event.get::<_, i16>(1) as usize;
                let command = Command {
                    id: event.get::<_, i64>(2) as u64,
                    revision: event.get::<_, i32>(3) as u64,
                    decision: serde_json::from_slice(event.get(4))?,
                };
                let timeout = if revision == saved.private_revision {
                    saved.timeout.clone()
                } else {
                    None
                };
                let reply = room
                    .play(seat, command, 0, timeout)
                    .map_err(|_| "Cannot replay decision.")?;
                let receipt = room.streams[seat]
                    .receipts
                    .get_mut(&command.id)
                    .ok_or("Missing receipt.")?;
                receipt.elapsed_ms = event.get::<_, i64>(7).try_into()?;
                if receipt.private_revision != revision
                    || receipt.fingerprint.as_slice() != event.get::<_, &[u8]>(5)
                    || reply.revision != event.get::<_, i32>(6) as u64
                {
                    return Err("Invalid receipt.".into());
                }
                room.replay_amendment(&saved)
                    .map_err(|_| "Invalid rewind record.")?;
            }
            // A timeout between choices has no client command or receipt.
            if saved.timeout.is_some()
                && room.meta.private_revision + 1 == saved.private_revision
                && !room.ended()
            {
                room.meta.timeout = saved.timeout.clone();
                room.meta.private_revision += 1;
                room.record(None);
            }
        }
        if room.meta.take_backs != saved.take_backs
            || room.meta.private_revision != saved.private_revision
            || room.result() != row.get::<_, Option<Value>>("result")
        {
            return Err("Incomplete game log.".into());
        }
        room.meta = saved;
        room.cancel_request();
        Ok(room)
    }

    // HTTP handlers can outlive their sockets. Bound both the line and
    // the time spent waiting behind another player's reconstruction.
    async fn replay_cache(&self) -> Result<tokio::sync::MutexGuard<'_, Option<CachedReplay>>> {
        let _place = self.waiters.try_acquire().map_err(|_| FULL)?;
        tokio::time::timeout(Duration::from_secs(1), self.cache.lock())
            .await
            .map_err(|_| FULL)
    }

    // The caller checked the current seat key and receipt fingerprint while
    // holding the room lock. Rebuild one old reply without blocking live rooms.
    pub async fn old_reply(
        &self,
        server: &Server,
        code: &str,
        viewer: usize,
        frame: usize,
    ) -> Result<Vec<u8>> {
        let mut cache = self.replay_cache().await?;
        let render =
            |room: &Room| json(room.streams[viewer].frames.get(frame).ok_or(FULL)?.as_ref());
        // A live timeline only appends. Newer frames may require a fresh log.
        if let Some(hit) = cache
            .as_mut()
            .filter(|r| r.code == code && frame < r.room.streams[viewer].frames.len())
        {
            hit.last_read = Instant::now();
            return render(&hit.room);
        }
        let row = self
            .db
            .query_one(
                &self.records.sql(&format!(
                    "{HEADER} where id=$1 and (expires_at is null or expires_at>now())"
                )),
                &[&code],
            )
            .await
            .map_err(|_| FULL)?;
        *cache = None;
        let room = self.rebuild(server, &row).await.map_err(|_| FULL)?;
        let reply = render(&room)?;
        *cache = Some(CachedReplay {
            last_read: Instant::now(),
            code: code.into(),
            room: Arc::new(room),
            file: None,
        });
        Ok(reply)
    }

    pub(super) async fn refresh_seats(&self, id: &str, room: &mut Room) -> Result<()> {
        let row = self.db.query_opt(
            &self.records.sql("select setup from game.matches where id=$1 and finished_at > now()-interval '1 hour'"),
            &[&id],
        ).await.map_err(|_| FULL)?.ok_or(Status::NOT_FOUND)?;
        let current: Meta = serde_json::from_slice(row.get(0)).map_err(|_| FULL)?;
        for (seat, saved) in room.meta.members.iter_mut().zip(current.members) {
            seat.as_mut().ok_or(FULL)?.digest = saved.ok_or(FULL)?.digest;
        }
        Ok(())
    }

    pub async fn for_key(&self, server: &Server, key: &Key, now: u64) -> Result<Room> {
        let row = self
            .db
            .query_opt(
                &self
                    .records
                    .sql(&format!("{HEADER} where id=$1 and finished_at is not null")),
                &[&key.code],
            )
            .await
            .map_err(|_| FULL)?
            .ok_or(Status::NOT_FOUND)?;
        let m: Meta = serde_json::from_slice(row.get("setup")).map_err(|_| FULL)?;
        if server.release.is_some() {
            // The previous owner's uptime clock can differ from this one.
            let sql = self
                .records
                .sql("select finished_at > now()-interval '1 hour' from game.matches where id=$1");
            let valid: bool = self
                .db
                .query_one(&sql, &[&key.code])
                .await
                .map_err(|_| FULL)?
                .get(0);
            if !valid {
                return Err(Status::NOT_FOUND);
            }
        } else if now.saturating_sub(m.changed) >= SEAT_LIFETIME_MS {
            return Err(Status::NOT_FOUND);
        }
        if !m
            .members
            .iter()
            .flatten()
            .any(|p| p.digest == digest(&key.token))
        {
            return Err(Status::FORBIDDEN);
        }
        let mut room = self.finished(server, &row).await?.room.as_ref().clone();
        // Transfers and account changes do not change the command log.
        room.meta.members = m.members;
        for (i, member) in room.meta.members.iter_mut().enumerate() {
            member.as_mut().ok_or(FULL)?.owner = row.get(i + 1);
        }
        Ok(room)
    }

    // Both records and downloads need the same validated command log.
    // Callers check membership and current credentials before every lookup.
    async fn finished(&self, server: &Server, row: &Row) -> Result<tokio::sync::MappedMutexGuard<'_, CachedReplay>> {
        let code: &str = row.get("id");
        let mut cache = self.replay_cache().await?;
        if cache
            .as_ref()
            .is_none_or(|entry| entry.code != code || !entry.room.ended())
        {
            *cache = None;
            *cache = Some(CachedReplay {
                last_read: Instant::now(),
                code: code.into(),
                room: Arc::new(self.rebuild(server, row).await.map_err(|_| FULL)?),
                file: None,
            });
        }
        let mut entry = tokio::sync::MutexGuard::map(cache, |c| c.as_mut().unwrap());
        entry.last_read = Instant::now();
        Ok(entry)
    }

    pub async fn archive(&self, server: &Server, request: Request, owner: &str) -> Result<Vec<u8>> {
        match request {
            Request::History { before } => {
                let rows = self
                    .db
                    .query(
                        &self.records.sql(
                            r#"select match_id,player1=$1,has_program_seat,result,
                        to_char(finished_at at time zone 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
                        replay_available,pack,rewind_enabled,rewound
                       from game.history where (player0=$1 or player1=$1)
                       and ($2::text is null or (finished_at,match_id)<(
                           select finished_at,match_id from game.history
                           where match_id=$2 and (player0=$1 or player1=$1)))
                       order by finished_at desc,match_id desc limit 50"#,
                        ),
                        &[&owner, &before],
                    )
                    .await
                    .map_err(|_| FULL)?;
                let games = rows
                    .into_iter()
                    .map(|r| {
                        value!({
                            "code": r.get::<_, &str>(0),
                            "pack": r.get::<_, Option<&str>>(6),
                            "rewind_enabled":r.get::<_,bool>(7),
                            "rewound":r.get::<_,i16>(8),
                            "seat": usize::from(r.get::<_, Option<bool>>(1) == Some(true)),
                            "has_program_seat": r.get::<_, bool>(2),
                            "replay_available": r.get::<_, bool>(5),
                            "result": r.get::<_, Value>(3),
                            "finished_at": r.get::<_, &str>(4)
                        })
                    })
                    .collect::<Vec<_>>();
                json(&games)
            }
            Request::Replay { ref code, .. } | Request::Download { ref code, .. } => {
                let query = format!(
                    "{HEADER} where id=$1 and finished_at is not null and expires_at > now() and (player0=$2 or player1=$2)"
                );
                let row = self
                    .db
                    .query_opt(&self.records.sql(&query), &[&code, &owner])
                    .await
                    .map_err(|_| FULL)?
                    .ok_or(Status::NOT_FOUND)?;
                let viewer = usize::from(row.get::<_, Option<&str>>("player1") == Some(owner));
                let mut entry = self.finished(server, &row).await?;
                if let Request::Download { offset, .. } = request {
                    let room = &entry.room;
                    let both = room.meta.program_seat == Some(1 - viewer)
                        && room.meta.chosen_program.as_ref().is_some_and(|chosen| {
                            room.meta.members[1 - viewer]
                                .as_ref()
                                .and_then(|m| m.program_id.as_ref())
                                == Some(chosen)
                        });
                    let key = (viewer, ordered_review());
                    if entry.file.as_ref().is_none_or(|(cached, _)| *cached != key) {
                        // Keep one encoder per cache and preserve the caller's
                        // protocol version across the thread boundary.
                        let room = room.clone();
                        let finished = row.get("finished");
                        entry.file = None;
                        let file = tokio::task::spawn_blocking(move || {
                            ORDERED_REVIEW.sync_scope(key.1, || room.download(viewer, finished, both))
                        }).await.map_err(|_| FULL)??;
                        entry.file = Some((key, file));
                    }
                    if both {
                        self.log_release(server, code, owner, None).await?;
                    }
                    let file = &entry.file.as_ref().unwrap().1;
                    return json(&download::chunk(file, offset).ok_or(INVALID)?);
                }
                let Request::Replay { revision, .. } = request else {
                    unreachable!()
                };
                let room = &entry.room;
                let stream = &room.streams[viewer];
                let position = stream
                    .frames
                    .get(usize::try_from(revision).map_err(|_| INVALID)?)
                    .ok_or(INVALID)?;
                let mut reply =
                    value!({"last_revision":stream.frames.len()-1,"position":position.as_ref()});
                if !room.meta.messages.is_empty() {
                    let messages = room.messages(Some(viewer));
                    reply["messages"] = value!(
                        messages
                            .iter()
                            .take_while(|m| m.revision <= revision)
                            .collect::<Vec<_>>()
                    );
                }
                json(&reply)
            }
            _ => Err(INVALID),
        }
    }
}

#[tokio::test]
#[ignore = "run scripts/test-room-postgres.sh"]
async fn replay_backlog_is_bounded_and_does_not_lock_live_rooms() {
    let server = super::tests::open_postgres(Server::public_packs().unwrap().loopback_test())
        .await
        .unwrap();
    let store = server.store.as_ref().unwrap();
    let held = store.replay_cache().await.unwrap();
    {
        let mut waiting = std::pin::pin!(futures_util::future::join_all(
            (0..4).map(|_| store.replay_cache())
        ));
        assert!(futures_util::poll!(&mut waiting).is_pending());
        assert!(matches!(store.replay_cache().await, Err(FULL)));
    }
    drop(held);
    drop(store.replay_cache().await.unwrap());

    let request = Request::Read {
        key: Key {
            code: code().unwrap(),
            token: token().unwrap(),
        },
    };
    let mut lookup = std::pin::pin!(server.turns(&request));
    assert!(futures_util::poll!(&mut lookup).is_pending());
    assert!(server.rooms.try_lock().is_ok());
    assert!(matches!(lookup.await, Err(Status::NOT_FOUND)));
}
