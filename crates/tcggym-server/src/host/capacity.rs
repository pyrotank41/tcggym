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
pub(super) fn pressure() -> bool {
    available_kb().is_some_and(|kb| kb < 48 * 1024)
}

#[derive(Default)]
pub(super) struct Line(VecDeque<(String, u64)>);

impl Line {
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
        } else if self.0.len() < 50 {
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
    pub fn report(&mut self, rooms: usize) {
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
            "capacity rooms={rooms} connections_peak={} requests={} rejected={} writes={n} db_errors={} db_p50_us={} db_p95_us={} db_p99_us={} cpu_busy_ticks={cpu} available_kb={available} rss_kb={rss}",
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
