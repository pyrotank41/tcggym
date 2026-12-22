//! Developer alerts for capacity and trouble on the hosted referee.
//!
//! Hooks on the request path only bump atomic counters. A background task
//! reads them every few seconds, decides what to report, and hands each notice
//! to its own task with a timeout. Game traffic never waits on a sink.
//!
//! Notices carry counts, timings and the machine ID only: never player IDs,
//! emails, tokens, room codes or game contents.
use super::*;
use std::{
    future::Future,
    pin::Pin,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The room limit engaged the waiting line, or the line itself is full.
    Queue,
    /// Socket, in-flight, sign-in check or request-rate limits refused work.
    Connections,
    /// Failed or very slow database writes.
    Database,
    /// The account service (sign-in checks) could not be reached.
    Accounts,
    /// The referee restarted with games in progress, stopped on an error, or a
    /// request handler panicked.
    Crash,
    /// The shared CPU allowance is being throttled.
    Cpu,
}

const KINDS: [Kind; 6] = [
    Kind::Queue,
    Kind::Connections,
    Kind::Database,
    Kind::Accounts,
    Kind::Crash,
    Kind::Cpu,
];

impl Kind {
    fn slug(self) -> &'static str {
        match self {
            Kind::Queue => "queue",
            Kind::Connections => "connections",
            Kind::Database => "database",
            Kind::Accounts => "accounts",
            Kind::Crash => "crash",
            Kind::Cpu => "cpu",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Kind::Queue => "Room limit reached, players are queueing",
            Kind::Connections => "Connection or request limit reached",
            Kind::Database => "Database writes failing or slow",
            Kind::Accounts => "Sign-in checks failing (account service unreachable)",
            Kind::Crash => "Referee restarted, stopped or panicked",
            Kind::Cpu => "CPU is being throttled",
        }
    }
    /// Events in one window needed to count the window as a problem.
    fn threshold(self) -> u64 {
        match self {
            Kind::Accounts => 3,
            _ => 1,
        }
    }
}

/// A write slower than this counts as far above normal. The December load test
/// measured typical writes in the low milliseconds.
pub const SLOW_WRITE: Duration = Duration::from_millis(1000);
/// Slow writes in one window that count as a database problem.
const SLOW_WRITES: u64 = 3;

static COUNTS: [AtomicU64; KINDS.len()] = [const { AtomicU64::new(0) }; KINDS.len()];
static SLOW: AtomicU64 = AtomicU64::new(0);
static WORST_WRITE_MS: AtomicU64 = AtomicU64::new(0);

/// Count one event. Cheap and safe to call from any request path.
pub fn note(kind: Kind) {
    COUNTS[kind as usize].fetch_add(1, Relaxed);
}

/// Count one database write.
pub fn write(elapsed: Duration, ok: bool) {
    if !ok {
        note(Kind::Database);
    }
    if elapsed >= SLOW_WRITE {
        SLOW.fetch_add(1, Relaxed);
    }
    WORST_WRITE_MS.fetch_max(elapsed.as_millis() as u64, Relaxed);
}

/// Note a refusal for lack of capacity and return the busy status.
pub fn busy(kind: Kind) -> Status {
    note(kind);
    FULL
}

/// One evaluation window of counters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub counts: [u64; KINDS.len()],
    pub slow_writes: u64,
    pub worst_write_ms: u64,
}

impl Window {
    fn take() -> Self {
        let mut counts = [0; KINDS.len()];
        for (count, atomic) in counts.iter_mut().zip(&COUNTS) {
            *count = atomic.swap(0, Relaxed);
        }
        Self {
            counts,
            slow_writes: SLOW.swap(0, Relaxed),
            worst_write_ms: WORST_WRITE_MS.swap(0, Relaxed),
        }
    }
    #[cfg(test)]
    pub fn with(kind: Kind, n: u64) -> Self {
        let mut w = Self::default();
        w.counts[kind as usize] = n;
        w
    }
    fn signal(&self, kind: Kind) -> bool {
        self.counts[kind as usize] >= kind.threshold()
            || (kind == Kind::Database && self.slow_writes >= SLOW_WRITES)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Policy {
    /// At most one alert per kind in this period.
    pub repeat_ms: u64,
    /// A kind counts as recovered after this long without a problem window.
    pub clear_ms: u64,
    /// Notices of every kind per UTC day, recovery messages included.
    pub daily_cap: u32,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            repeat_ms: 15 * 60_000,
            clear_ms: 5 * 60_000,
            daily_cap: 24,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Alert {
        kind: Kind,
        /// Events since the previous alert for this kind (or the episode start).
        events: u64,
        slow_writes: u64,
        worst_write_ms: u64,
        /// How long this episode has lasted.
        since_ms: u64,
    },
    Recovered {
        kind: Kind,
        lasted_ms: u64,
    },
    /// The referee process started or is stopping on an error.
    Lifecycle {
        what: &'static str,
    },
}

#[derive(Clone, Copy, Default)]
struct Episode {
    active: bool,
    alerted: bool,
    started: u64,
    last_seen: u64,
    last_sent: Option<u64>,
    events: u64,
    slow_writes: u64,
    worst_write_ms: u64,
}

/// Pure decision logic: windows in, notices out. Time is milliseconds from
/// any fixed origin; `day` is the UTC day number for the daily cap.
pub struct Monitor {
    policy: Policy,
    episodes: [Episode; KINDS.len()],
    day: u64,
    sent_today: u32,
}

impl Monitor {
    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            episodes: [Episode::default(); KINDS.len()],
            day: 0,
            sent_today: 0,
        }
    }

    fn allow(&mut self, day: u64) -> bool {
        if day != self.day {
            self.day = day;
            self.sent_today = 0;
        }
        if self.sent_today >= self.policy.daily_cap {
            println!("alert suppressed by the daily cap");
            return false;
        }
        self.sent_today += 1;
        true
    }

    pub fn observe(&mut self, now: u64, day: u64, window: &Window) -> Vec<Notice> {
        let mut out = Vec::new();
        for kind in KINDS {
            let policy = self.policy;
            let i = kind as usize;
            if window.signal(kind) {
                let e = &mut self.episodes[i];
                if !e.active {
                    *e = Episode {
                        active: true,
                        started: now,
                        last_sent: e.last_sent,
                        ..Default::default()
                    };
                }
                e.last_seen = now;
                e.events += window.counts[i];
                if kind == Kind::Database {
                    e.slow_writes += window.slow_writes;
                    e.worst_write_ms = e.worst_write_ms.max(window.worst_write_ms);
                }
                let due = e
                    .last_sent
                    .is_none_or(|t| now.saturating_sub(t) >= policy.repeat_ms);
                if due && self.allow(day) {
                    let e = &mut self.episodes[i];
                    out.push(Notice::Alert {
                        kind,
                        events: e.events,
                        slow_writes: e.slow_writes,
                        worst_write_ms: e.worst_write_ms,
                        since_ms: now.saturating_sub(e.started),
                    });
                    e.alerted = true;
                    e.last_sent = Some(now);
                    e.events = 0;
                    e.slow_writes = 0;
                    e.worst_write_ms = 0;
                }
            } else {
                let e = self.episodes[i];
                if e.active && now.saturating_sub(e.last_seen) >= policy.clear_ms {
                    // Keep last_sent so a new episode still waits out the
                    // repeat period for this kind.
                    self.episodes[i] = Episode {
                        last_sent: e.last_sent,
                        ..Default::default()
                    };
                    if e.alerted && kind != Kind::Crash && self.allow(day) {
                        out.push(Notice::Recovered {
                            kind,
                            lasted_ms: e.last_seen.saturating_sub(e.started),
                        });
                    }
                }
            }
        }
        out
    }
}

fn minutes(ms: u64) -> String {
    let s = ms / 1000;
    if s < 120 {
        format!("{s} s")
    } else {
        format!("{} min", s / 60)
    }
}

/// Where the notice came from. No player or game data.
#[derive(Clone, Debug)]
pub struct Origin {
    pub machine: String,
    pub region: String,
    pub version: String,
}

impl Origin {
    fn from_env() -> Self {
        let var = |k: &str, d: &str| {
            std::env::var(k)
                .ok()
                .filter(|v| {
                    !v.is_empty()
                        && v.len() <= 64
                        && v.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"-_.:".contains(&c))
                })
                .unwrap_or_else(|| d.into())
        };
        Self {
            machine: var("FLY_MACHINE_ID", "local"),
            region: var("FLY_REGION", "-"),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }
}

impl Notice {
    pub fn kind(&self) -> Kind {
        match self {
            Notice::Alert { kind, .. } | Notice::Recovered { kind, .. } => *kind,
            Notice::Lifecycle { .. } => Kind::Crash,
        }
    }

    pub fn subject(&self, origin: &Origin) -> String {
        match self {
            Notice::Alert { kind, .. } => {
                format!("[TCGgym rooms] {} ({})", kind.title(), origin.machine)
            }
            Notice::Recovered { kind, .. } => {
                format!(
                    "[TCGgym rooms] Recovered: {} ({})",
                    kind.title(),
                    origin.machine
                )
            }
            Notice::Lifecycle { what } => {
                format!("[TCGgym rooms] Referee {what} ({})", origin.machine)
            }
        }
    }

    pub fn body(&self, origin: &Origin) -> String {
        let mut lines = match self {
            Notice::Alert {
                kind,
                events,
                slow_writes,
                worst_write_ms,
                since_ms,
            } => {
                let mut l = vec![
                    kind.title().to_string(),
                    format!("Events since the last alert: {events}"),
                    format!("Ongoing for: {}", minutes(*since_ms)),
                ];
                if *kind == Kind::Database {
                    l.push(format!(
                        "Slow writes (over {} ms): {slow_writes}",
                        SLOW_WRITE.as_millis()
                    ));
                    l.push(format!("Slowest write: {worst_write_ms} ms"));
                }
                l.push(match kind {
                    Kind::Queue | Kind::Connections | Kind::Cpu => {
                        "Players see the busy or queue message. Running games continue.".into()
                    }
                    _ => "Players may see the trouble message. Check the app logs.".into(),
                });
                l
            }
            Notice::Recovered { kind, lasted_ms } => vec![
                format!("Recovered: {}", kind.title()),
                format!("No new events for 5 min. Episode lasted {}.", minutes(*lasted_ms)),
            ],
            Notice::Lifecycle { what } => vec![
                format!("The room referee {what}."),
                "Expected after a deploy. Otherwise check the Fly logs; repeated notices mean a restart loop.".into(),
            ],
        };
        lines.push(String::new());
        lines.push(format!(
            "Machine {} · region {} · referee {}",
            origin.machine, origin.region, origin.version
        ));
        lines.push("At most one alert per kind every 15 minutes. Search the Fly logs for \"capacity\" lines.".into());
        lines.join("\n")
    }

    /// Stable across restarts within a 15-minute bucket, so a crash loop that
    /// resets in-memory throttles still sends one email per bucket.
    fn idempotency_key(&self, origin: &Origin, unix_s: u64) -> String {
        let state = match self {
            Notice::Alert { .. } | Notice::Lifecycle { .. } => "alert",
            Notice::Recovered { .. } => "recovered",
        };
        format!(
            "tcggym-rooms-{}-{}-{}-{}",
            self.kind().slug(),
            state,
            origin.machine,
            unix_s / 900
        )
    }
}

type Sending<'a> = Pin<Box<dyn Future<Output = std::result::Result<(), String>> + Send + 'a>>;

pub trait Sink: Send + Sync {
    fn name(&self) -> &'static str;
    fn send<'a>(&'a self, notice: &'a Notice, origin: &'a Origin, unix_s: u64) -> Sending<'a>;
}

fn http() -> Option<reqwest::Client> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(SEND_TIMEOUT)
        .build()
        .ok()
}

const SEND_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Resend {
    http: reqwest::Client,
    key: String,
    from: String,
    to: String,
}

impl Sink for Resend {
    fn name(&self) -> &'static str {
        "email"
    }
    fn send<'a>(&'a self, notice: &'a Notice, origin: &'a Origin, unix_s: u64) -> Sending<'a> {
        Box::pin(async move {
            let body = serde_json::json!({
                "from": self.from,
                "to": [self.to],
                "subject": notice.subject(origin),
                "text": notice.body(origin),
            });
            let reply = self
                .http
                .post("https://api.resend.com/emails")
                .bearer_auth(&self.key)
                .header("Content-Type", "application/json")
                .header("Idempotency-Key", notice.idempotency_key(origin, unix_s))
                .body(body.to_string())
                .send()
                .await
                .map_err(|_| "request failed".to_string())?;
            // 409: Resend already accepted this key (a restart within the bucket).
            if reply.status().is_success() || reply.status().as_u16() == 409 {
                Ok(())
            } else {
                Err(format!("status {}", reply.status().as_u16()))
            }
        })
    }
}

pub struct Discord {
    http: reqwest::Client,
    url: String,
}

impl Sink for Discord {
    fn name(&self) -> &'static str {
        "discord"
    }
    fn send<'a>(&'a self, notice: &'a Notice, origin: &'a Origin, _: u64) -> Sending<'a> {
        Box::pin(async move {
            let content = format!("**{}**\n{}", notice.subject(origin), notice.body(origin));
            let body = serde_json::json!({
                "content": content.chars().take(1900).collect::<String>(),
                "allowed_mentions": {"parse": []},
            });
            let reply = self
                .http
                .post(&self.url)
                .header("Content-Type", "application/json")
                .body(body.to_string())
                .send()
                .await
                .map_err(|_| "request failed".to_string())?;
            if reply.status().is_success() {
                Ok(())
            } else {
                Err(format!("status {}", reply.status().as_u16()))
            }
        })
    }
}

/// Sinks from the environment. Empty when nothing is configured.
pub fn sinks_from_env() -> Vec<Arc<dyn Sink>> {
    let var = |k: &str| {
        std::env::var(k)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let mut sinks: Vec<Arc<dyn Sink>> = Vec::new();
    if let (Some(key), Some(to)) = (var("TCGGYM_ALERT_RESEND_KEY"), var("TCGGYM_ALERT_TO")) {
        let from = var("TCGGYM_ALERT_FROM")
            .unwrap_or_else(|| "TCGgym rooms <alerts@mail.tcggym.org>".into());
        match http() {
            Some(http) if key.starts_with("re_") && to.contains('@') => {
                sinks.push(Arc::new(Resend {
                    http,
                    key,
                    from,
                    to,
                }))
            }
            _ => println!("alerts email configuration rejected"),
        }
    }
    if let Some(url) = var("TCGGYM_ALERT_DISCORD_WEBHOOK") {
        match http() {
            Some(http)
                if url.starts_with("https://discord.com/api/webhooks/")
                    || url.starts_with("https://discordapp.com/api/webhooks/") =>
            {
                sinks.push(Arc::new(Discord { http, url }))
            }
            _ => println!("alerts discord configuration rejected"),
        }
    }
    sinks
}

fn unix_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Send one notice to every sink, each on its own task with a timeout.
/// Returns at once; never awaited by request handling.
pub fn dispatch(sinks: &[Arc<dyn Sink>], origin: &Arc<Origin>, notice: Notice) {
    let at = unix_s();
    for sink in sinks {
        let (sink, origin, notice) = (sink.clone(), origin.clone(), notice.clone());
        tokio::spawn(async move {
            let result = tokio::time::timeout(SEND_TIMEOUT, sink.send(&notice, &origin, at)).await;
            let outcome = match result {
                Ok(Ok(())) => "sent".to_string(),
                Ok(Err(e)) => format!("failed ({e})"),
                Err(_) => "timed out".into(),
            };
            let state = match notice {
                Notice::Alert { .. } => "alert",
                Notice::Recovered { .. } => "recovered",
                Notice::Lifecycle { what } => what,
            };
            println!(
                "alert {} {state} via {}: {outcome}",
                notice.kind().slug(),
                sink.name()
            );
        });
    }
}

/// Steal time is how the shared-CPU allowance shows up inside the VM.
#[derive(Default)]
pub(super) struct Cpu {
    last: Option<(u64, u64, u64)>,
    windows: Vec<(u64, u64, u64)>,
}

impl Cpu {
    pub(super) fn read() -> Option<(u64, u64, u64)> {
        let stat = std::fs::read_to_string("/proc/stat").ok()?;
        let v: Vec<u64> = stat
            .lines()
            .next()?
            .split_whitespace()
            .skip(1)
            .take(8)
            .filter_map(|v| v.parse().ok())
            .collect();
        if v.len() < 8 {
            return None;
        }
        let busy = v[0] + v[1] + v[2] + v[5] + v[6];
        Some((busy, v[7], v.iter().sum()))
    }

    /// Whether at least a third of the CPU the referee wanted since the last
    /// sample was withheld, while it wanted at least a tenth of the time.
    pub(super) fn strained(&mut self, sample: Option<(u64, u64, u64)>) -> bool {
        let Some(now) = sample else { return false };
        self.last.replace(now).is_some_and(|prev| {
            let steal = now.1.saturating_sub(prev.1);
            let wanted = now.0.saturating_sub(prev.0) + steal;
            let total = now.2.saturating_sub(prev.2);
            total > 0 && wanted * 10 >= total && steal * 3 >= wanted
        })
    }

    /// One minute where at least half the CPU the referee wanted was withheld,
    /// while it wanted at least a quarter of the time.
    fn throttled(&mut self, sample: Option<(u64, u64, u64)>) -> bool {
        let Some(now) = sample else { return false };
        let Some(prev) = self.last.replace(now) else {
            return false;
        };
        self.windows.push((
            now.0.saturating_sub(prev.0),
            now.1.saturating_sub(prev.1),
            now.2.saturating_sub(prev.2),
        ));
        if self.windows.len() > 12 {
            self.windows.remove(0);
        }
        if self.windows.len() < 12 {
            return false;
        }
        let (busy, steal, total) = self
            .windows
            .iter()
            .fold((0, 0, 0), |a, w| (a.0 + w.0, a.1 + w.1, a.2 + w.2));
        let wanted = busy + steal;
        let hot = total > 0 && wanted * 4 >= total && steal * 2 >= wanted;
        if hot {
            self.windows.clear();
        }
        hot
    }
}

/// Start the background monitor and optionally report the start. Without a
/// configured sink it logs once and does nothing else.
pub fn start(report: bool) {
    install_panic_hook();
    let sinks = sinks_from_env();
    if sinks.is_empty() {
        println!(
            "alerts off: set TCGGYM_ALERT_RESEND_KEY and TCGGYM_ALERT_TO, or TCGGYM_ALERT_DISCORD_WEBHOOK"
        );
        return;
    }
    println!(
        "alerts on via {}",
        sinks
            .iter()
            .map(|s| s.name())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let origin = Arc::new(Origin::from_env());
    if report {
        dispatch(&sinks, &origin, Notice::Lifecycle { what: "started" });
    }
    tokio::spawn(async move {
        let mut monitor = Monitor::new(Policy::default());
        let mut cpu = Cpu::default();
        let start = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if cpu.throttled(Cpu::read()) {
                note(Kind::Cpu);
            }
            let now = start.elapsed().as_millis() as u64;
            for notice in monitor.observe(now, unix_s() / 86_400, &Window::take()) {
                dispatch(&sinks, &origin, notice);
            }
        }
    });
}

/// Report a fatal stop before the process exits. Waits at most a few seconds.
pub async fn stopped() {
    let sinks = sinks_from_env();
    if sinks.is_empty() {
        return;
    }
    let origin = Origin::from_env();
    let notice = Notice::Lifecycle {
        what: "stopped on an error",
    };
    let at = unix_s();
    for sink in &sinks {
        let _ = tokio::time::timeout(Duration::from_secs(5), sink.send(&notice, &origin, at)).await;
    }
}

fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            note(Kind::Crash);
            previous(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    const MIN: u64 = 60_000;

    #[test]
    fn one_alert_per_kind_per_period_then_one_recovery() {
        let mut m = Monitor::new(Policy::default());
        let q = Window::with(Kind::Queue, 2);
        let first = m.observe(0, 1, &q);
        assert!(matches!(
            first[..],
            [Notice::Alert {
                kind: Kind::Queue,
                events: 2,
                ..
            }]
        ));
        // Still busy: nothing new inside 15 minutes.
        for t in (1..15).map(|n| n * MIN) {
            assert!(m.observe(t, 1, &q).is_empty());
        }
        // After 15 minutes of continuing trouble, one reminder with the count.
        let again = m.observe(15 * MIN, 1, &q);
        assert!(matches!(
            again[..],
            [Notice::Alert {
                kind: Kind::Queue,
                events: 30,
                ..
            }]
        ));
        // Quiet for less than 5 minutes: no recovery yet.
        let quiet = Window::default();
        assert!(m.observe(19 * MIN, 1, &quiet).is_empty());
        let done = m.observe(20 * MIN, 1, &quiet);
        assert!(matches!(
            done[..],
            [Notice::Recovered {
                kind: Kind::Queue,
                ..
            }]
        ));
        assert!(m.observe(21 * MIN, 1, &quiet).is_empty());
        // A new episode inside 15 minutes of the last alert waits.
        assert!(m.observe(25 * MIN, 1, &q).is_empty());
        assert_eq!(m.observe(30 * MIN, 1, &q).len(), 1);
    }

    #[test]
    fn kinds_are_independent_and_thresholds_apply() {
        let mut m = Monitor::new(Policy::default());
        let mut w = Window::with(Kind::Connections, 1);
        w.counts[Kind::Accounts as usize] = 2;
        let out = m.observe(0, 1, &w);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind(), Kind::Connections);
        assert_eq!(m.observe(MIN, 1, &Window::with(Kind::Accounts, 3)).len(), 1);
        let slow = Window {
            slow_writes: 3,
            worst_write_ms: 2400,
            ..Default::default()
        };
        assert!(matches!(
            m.observe(2 * MIN, 1, &slow)[..],
            [Notice::Alert {
                kind: Kind::Database,
                slow_writes: 3,
                worst_write_ms: 2400,
                ..
            }]
        ));
        let two_slow = Window {
            slow_writes: 2,
            ..Default::default()
        };
        let mut fresh = Monitor::new(Policy::default());
        assert!(fresh.observe(0, 1, &two_slow).is_empty());
    }

    #[test]
    fn daily_cap_resets_each_day_and_crash_has_no_recovery() {
        let policy = Policy {
            daily_cap: 2,
            ..Default::default()
        };
        let mut m = Monitor::new(policy);
        let mut all = Window::default();
        for k in KINDS {
            all.counts[k as usize] = 5;
        }
        assert_eq!(m.observe(0, 1, &all).len(), 2);
        assert!(m.observe(20 * MIN, 1, &all).is_empty());
        assert_eq!(m.observe(40 * MIN, 2, &all).len(), 2);
        let mut c = Monitor::new(Policy::default());
        assert_eq!(c.observe(0, 1, &Window::with(Kind::Crash, 1)).len(), 1);
        assert!(c.observe(10 * MIN, 1, &Window::default()).is_empty());
    }

    #[test]
    fn notices_carry_no_player_data_and_keys_are_stable() {
        let origin = Origin {
            machine: "abc123".into(),
            region: "ord".into(),
            version: "1".into(),
        };
        let n = Notice::Alert {
            kind: Kind::Database,
            events: 4,
            slow_writes: 1,
            worst_write_ms: 1500,
            since_ms: 3 * MIN,
        };
        let text = format!("{}\n{}", n.subject(&origin), n.body(&origin));
        assert!(text.contains("abc123") && text.contains("1500 ms") && text.contains("3 min"));
        assert!(!text.contains('@'));
        assert_eq!(
            n.idempotency_key(&origin, 900),
            n.idempotency_key(&origin, 1799)
        );
        assert_ne!(
            n.idempotency_key(&origin, 900),
            n.idempotency_key(&origin, 1800)
        );
    }

    #[test]
    fn cpu_throttle_needs_a_hot_minute() {
        let mut cpu = Cpu::default();
        let mut t = (0, 0, 0);
        assert!(!cpu.throttled(Some(t)));
        for i in 0..12 {
            t = (t.0 + 100, t.1 + 150, t.2 + 500);
            assert_eq!(cpu.throttled(Some(t)), i == 11);
        }
        // New games wait after a single withheld window, not for quiet noise.
        let mut cpu = Cpu::default();
        assert!(!cpu.strained(Some((0, 0, 0))));
        assert!(cpu.strained(Some((30, 100, 500))));
        assert!(!cpu.strained(Some((130, 110, 1000))));
        assert!(!cpu.strained(Some((135, 125, 1500))));
        assert!(!cpu.strained(None));
        let mut idle = Cpu::default();
        let mut t = (0, 0, 0);
        for _ in 0..20 {
            t = (t.0 + 5, t.1 + 10, t.2 + 500);
            assert!(!idle.throttled(Some(t)));
        }
    }

    struct Fake {
        sent: StdMutex<Vec<Notice>>,
        delay: Duration,
    }
    impl Sink for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn send<'a>(&'a self, n: &'a Notice, _: &'a Origin, _: u64) -> Sending<'a> {
            Box::pin(async move {
                tokio::time::sleep(self.delay).await;
                self.sent.lock().unwrap().push(n.clone());
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn dispatch_returns_at_once_and_delivers_in_the_background() {
        let fake = Arc::new(Fake {
            sent: StdMutex::new(vec![]),
            delay: Duration::from_millis(300),
        });
        let sinks: Vec<Arc<dyn Sink>> = vec![fake.clone()];
        let origin = Arc::new(Origin {
            machine: "m".into(),
            region: "r".into(),
            version: "v".into(),
        });
        let notice = Notice::Recovered {
            kind: Kind::Queue,
            lasted_ms: 1,
        };
        let begun = Instant::now();
        dispatch(&sinks, &origin, notice.clone());
        assert!(begun.elapsed() < Duration::from_millis(50));
        assert!(fake.sent.lock().unwrap().is_empty());
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert_eq!(*fake.sent.lock().unwrap(), vec![notice]);
    }

    #[test]
    fn hooks_only_count() {
        let begun = Instant::now();
        for _ in 0..10_000 {
            note(Kind::Queue);
        }
        write(Duration::from_millis(1500), false);
        assert!(begun.elapsed() < Duration::from_millis(200));
        // Other tests may share these process-wide counters; check lower bounds.
        let w = Window::take();
        assert!(w.counts[Kind::Queue as usize] >= 10_000);
        assert!(w.counts[Kind::Database as usize] >= 1 && w.slow_writes >= 1);
        assert!(w.worst_write_ms >= 1500);
    }
}
