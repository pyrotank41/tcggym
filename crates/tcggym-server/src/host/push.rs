//! Direct, read-only seat updates from committed room snapshots.
use super::*;
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use tokio::time::timeout;
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, handshake::server, protocol::WebSocketConfig},
};

type Socket = WebSocketStream<TokioIo<hyper::upgrade::Upgraded>>;

/// How often a quiet stream repeats the clock of a running game. A client that
/// hears nothing for 2.3 seconds reads the position and clock over HTTP
/// instead, which costs both sides far more.
const BEAT: Duration = Duration::from_millis(1900);

fn frame(position: Option<&RawValue>, status: &str) -> String {
    let position = position.map_or("null", RawValue::get);
    format!("{{\"position\":{position},\"status\":{status}}}")
}

// Each subscription starts with a complete view. Sequence numbers count
// only messages this seat sees, including the fixed clock beats.
struct Cursor {
    seq: Option<u64>,
    codec: wire::Codec,
    last: Option<(Option<u64>, usize, RoomStatus)>,
}

impl Cursor {
    // Clock drift is not an event. Even a private action that consumes
    // time must leave the other seat's stream completely silent.
    fn unchanged(&mut self, revision: Option<u64>, lines: usize, status: &RoomStatus) -> bool {
        let Some((r, n, old)) = &mut self.last else {
            return false;
        };
        if *r != revision || *n != lines {
            return false;
        }
        old.clock.elapsed_ms = status.clock.elapsed_ms;
        old.clock.spent_ms = status.clock.spent_ms;
        old.clock.grace_ms = status.clock.grace_ms;
        old.time_budget_ms = status.time_budget_ms;
        if let (Some(a), Some(b)) = (&mut old.take_back, &status.take_back) {
            a.cooldown_ms = b.cooldown_ms;
            if let (Some(a), Some(b)) = (&mut a.pending, &b.pending) {
                a.left_ms = b.left_ms;
            }
        }
        old == status
    }
}

pub(super) struct PushShutdownGuard(pub(super) watch::Sender<bool>);
impl Drop for PushShutdownGuard {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}

impl Server {
    pub(super) async fn websocket_upgrade(
        &self,
        request: hyper::Request<Incoming>,
    ) -> Response<Full<Bytes>> {
        let forbidden = || {
            Response::builder()
                .status(Status::FORBIDDEN)
                .body(Full::new(Bytes::new()))
                .unwrap()
        };
        if request.headers().contains_key("origin")
            || self.budget.lock().map_or(true, |mut b| b.take().is_err())
            || *self.push_shutdown.borrow()
        {
            return forbidden();
        }
        let Some(code) = request
            .headers()
            .get("x-tcggym-room")
            .and_then(|h| h.to_str().ok())
        else {
            return forbidden();
        };
        if code.len() != 12
            || !code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return forbidden();
        }
        let code = code.to_owned();
        let mut response = match server::create_response_with_body(&request, || Full::new(Bytes::new()))
        {
            Ok(r) => r,
            Err(_) => return forbidden(),
        };
        let envelope = serde_json::to_vec(&serde_json::json!({ "code": code })).unwrap();
        match self
            .destination(&envelope, request.headers().contains_key("fly-replay-src"))
            .await
        {
            Ok(Some(machine)) => {
                let Ok(replay) = rollout::forward(request.headers(), machine) else {
                    return forbidden();
                };
                return Response::builder()
                    .status(Status::TEMPORARY_REDIRECT)
                    .header("fly-replay", replay)
                    .header("Cache-Control", "no-store")
                    .body(Full::new(Bytes::new()))
                    .unwrap();
            }
            Err(_) => {
                return Response::builder()
                    .status(FULL)
                    .body(Full::new(Bytes::new()))
                    .unwrap();
            }
            Ok(None) => {}
        }
        if let Some(release) = &self.release {
            response
                .headers_mut()
                .insert(OWNER_HEADER, release.machine.parse().unwrap());
        }
        let Ok(stream_permit) = self.push_slots.clone().try_acquire_owned() else {
            return Response::builder()
                .status(Status::SERVICE_UNAVAILABLE)
                .body(Full::new(Bytes::new()))
                .unwrap();
        };
        let compact = request
            .headers()
            .get(wire::HEADER)
            .is_some_and(|h| h == "1");
        let config = WebSocketConfig::default()
            .read_buffer_size(1024)
            // One bounded response, plus framing and control traffic. Each
            // send must flush within REQUEST_TIME before reading more changes.
            .write_buffer_size(1024)
            .max_write_buffer_size(RESPONSE_LIMIT + 1024)
            .max_message_size(Some(REQUEST_LIMIT))
            .max_frame_size(Some(REQUEST_LIMIT));
        let upgrade = hyper::upgrade::on(request);
        let server = self.clone();
        tokio::spawn(async move {
            let _permit = stream_permit;
            if let Ok(Ok(upgraded)) = timeout(REQUEST_TIME, upgrade).await {
                let ws = tokio_tungstenite::WebSocketStream::from_raw_socket(
                    TokioIo::new(upgraded),
                    tokio_tungstenite::tungstenite::protocol::Role::Server,
                    Some(config),
                )
                .await;
                let _ = server.stream_seat(ws, code, compact).await;
            }
        });
        response
    }

    async fn stream_seat(&self, mut ws: Socket, header_code: String, compact: bool) -> Option<()> {
        let first = timeout(REQUEST_TIME, ws.next()).await.ok()??.ok()?;
        let Message::Text(text) = first else {
            return None;
        };
        let key: Key = serde_json::from_str(&text).ok()?;
        if key.code != header_code {
            return None;
        }
        let mut shutdown = self.push_shutdown.subscribe();
        if *shutdown.borrow() {
            return None;
        }
        let (mut changes, _place) = {
            let mut rooms = self.rooms.lock().await;
            let room = rooms
                .get_mut(&key.code)
                .filter(|room| !room.ended() && !room.expired(self.now()))?;
            let seat = room.seat(&key).ok()?;
            if room.meta.pending[seat].is_some() {
                let _turn = room.turn.clone().try_lock_owned().ok()?;
                self.confirm(&key.code, room, seat).await.ok()?;
            }
            let place = room.listeners[seat].clone().try_acquire_owned().ok()?;
            (room.updates.subscribe(), place)
        };
        let mut cursor = Cursor {
            seq: compact.then_some(0),
            codec: wire::Codec::default(),
            last: None,
        };
        self.push_view(&key, &mut ws, &mut cursor).await?;
        let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + BEAT, BEAT);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut pending_ping: Option<(u64, tokio::time::Instant)> = None;
        loop {
            tokio::select! {
                changed = shutdown.changed() => { if changed.is_err() || *shutdown.borrow() { return None; } }
                event = changes.changed() => {
                    event.ok()?;
                    self.push_view(&key, &mut ws, &mut cursor).await?;
                }
                incoming = ws.next() => {
                    match incoming?.ok()? {
                        Message::Pong(bytes) => {
                            let nonce = pending_ping.take()?;
                            if bytes.as_ref() != nonce.0.to_be_bytes() { return None; }
                            // A busy observer may receive a continuous stream of moves and
                            // never need a recovery read. Only a verified reply counts as
                            // contact. Resolve expiry first via the same handler as HTTP.
                            if !self.heard(&key).await? {
                                Box::pin(self.handle_as(Request::Status { key: key.clone() }, None, None))
                                    .await.ok()?;
                            }
                        }
                        Message::Ping(_) => { timeout(REQUEST_TIME, ws.flush()).await.ok()?.ok()?; }
                        Message::Close(_) => return None,
                        _ => return None,
                    }
                }
                _ = ping.tick() => {
                    if pending_ping.is_some_and(|(_, sent)| sent.elapsed() > REQUEST_TIME) { return None; }
                    if pending_ping.is_none() {
                        let nonce = getrandom::u64().ok()?;
                        // Leaves with the beat, in one packet.
                        timeout(REQUEST_TIME, ws.feed(Message::Ping(nonce.to_be_bytes().to_vec().into()))).await.ok()?.ok()?;
                        pending_ping = Some((nonce, tokio::time::Instant::now()));
                    }
                    // Sent on a fixed beat whatever happens in the game, like
                    // the read it replaces, so it says nothing about the other seat.
                    self.push_beat(&key, &mut ws, &mut cursor).await?;
                }
            }
        }
    }

    /// Count a verified reply as contact without copying the room. False when
    /// the full handler has to decide, because the clock or lobby may change state.
    async fn heard(&self, key: &Key) -> Option<bool> {
        let mut rooms = self.rooms.lock().await;
        let room = rooms.get_mut(&key.code)?;
        let seat = room.seat(key).ok()?;
        // Record contact on the committed clock even during a slow save.
        // Only the writer may resolve an expiry while it holds the turn.
        Some(room.heard(seat, self.now()) || room.turn.try_lock().is_err())
    }

    async fn push_beat(&self, key: &Key, ws: &mut Socket, cursor: &mut Cursor) -> Option<()> {
        let body = {
            let mut rooms = self.rooms.lock().await;
            let room = rooms.get_mut(&key.code)?;
            let seat = room.seat(key).ok()?;
            // A lobby still reads its status, and the final position has its own push.
            if room.state.is_none() || room.ended() {
                drop(rooms);
                return timeout(REQUEST_TIME, ws.flush()).await.ok()?.ok();
            }
            room.at(self.now(), |room| {
                if let Some(seq) = &mut cursor.seq {
                    let body = wire::Beat {
                        seq: *seq,
                        beat: room.beat(seat),
                    };
                    *seq += 1;
                    serde_json::to_string(&body).ok()
                } else {
                    let position = room.streams[seat].latest().ok()?;
                    let status = room.brief(seat);
                    let status = room.full(seat, &status).ok()?;
                    Some(frame(position.as_deref(), &status))
                }
            })?
        };
        if body.len() > RESPONSE_LIMIT {
            return None;
        }
        timeout(REQUEST_TIME, ws.send(Message::Text(body.into())))
            .await
            .ok()?
            .ok()
    }

    async fn push_view(&self, key: &Key, ws: &mut Socket, cursor: &mut Cursor) -> Option<()> {
        // Only compare committed, authenticated views. The other seat's
        // revisions and the private engine step never enter this cursor.
        let (message, ended) = {
            let mut rooms = self.rooms.lock().await;
            let now = self.now();
            let room = rooms.get_mut(&key.code).filter(|r| !r.expired(now))?;
            let seat = room.seat(key).ok()?;
            let revision = room.streams[seat].frames.last().map(|p| p.revision);
            let mut status = room.brief(seat);
            let lines = room.streams[seat].lines.len();
            if cursor.unchanged(revision, lines, &status) {
                return Some(());
            }
            let message = if let Some(seq) = &mut cursor.seq {
                let from = cursor.last.as_ref().map_or(0, |(_, n, _)| *n);
                if status.started {
                    let added = room.streams[seat].lines.get(from..)?;
                    status.match_log = Some(added.iter().map(|line| line.1.clone()).collect());
                }
                let change = wire::Change {
                    seq: *seq,
                    from,
                    position: room.streams[seat].frames.last().map(Arc::as_ref),
                    status,
                };
                let bytes = serde_json::to_vec(&change).ok()?;
                status = change.status;
                status.match_log = None;
                *seq += 1;
                Message::Binary(cursor.codec.encode(&bytes)?.into())
            } else {
                let position = room.streams[seat].latest().ok()?;
                let body = frame(position.as_deref(), &room.full(seat, &status).ok()?);
                if body.len() > RESPONSE_LIMIT {
                    return None;
                }
                Message::Text(body.into())
            };
            cursor.last = Some((revision, lines, status));
            (message, room.ended())
        };
        timeout(REQUEST_TIME, ws.send(message)).await.ok()?.ok()?;
        (!ended).then_some(())
    }
}
