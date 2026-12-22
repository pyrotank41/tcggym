//! A waiting entry reserves the next vacant room for a bounded retry window.
//! Joining an existing room consumes its already reserved second seat.
use super::*;
use std::collections::VecDeque;

fn available_kb() -> Option<u64> {
    std::fs::read_to_string("/proc/meminfo")
        .ok()?
        .lines()
        .find_map(|l| {
            l.strip_prefix("MemAvailable:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
}
// Leave room for reconnects and pending saves on a 256 MiB referee.
// Measured at admission and when reporting vacancies to the fleet.
pub(super) fn pressure() -> bool {
    low_memory(available_kb())
}

fn low_memory(available: Option<u64>) -> bool {
    available.is_some_and(|kb| kb < 48 * 1024)
}

#[test]
fn memory_headroom_is_independent_of_cpu_and_room_count() {
    assert!(low_memory(Some(22 * 1024)));
    assert!(low_memory(Some(48 * 1024 - 1)));
    assert!(!low_memory(Some(48 * 1024)));
    assert!(!low_memory(None));
}

/// Games any machine may run whatever its CPU allowance says.
const SPARE_ROOMS: usize = 50;
/// How long the games in progress should keep full speed if no more start.
const HORIZON: f64 = 1800.;
/// Games cost more as their history grows, so expect more than they use now.
const AGEING: f64 = 1.5;
/// Seconds of processor time a host lets an idle machine save up, and gives a new one.
const SAVED: (f64, f64) = (500., 5.);

/// A shared processor may be busy only for `share` of the time. What it leaves
/// unused is saved for busy spells. Spending all of it slows every game to a
/// crawl, so new games wait while the ones in progress still have enough.
#[derive(Default)]
pub(super) struct Allowance {
    share: f64,
    saved: f64,
    usage: f64,
    ticks: Option<u64>,
}
impl Allowance {
    /// `TCGGYM_CPU_SHARE`: the part of one core the host always grants, such as
    /// 0.0625. Without it only the room limit and withheld time hold games back.
    pub fn from_env() -> Self {
        let share = std::env::var("TCGGYM_CPU_SHARE").ok();
        Self::new(share.and_then(|v| v.parse().ok()).unwrap_or_default())
    }
    fn new(share: f64) -> Self {
        Self {
            share: if share > 0. { share } else { 0. },
            saved: SAVED.1,
            ..Self::default()
        }
    }
    /// Take the busy time so far, in hundredths of a second. True when the
    /// saved time would run out within the horizon as the present games age.
    pub fn short(&mut self, ticks: Option<u64>, elapsed: Duration, rooms: usize) -> bool {
        let (Some(now), dt) = (ticks, elapsed.as_secs_f64()) else {
            return false;
        };
        let Some(before) = self.ticks.replace(now) else {
            return false;
        };
        if self.share == 0. || dt <= 0. {
            return false;
        }
        let used = now.saturating_sub(before) as f64 / 100. / dt;
        self.usage += (used - self.usage) * (dt / 30.).min(1.);
        self.saved = (self.saved + (self.share - used) * dt).clamp(0., SAVED.0);
        rooms >= SPARE_ROOMS && (self.usage * AGEING - self.share) * HORIZON > self.saved
    }
    pub fn saved(&self) -> u64 {
        self.saved as u64
    }
}

#[derive(Default)]
pub(super) struct Line(VecDeque<(String, u64)>);

impl Line {
    pub fn ahead(&mut self, id: &str, now: u64) -> usize {
        self.0.retain(|(_, deadline)| *deadline > now);
        self.0
            .iter()
            .position(|(player, _)| player == id)
            .unwrap_or(self.0.len())
    }

    pub fn offer(&mut self, id: &str, now: u64, vacancies: usize) -> Result<()> {
        self.0.retain(|(_, deadline)| *deadline > now);
        let spot = self.0.iter().position(|(player, _)| player == id);
        if spot.unwrap_or(self.0.len()) < vacancies {
            if let Some(i) = spot {
                self.0.remove(i);
            }
            return Ok(());
        }
        if let Some(i) = spot {
            self.0[i].1 = now + 90_000;
        } else if self.0.len() < 500 {
            self.0.push_back((id.to_owned(), now + 90_000));
        } else {
            return Err(super::alerts::busy(super::alerts::Kind::Queue));
        }
        super::alerts::note(super::alerts::Kind::Queue);
        Err(Status::TOO_EARLY)
    }
}

#[derive(Default)]
pub(super) struct Metrics {
    writes: Vec<u64>,
    failures: u64,
    pub peak: usize,
    pub requests: usize,
    pub rejected: usize,
}
impl Metrics {
    pub fn write(&mut self, start: Instant, ok: bool) {
        super::alerts::write(start.elapsed(), ok);
        if !ok {
            self.failures += 1;
        }
        if self.writes.len() < 8192 {
            self.writes.push(start.elapsed().as_micros() as u64);
        }
    }
    pub fn report(&mut self, rooms: usize, cpu_saved: u64) {
        self.writes.sort_unstable();
        let n = self.writes.len();
        let pct = |p: usize| {
            self.writes
                .get(n.saturating_sub(1) * p / 100)
                .copied()
                .unwrap_or_default()
        };
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        let cpu = read("/proc/stat")
            .lines()
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .skip(1)
            .take(8)
            .enumerate()
            .filter(|(i, _)| !matches!(i, 3 | 4))
            .filter_map(|(_, v)| v.parse::<u64>().ok())
            .sum::<u64>();
        let available = available_kb().unwrap_or_default();
        let rss = read("/proc/self/status")
            .lines()
            .find_map(|l| {
                l.strip_prefix("VmRSS:")?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
            .unwrap_or_default();
        println!(
            "capacity rooms={rooms} connections_peak={} requests={} rejected={} writes={n} db_errors={} db_p50_us={} db_p95_us={} db_p99_us={} cpu_busy_ticks={cpu} cpu_saved_s={cpu_saved} available_kb={available} rss_kb={rss}",
            self.peak,
            self.requests,
            self.rejected,
            self.failures,
            pct(50),
            pct(95),
            pct(99)
        );
        *self = Self::default();
    }
}
#[test]
fn waiting_order_retries_and_expiry() {
    let mut line = Line::default();
    assert!(line.offer("a", 0, 0).is_err());
    assert!(line.offer("b", 1, 0).is_err());
    assert!(line.offer("b", 2, 1).is_err());
    assert!(line.offer("a", 3, 1).is_ok());
    assert!(line.offer("c", 4, 1).is_err());
    assert!(line.offer("c", 90_003, 1).is_ok());
}
#[test]
fn new_games_wait_before_the_cpu_allowance_runs_out() {
    let five = Duration::from_secs(5);
    // Ticks of a machine that is busy for `percent` of each second.
    let run = |a: &mut Allowance, t: &mut u64, percent: u64, seconds: u64, rooms: usize| {
        (0..seconds / 5).fold(false, |_, _| {
            *t += percent * 5;
            a.short(Some(*t), five, rooms)
        })
    };
    let (mut a, mut t) = (Allowance::new(0.0625), 0);
    a.short(Some(0), five, 0);
    // A new machine has little saved, so a big rush waits but a few games never do.
    assert!(run(&mut a, &mut t, 30, 60, 300));
    assert!(!run(&mut a, &mut t, 30, 5, SPARE_ROOMS - 1));
    // Rested, it takes the same rush at once and holds back while enough is left.
    assert!(!run(&mut a, &mut t, 1, 12_000, 0));
    assert_eq!(a.saved(), 500);
    assert!(!run(&mut a, &mut t, 20, 300, 800));
    assert!(run(&mut a, &mut t, 20, 300, 800));
    assert!(a.saved() > 300);
    // Games end, usage falls below the share, and the line moves again.
    assert!(!run(&mut a, &mut t, 5, 120, 100));
    // Hosts without a stated share are not guessed at.
    let mut plain = Allowance::new(0.);
    assert!(!run(&mut plain, &mut 0, 100, 600, 900));
}
