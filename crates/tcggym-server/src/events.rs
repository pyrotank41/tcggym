//! One lazy, read-only change stream per native seat. The existing HTTP client
//! owns TLS, endpoint validation, proxy policy and the redirect prohibition.
use super::{CLOCK_HEADER, ClockBeat, Key, Position, RESPONSE_LIMIT, RoomStatus, Seat};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, timeout},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message, Utf8Bytes,
        handshake::{client::generate_key, derive_accept_key},
        protocol::{Role, WebSocketConfig},
    },
};

struct Socket {
    stream: WebSocketStream<reqwest::Upgraded>,
    /// The last full update as received. The referee then repeats only the clock.
    last: Option<Utf8Bytes>,
}
const HEARTBEAT: Duration = Duration::from_millis(2300);

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatUpdate {
    pub status: RoomStatus,
    pub position: Option<Position>,
}

#[derive(Clone)]
pub struct RoomEvents(mpsc::Sender<oneshot::Sender<Option<SeatUpdate>>>);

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
        let (tx, rx) = oneshot::channel();
        self.0.try_send(tx).ok()?;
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
        .header(CLOCK_HEADER, "1")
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
    let mut stream = Socket { stream, last: None };
    stream
        .stream
        .send(Message::Text(serde_json::to_string(key).ok()?.into()))
        .await
        .ok()?;
    let first = receive(&mut stream).await?;
    super::affinity::remember(&owner, endpoint, &key.code);
    Some((stream, first))
}

async fn receive(socket: &mut Socket) -> Option<SeatUpdate> {
    loop {
        match socket.stream.next().await {
            Some(Ok(Message::Text(text))) => {
                if let Ok(beat) = serde_json::from_str::<ClockBeat>(&text) {
                    let mut update: SeatUpdate = serde_json::from_str(socket.last.as_ref()?).ok()?;
                    beat.apply(&mut update.status);
                    return Some(update);
                }
                let update = serde_json::from_str(&text).ok()?;
                socket.last = Some(text);
                return Some(update);
            }
            // tungstenite queues the pong on read and flushes on the next read.
            Some(Ok(Message::Ping(_))) => continue,
            _ => return None,
        }
    }
}

async fn listen(
    client: reqwest::Client,
    url: String,
    key: Key,
    mut requests: mpsc::Receiver<oneshot::Sender<Option<SeatUpdate>>>,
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
        let Some(reply) = request else { return };
        if reply.is_closed() {
            continue;
        }
        let update = if let Some(stream) = &mut socket {
            match timeout(HEARTBEAT, receive(stream)).await {
                Ok(Some(update)) => Some(update),
                Ok(None) => {
                    socket = None;
                    retry = Instant::now() + Duration::from_secs(3);
                    None
                }
                Err(_) => None,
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
