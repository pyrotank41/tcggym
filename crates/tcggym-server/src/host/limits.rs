//! Simple abuse limits for open sign-up, on top of the global request budget,
//! the room limit and Supabase Auth's own sign-in limits.
use super::*;
use std::sync::LazyLock;

/// Sign-in-checked requests (enter, rematch, history, replays, program lists)
/// per client address per minute. Moves, reads and status polls are not
/// counted, so a busy venue sharing one address keeps playing.
pub const PER_IP_PER_MINUTE: u32 = 120;
/// Unfinished rooms one person may hold before creating another.
/// Registered program accounts are exempt.
pub const OPEN_ROOMS_PER_ACCOUNT: usize = 3;
const WINDOW_MS: u64 = 60_000;
const TRACKED: usize = 8192;

#[derive(Default)]
pub(super) struct PerIp(HashMap<String, (u64, u32)>);

impl PerIp {
    pub fn take(&mut self, ip: &str, now: u64) -> Result<()> {
        if self.0.len() >= TRACKED && !self.0.contains_key(ip) {
            self.0
                .retain(|_, (start, _)| now.saturating_sub(*start) < WINDOW_MS);
            if self.0.len() >= TRACKED {
                return Err(alerts::busy(alerts::Kind::Connections));
            }
        }
        let entry = self.0.entry(ip.to_owned()).or_insert((now, 0));
        if now.saturating_sub(entry.0) >= WINDOW_MS {
            *entry = (now, 0);
        }
        entry.1 += 1;
        if entry.1 > PER_IP_PER_MINUTE {
            return Err(Status::TOO_MANY_REQUESTS);
        }
        Ok(())
    }
}

static PER_IP: LazyLock<Mutex<PerIp>> = LazyLock::new(Default::default);

/// Fly's proxy sets Fly-Client-IP. Requests without it (local rooms and tests)
/// are not limited by address.
pub(super) fn per_ip(headers: &hyper::HeaderMap, now: u64) -> Result<()> {
    let Some(ip) = headers
        .get("fly-client-ip")
        .and_then(|h| h.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 64)
    else {
        return Ok(());
    };
    PER_IP.lock().map_err(|_| FULL)?.take(ip, now)
}

/// Refuse a new room when this person already holds too many unfinished ones.
pub(super) fn open_rooms(rooms: &HashMap<String, Room>, member: &Member, now: u64) -> Result<()> {
    let Some(owner) = member.owner.as_deref() else {
        return Ok(());
    };
    if member.program_id.is_some() {
        return Ok(());
    }
    let held = rooms
        .values()
        .filter(|r| !r.ended() && !r.expired(now))
        .filter(|r| {
            r.meta
                .members
                .iter()
                .flatten()
                .any(|m| m.owner.as_deref() == Some(owner))
        })
        .count();
    if held >= OPEN_ROOMS_PER_ACCOUNT {
        return Err(Status::TOO_MANY_REQUESTS);
    }
    Ok(())
}

#[test]
fn per_ip_window_resets_and_addresses_are_independent() {
    let mut ips = PerIp::default();
    for _ in 0..PER_IP_PER_MINUTE {
        ips.take("a", 0).unwrap();
    }
    assert_eq!(ips.take("a", 10), Err(Status::TOO_MANY_REQUESTS));
    ips.take("b", 10).unwrap();
    ips.take("a", WINDOW_MS).unwrap();
}
