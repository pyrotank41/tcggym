//! Simple abuse limits for open sign-up, on top of the global request budget,
//! the room limit and Supabase Auth's own sign-in limits.
use super::*;
use std::sync::LazyLock;

/// Sign-in-checked requests (enter, rematch, history, replays, program lists)
/// per client address per minute. Moves, reads and status polls are not
/// counted, so a busy venue sharing one address keeps playing.
pub const PER_IP_PER_MINUTE: u32 = 120;
pub const PER_PROGRAM_PER_MINUTE: u32 = 600;
/// Unfinished rooms one person may hold before creating another.
/// Registered program accounts are exempt.
pub const OPEN_ROOMS_PER_ACCOUNT: usize = 3;
const WINDOW_MS: u64 = 60_000;
const TRACKED: usize = 8192;

#[derive(Default)]
struct Window<const MAX: u32>(HashMap<String, (u64, u32)>);

impl<const MAX: u32> Window<MAX> {
    fn take(&mut self, key: &str, now: u64) -> Result<()> {
        if self.0.len() >= TRACKED && !self.0.contains_key(key) {
            self.0
                .retain(|_, (start, _)| now.saturating_sub(*start) < WINDOW_MS);
            if self.0.len() >= TRACKED {
                return Err(alerts::busy(alerts::Kind::Connections));
            }
        }
        let entry = self.0.entry(key.to_owned()).or_insert((now, 0));
        if now.saturating_sub(entry.0) >= WINDOW_MS {
            *entry = (now, 0);
        }
        if entry.1 >= MAX {
            return Err(Status::TOO_MANY_REQUESTS);
        }
        entry.1 += 1;
        Ok(())
    }
}

type Addresses = Window<PER_IP_PER_MINUTE>;
static FAILED: LazyLock<Mutex<Addresses>> = LazyLock::new(Default::default);
static PEOPLE: LazyLock<Mutex<Addresses>> = LazyLock::new(Default::default);
static PROGRAMS: LazyLock<Mutex<Window<PER_PROGRAM_PER_MINUTE>>> = LazyLock::new(Default::default);

/// Reserve an attempt before contacting the account service. Only failed
/// sign-ins consume this budget. Successful requests pay their own rate below.
pub(super) struct Attempt<'a> {
    address: Option<&'a str>,
    now: u64,
}

impl<'a> Attempt<'a> {
    pub fn start(headers: &'a hyper::HeaderMap, now: u64) -> Result<Self> {
        let address = headers
            .get("fly-client-ip")
            .and_then(|h| h.to_str().ok())
            .filter(|s| !s.is_empty() && s.len() <= 64);
        if let Some(ip) = address {
            FAILED.lock().map_err(|_| FULL)?.take(ip, now)?;
        }
        Ok(Self { address, now })
    }

    pub fn verified(self, program_account: Option<&str>) -> Result<()> {
        if let Some(ip) = self.address
            && let Some((start, count)) = FAILED.lock().map_err(|_| FULL)?.0.get_mut(ip)
            && *start <= self.now
        {
            *count = count.saturating_sub(1);
        }
        if let Some(account) = program_account {
            PROGRAMS.lock().map_err(|_| FULL)?.take(account, self.now)
        } else if let Some(ip) = self.address {
            PEOPLE.lock().map_err(|_| FULL)?.take(ip, self.now)
        } else {
            Ok(())
        }
    }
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
    let mut ips = Addresses::default();
    for _ in 0..PER_IP_PER_MINUTE {
        ips.take("a", 0).unwrap();
    }
    assert_eq!(ips.take("a", 10), Err(Status::TOO_MANY_REQUESTS));
    ips.take("b", 10).unwrap();
    ips.take("a", WINDOW_MS).unwrap();
}
