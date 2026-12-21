//! Portable, read-only room replays. Files contain recorded views, so opening
//! one never needs credentials, an engine simulation or the original deal.
use super::*;
use serde_json::{Value, value::RawValue};
use sha2::{Digest, Sha256};

pub const MAX_BYTES: usize = 128 * 1024 * 1024;
pub const INVALID_FILE: &str =
    "This online replay is damaged or incomplete. Download another copy.";
const KIND: &str = "tcggym-online";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    kind: String,
    version: u8,
    sha256: String,
    #[serde(borrow)]
    data: &'a RawValue,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Details {
    pub manifest: Manifest,
    pub timer: Timer,
    pub finished_at: String,
    pub result: Value,
    pub seat: usize,
    // Generic board labels for use when the matching catalog is unavailable.
    pub board: Value,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Replay<T = Vec<Vec<Position>>> {
    pub details: Details,
    pub(crate) views: T,
}

impl Replay {
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err(INVALID_FILE.into());
        }
        let file: Envelope = serde_json::from_slice(bytes).map_err(|_| INVALID_FILE)?;
        if file.kind != KIND || !matches!(file.version, 1 | 2) {
            return Err("This online replay format is not supported by this app.".into());
        }
        if format!("{:x}", Sha256::digest(file.data.get().as_bytes())) != file.sha256 {
            return Err(INVALID_FILE.into());
        }
        let replay: Self = serde_json::from_str(file.data.get()).map_err(|_| INVALID_FILE)?;
        let d = &replay.details;
        let practice = d.board["rewind_enabled"] == true;
        if practice != (file.version == 2)
            || (practice && d.board["rewound"].as_u64().is_none())
        {
            return Err(INVALID_FILE.into());
        }
        let n = replay.views.first().map_or(0, Vec::len);
        if d.seat > 1
            || !(1..=2).contains(&replay.views.len())
            || n == 0
            || d.result.get("winner").is_none()
            || d.result.get("reason").is_none()
            || d.board["pack_id"] != d.manifest.pack
            || d.manifest.protocol != PROTOCOL
            || d.manifest.pack_version.is_empty()
            || d.board["pack_version"] != d.manifest.pack_version
            || d.board["players"] != 2
            || d.board["ruleset_id"] != d.manifest.ruleset
            || d.board["ruleset_version"] != d.manifest.rules_version
            || !d.board["roles"].is_object()
            || !d.board["zones"].is_array()
            || !d.board["cards"].as_array().is_some_and(Vec::is_empty)
            || !d.board["decks"].as_array().is_some_and(Vec::is_empty)
            || !d.board["layout"].is_null()
            || !d.board["art_source"].is_null()
        {
            return Err(INVALID_FILE.into());
        }
        for (i, stream) in replay.views.iter().enumerate() {
            let seat = if replay.both_sides() { i } else { d.seat };
            if stream.len() != n {
                return Err(INVALID_FILE.into());
            }
            let last = stream.last().ok_or(INVALID_FILE)?;
            let result = match (
                &last.timeout,
                last.conceded_by,
                &last.observation.view.result,
            ) {
                (Some(timeout), None, None) => serde_json::json!(timeout),
                (None, Some(seat @ 0..=1), None)
                    if matches!(d.result["reason"].as_str(), Some("conceded" | "abandoned")) =>
                {
                    serde_json::json!({"winner":1-seat,"reason":d.result["reason"]})
                }
                (None, None, Some(end)) => serde_json::json!(end),
                _ => return Err(INVALID_FILE.into()),
            };
            if result != d.result {
                return Err(INVALID_FILE.into());
            }
            for (step, pos) in stream.iter().enumerate() {
                let o = &pos.observation;
                if pos.revision != step as u64
                    || pos.finished() != (step + 1 == n)
                    || o.pack_id != d.manifest.pack
                    || o.pack_version != d.board["pack_version"]
                    || o.ruleset_id != d.manifest.ruleset
                    || o.ruleset_version != d.manifest.rules_version
                    || o.view.viewer != seat
                    || o.view.players.len() != 2
                    || o.decks.len() != 2
                    || o.view.players.iter().enumerate().any(|(i, p)| p.seat != i)
                    || (!replay.both_sides() && o.decks[1 - seat].is_some())
                    || (pos.final_zones.is_some() && (!pos.finished()
                        || (!replay.both_sides() && pos.post_game_reveal.is_none())))
                    || (pos.post_game_reveal.is_some() && (!pos.finished() || replay.both_sides()))
                {
                    return Err(INVALID_FILE.into());
                }
            }
        }
        Ok(replay)
    }

    /// The same anchors as the views in this file, including for a personal download.
    pub fn messages(&self) -> Result<Vec<Annotation>, String> {
        self.details
            .board
            .get("messages")
            .map(|v| serde_json::from_value(v.clone()).map_err(|_| INVALID_FILE.to_string()))
            .unwrap_or_else(|| Ok(Vec::new()))
    }

    pub fn match_log(&self, seat: usize) -> Result<Option<Vec<MatchLine>>, String> {
        self.frame(0, seat)?;
        let index = if self.both_sides() { seat } else { 0 };
        self.details
            .board
            .get("match_logs")
            .map(|logs| {
                serde_json::from_value(logs[index].clone()).map_err(|_| INVALID_FILE.to_string())
            })
            .transpose()
    }

    pub fn pack_id(&self) -> &str {
        &self.details.manifest.pack
    }
    pub fn steps(&self) -> usize {
        self.views[0].len() - 1
    }
    pub fn both_sides(&self) -> bool {
        self.views.len() == 2
    }
    pub fn frame(&self, step: usize, seat: usize) -> Result<&Position, String> {
        let index = if self.both_sides() {
            seat
        } else if seat == self.details.seat {
            0
        } else {
            return Err("This replay contains only your seat.".into());
        };
        self.views
            .get(index)
            .and_then(|v| v.get(step))
            .ok_or_else(|| INVALID_FILE.into())
    }
}

#[cfg(feature = "host")]
impl<T: Serialize> Replay<T> {
    pub(crate) fn encode(&self) -> Result<String, String> {
        let data = serde_json::value::to_raw_value(self).map_err(|_| INVALID_FILE)?;
        if data.get().len() > MAX_BYTES {
            return Err(INVALID_FILE.into());
        }
        let file = Envelope {
            kind: KIND.into(),
            version: if self.details.board["rewind_enabled"] == true {
                2
            } else {
                1
            },
            sha256: format!("{:x}", Sha256::digest(data.get().as_bytes())),
            data: &data,
        };
        let text = serde_json::to_string(&file).map_err(|_| INVALID_FILE)?;
        if text.len() > MAX_BYTES {
            return Err(INVALID_FILE.into());
        }
        Ok(text)
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Chunk {
    pub text: String,
    pub total_bytes: usize,
}

#[cfg(feature = "host")]
pub(crate) fn chunk(text: &str, offset: usize) -> Option<Chunk> {
    if offset >= text.len() || !text.is_char_boundary(offset) {
        return None;
    }
    // Re-escaping JSON for transport at most doubles the bytes.
    let end = text.floor_char_boundary((offset + RESPONSE_LIMIT / 2 - 128).min(text.len()));
    Some(Chunk {
        text: text[offset..end].to_owned(),
        total_bytes: text.len(),
    })
}

pub async fn history(
    address: &str,
    access: &str,
    before: Option<String>,
) -> Result<Vec<Value>, String> {
    let (client, url) = connection(address)?;
    with_access(&client, &url, Request::History { before }, Some(access)).await
}

pub async fn fetch(address: &str, access: &str, code: &str) -> Result<Vec<u8>, String> {
    let (client, url) = connection(address)?;
    fetch_record(&client, &url, access, code).await
}

impl Seat {
    /// Use the referee address and match code from this admission.
    pub async fn download_finished(&self, access: &str) -> Result<Vec<u8>, String> {
        // A local seat may predate sign-in. Never forward account access to it.
        self.hosted_channel()?;
        fetch_record(&self.client, &self.endpoint, access, self.code()).await
    }
}

async fn fetch_record(client: &reqwest::Client, url: &str, access: &str, code: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut size = None;
    loop {
        let part: Chunk = with_access(
            client,
            url,
            Request::Download {
                code: code.to_owned(),
                offset: bytes.len(),
            },
            Some(access),
        )
        .await?;
        if part.text.is_empty()
            || part.total_bytes > MAX_BYTES
            || *size.get_or_insert(part.total_bytes) != part.total_bytes
            || bytes.len() + part.text.len() > part.total_bytes
        {
            return Err(INVALID_FILE.into());
        }
        bytes.extend_from_slice(part.text.as_bytes());
        if bytes.len() == part.total_bytes {
            Replay::open(&bytes)?;
            return Ok(bytes);
        }
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn chunks_round_trip_multibyte_text_and_stay_within_the_wire_limit() {
    let text = format!(
        "{}♠{}",
        "a".repeat(RESPONSE_LIMIT / 2 - 129),
        r#""\""#.repeat(RESPONSE_LIMIT / 4)
    );
    let mut received = String::new();
    while received.len() < text.len() {
        let part = chunk(&text, received.len()).unwrap();
        let bytes = serde_json::to_vec(&part).unwrap();
        assert!(bytes.len() <= RESPONSE_LIMIT);
        let part: Chunk = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(part.total_bytes, text.len());
        received.push_str(&part.text);
    }
    assert_eq!(received, text);
    assert!(chunk(&text, text.len()).is_none());
    assert!(chunk(&text, RESPONSE_LIMIT / 2 - 128).is_none());
}
