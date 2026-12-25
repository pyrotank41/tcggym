//! One lazy, read-only change stream per native seat. The existing HTTP client
//! owns TLS, endpoint validation, proxy policy and the redirect prohibition.
use super::{Key, Position, RESPONSE_LIMIT, RoomStatus, Seat, wire};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, timeout},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::{client::generate_key, derive_accept_key},
        protocol::{Role, WebSocketConfig},
    },
};

struct Socket {
    stream: WebSocketStream<reqwest::Upgraded>,
    view: View,
    heard: Instant,
}
const HEARTBEAT: Duration = Duration::from_millis(2300);

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatUpdate {
    pub status: RoomStatus,
    pub position: Option<Position>,
}

#[derive(Default)]
pub(super) struct View {
    seq: u64,
    codec: wire::Codec,
    last: Option<SeatUpdate>,
    log_bytes: usize,
}

impl View {
    pub(super) fn apply(&mut self, message: Message) -> Option<SeatUpdate> {
        match message {
            // Older referees ignore the upgrade header and send full JSON.
            Message::Text(text) if self.seq == 0 => return serde_json::from_str(&text).ok(),
            Message::Text(text) => {
                let wire::Beat { seq, beat } = serde_json::from_str(&text).ok()?;
                if seq != self.seq {
                    return None;
                }
                beat.apply(&mut self.last.as_mut()?.status);
            }
            Message::Binary(data) => {
                let bytes = self.codec.decode(&data)?;
                let wire::Change {
                    seq,
                    from,
                    position,
                    mut status,
                } = serde_json::from_slice::<wire::Change<Position>>(&bytes).ok()?;
                if seq != self.seq
                    || bytes.len() + self.log_bytes > RESPONSE_LIMIT
                    || status.started != position.is_some()
                    || status.started != status.match_log.is_some()
                {
                    return None;
                }
                let mut lines = self
                    .last
                    .as_mut()
                    .and_then(|v| v.status.match_log.take())
                    .unwrap_or_default();
                if from != lines.len() {
                    return None;
                }
                if let Some(added) = &mut status.match_log {
                    self.log_bytes += serde_json::to_vec(&added).ok()?.len() - 2
                        + usize::from(from != 0 && !added.is_empty());
                    lines.append(added);
                    *added = lines;
                }
                self.last = Some(SeatUpdate { status, position });
            }
            _ => return None,
        }
        self.seq = self.seq.checked_add(1)?;
        self.last.clone()
    }
}

struct Wait {
    revision: Option<u64>,
    reply: oneshot::Sender<Option<SeatUpdate>>,
}

#[derive(Clone)]
pub struct RoomEvents(mpsc::Sender<Wait>);

impl Seat {
    /// Clone under the room registry lock, then release the lock before waiting.
    pub fn events(&self) -> RoomEvents {
        self.events
            .get_or_init(|| {
                let (tx, rx) = mpsc::channel(1);
                tokio::spawn(listen(
                    self.client.clone(),
                    format!("{}/events", self.endpoint),
                    self.admission.key.clone(),
                    rx,
                ));
                RoomEvents(tx)
            })
            .clone()
    }
}

impl RoomEvents {
    pub async fn wait(&self) -> Option<SeatUpdate> {
        self.next(None).await
    }

    pub(super) async fn next(&self, revision: Option<u64>) -> Option<SeatUpdate> {
        let (reply, rx) = oneshot::channel();
        self.0.try_send(Wait { revision, reply }).ok()?;
        rx.await.ok()?
    }
}

impl Seat {
    /// Reject stale connections and validate the exact same seat and manifest as HTTP.
    pub fn validate_update(
        &self,
        events: &RoomEvents,
        mut update: SeatUpdate,
    ) -> Option<SeatUpdate> {
        if !events.0.same_channel(&self.events.get()?.0)
            || update.status.manifest != self.manifest
            || update.status.started != update.position.is_some()
        {
            return None;
        }
        update.position = update.position.map(|p| self.check(p)).transpose().ok()?;
        Some(update)
    }
}

async fn subscribe(client: &reqwest::Client, url: &str, key: &Key) -> Option<(Socket, SeatUpdate)> {
    let nonce = generate_key();
    let endpoint = url.strip_suffix("/events")?;
    let response = super::affinity::prefer(client.get(url), endpoint, &key.code)
        .version(reqwest::Version::HTTP_11)
        .header("connection", "upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", &nonce)
        .header("x-tcggym-room", &key.code)
        .header(wire::HEADER, "1")
        .send()
        .await
        .ok()?;
    let headers = response.headers();
    if response.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS
        || !headers
            .get("upgrade")?
            .as_bytes()
            .eq_ignore_ascii_case(b"websocket")
        || !headers
            .get("connection")?
            .to_str()
            .ok()?
            .split(',')
            .any(|v| v.trim().eq_ignore_ascii_case("upgrade"))
        || headers.get("sec-websocket-accept")?.as_bytes()
            != derive_accept_key(nonce.as_bytes()).as_bytes()
        || headers.contains_key("sec-websocket-protocol")
        || headers.contains_key("sec-websocket-extensions")
    {
        return None;
    }
    let owner = headers.clone();
    let config = WebSocketConfig::default()
        .read_buffer_size(1024)
        .write_buffer_size(0)
        .max_frame_size(Some(RESPONSE_LIMIT))
        .max_message_size(Some(RESPONSE_LIMIT));
    let stream = WebSocketStream::from_raw_socket(
        response.upgrade().await.ok()?,
        Role::Client,
        Some(config),
    )
    .await;
    let mut stream = Socket {
        stream,
        view: View::default(),
        heard: Instant::now(),
    };
    stream
        .stream
        .send(Message::Text(serde_json::to_string(key).ok()?.into()))
        .await
        .ok()?;
    let first = receive(&mut stream, None).await?;
    super::affinity::remember(&owner, endpoint, &key.code);
    Some((stream, first))
}

// A wait already in progress can consume a move before its HTTP reply
// arrives. In that case return the exact same view to the move caller.
async fn receive(socket: &mut Socket, revision: Option<u64>) -> Option<SeatUpdate> {
    if let Some(want) = revision
        && let Some(last) = &socket.view.last
        && last.position.as_ref().is_some_and(|p| p.revision >= want)
    {
        return Some(last.clone());
    }
    loop {
        let message = socket.stream.next().await?.ok()?;
        socket.heard = Instant::now();
        // tungstenite queues the pong on read and flushes on the next read.
        if message.is_ping() {
            continue;
        }
        let update = socket.view.apply(message)?;
        if revision.is_none_or(|r| update.position.as_ref().is_some_and(|p| p.revision >= r)) {
            return Some(update);
        }
    }
}

async fn listen(
    client: reqwest::Client,
    url: String,
    key: Key,
    mut requests: mpsc::Receiver<Wait>,
) {
    let mut socket = None;
    let mut retry = Instant::now();
    loop {
        // Drop an idle socket between games even if the seat is kept for replays.
        let request = if socket.is_some() {
            match timeout(Duration::from_secs(6), requests.recv()).await {
                Ok(next) => next,
                Err(_) => {
                    socket = None;
                    continue;
                }
            }
        } else {
            requests.recv().await
        };
        let Some(Wait { revision, reply }) = request else {
            return;
        };
        if reply.is_closed() {
            continue;
        }
        let update = if let Some(stream) = &mut socket {
            match timeout(HEARTBEAT, receive(stream, revision)).await {
                Ok(Some(update)) => Some(update),
                // A quiet lobby sends pings without a board. A silent network
                // sends neither. Discard its socket before the next read.
                Err(_) if stream.heard.elapsed() < HEARTBEAT => None,
                Ok(None) | Err(_) => {
                    socket = None;
                    retry = Instant::now();
                    None
                }
            }
        } else if Instant::now() >= retry {
            match timeout(Duration::from_millis(750), subscribe(&client, &url, &key)).await {
                Ok(Some((next, update))) => {
                    socket = Some(next);
                    Some(update)
                }
                _ => {
                    retry = Instant::now() + Duration::from_secs(30);
                    None
                }
            }
        } else {
            None
        };
        if update
            .as_ref()
            .is_none_or(|u| u.position.as_ref().is_some_and(Position::finished))
        {
            super::affinity::forget(url.trim_end_matches("/events"), &key.code);
        }
        let _ = reply.send(update);
    }
}
