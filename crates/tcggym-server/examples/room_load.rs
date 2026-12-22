//! Bounded load probe for the TCGgym staging wave. Read exactly two disposable
//! account sessions from standard input. Never print tokens, seat keys or cards.
//! With TCGGYM_LOAD_LOCAL=127.0.0.1:PORT it instead targets a loopback test
//! referee without accounts and skips the account-bound downloads.
use std::{
    collections::BTreeMap,
    io::Read,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tcggym_engine::{Game, Rng};
use tcggym_server::{BUSY, Deck, HOSTED_ADDRESS, Seat, download, host::Server};
use tokio::{task::JoinSet, time::sleep};

type Pair = [Seat; 2];
type Access = Arc<[String; 2]>;

static LOCAL: OnceLock<Option<String>> = OnceLock::new();
fn address() -> &'static str {
    LOCAL
        .get()
        .and_then(Option::as_deref)
        .unwrap_or(HOSTED_ADDRESS)
}
fn bearer(access: &Access, seat: usize) -> Option<&str> {
    LOCAL
        .get()
        .is_some_and(Option::is_none)
        .then(|| access[seat].as_str())
}

/// Like the desktop, retry a call the referee refused as busy after a short, varied pause.
async fn patient<T, F, Fut>(retries: &mut usize, mut call: F) -> Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    loop {
        match call().await {
            Err(e) if e == BUSY && *retries < 40 => {
                *retries += 1;
                let pause = 500 + getrandom::u64().unwrap_or(0) % 1500;
                sleep(Duration::from_millis(pause)).await;
            }
            other => return other,
        }
    }
}

/// The players bring their own lists, as most do. The referee prepares a deck for every such seat.
fn list(game: &Game, deck: &str) -> Deck {
    let mut counts = BTreeMap::new();
    for &card in &game.decks[game.deck_index(deck).expect("test deck")].cards {
        *counts.entry(game.cards[card].id.clone()).or_insert(0) += 1;
    }
    Deck::List {
        cards: counts.into_iter().collect(),
    }
}

async fn open(game: &Game, access: &Access, retries: &mut usize) -> Result<Pair, String> {
    let a = patient(retries, || {
        Seat::enter_deck(
            address(),
            game,
            list(game, "test-red"),
            None,
            None,
            bearer(access, 0),
        )
    })
    .await?;
    let code = a.code().to_owned();
    let pin = patient(retries, || {
        Seat::room_manifest(address(), &code, bearer(access, 1))
    })
    .await?;
    if !pin.matches(game) {
        return Err("Game version mismatch".into());
    }
    let b = patient(retries, || {
        Seat::enter_deck(
            address(),
            game,
            list(game, "test-green"),
            Some(code.clone()),
            None,
            bearer(access, 1),
        )
    })
    .await?;
    let g = patient(retries, || a.status()).await?.generation;
    patient(retries, || a.ready(g)).await?;
    if !patient(retries, || b.ready(g)).await?.started {
        return Err("Deal failed".into());
    }
    Ok([a, b])
}

/// Name the failing call, its turn (3 means 3 or later) and how long it waited.
async fn at<T>(
    what: &str,
    turn: usize,
    call: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let start = Instant::now();
    call.await.map_err(|e| {
        let ms = start.elapsed().as_millis();
        let band = match ms {
            0..1000 => "<1s",
            1000..4900 => "1-5s",
            _ => ">=5s",
        };
        format!("{what} turn{} {band}: {e}", turn.min(3))
    })
}

async fn finish(pair: &Pair) -> Result<(), String> {
    let end = at("close read", 3, pair[0].read())
        .await?
        .ok_or("No position")?;
    if !end.finished() {
        at("concede", 3, pair[0].concede(end.revision)).await?;
    }
    if !at("close check", 3, pair[1].read())
        .await?
        .is_some_and(|p| p.finished())
    {
        return Err("Result missing".into());
    }
    Ok(())
}

async fn play(
    pair: &mut Pair,
    index: usize,
    mode: &str,
    moves: usize,
    times: &mut Vec<u64>,
) -> Result<usize, String> {
    let mut random = Rng::new(193 + index as u64);
    let mut bytes = 0;
    let mut decider = 0;
    let mut clocks = [Instant::now() - Duration::from_secs(2); 2];
    if mode == "paced" || mode == "light" {
        sleep(Duration::from_millis(random.below(751))).await;
    }
    for turn in 0..moves {
        if mode == "light" {
            // Like the desktop: the deciding seat checks every 2 s, the waiting
            // one every 750 ms. An unchanged position reuses a clock checkpoint
            // younger than 1.9 s; a move always fetches a fresh one.
            let decision = Instant::now() + Duration::from_millis(2000 + random.below(8001));
            let every =
                |seat: usize| Duration::from_millis(if seat == decider { 2000 } else { 750 });
            let now = Instant::now();
            let mut due = [now + every(0), now + every(1)];
            loop {
                let seat = usize::from(due[1] < due[0]);
                if due[seat] >= decision {
                    break;
                }
                sleep(due[seat].saturating_duration_since(Instant::now())).await;
                at("poll read", turn, pair[seat].read()).await?;
                if clocks[seat].elapsed() >= Duration::from_millis(1900) {
                    at("poll status", turn, pair[seat].status()).await?;
                    clocks[seat] = Instant::now();
                }
                due[seat] += every(seat);
            }
            sleep(decision.saturating_duration_since(Instant::now())).await;
        }
        if mode == "paced" {
            let decision = Instant::now() + Duration::from_millis(2000 + random.below(8001));
            // Each desktop polls its own position and clock every 750 ms.
            while Instant::now() + Duration::from_millis(750) < decision {
                sleep(Duration::from_millis(750)).await;
                at("poll read", turn, async {
                    tokio::try_join!(pair[0].read(), pair[1].read())
                })
                .await?;
                at("poll status", turn, async {
                    tokio::try_join!(pair[0].status(), pair[1].status())
                })
                .await?;
            }
            sleep(decision.saturating_duration_since(Instant::now())).await;
        }
        if turn == 1 && index % 5 == 0 {
            at("replace", turn, pair[1].replace_session()).await?;
        }
        let (a, b) = at("read", turn, async {
            tokio::try_join!(pair[0].read(), pair[1].read())
        })
        .await?;
        let views = [
            a.ok_or("Host view missing")?,
            b.ok_or("Guest view missing")?,
        ];
        if views.iter().all(|v| v.finished()) {
            return Ok(bytes);
        }
        let i = views
            .iter()
            .position(|v| !v.observation.view.legal_choices.is_empty())
            .ok_or("No decision")?;
        decider = i;
        let start = Instant::now();
        let next = at("step", turn, pair[i].program_step(&views[i], &mut random)).await?;
        // The desktop asks for the clock with every move reply (not counted
        // in either mode). The other seat's next read sees a new position.
        clocks = [Instant::now() - Duration::from_secs(2); 2];
        clocks[i] = Instant::now();
        times.push(start.elapsed().as_micros() as u64);
        bytes += serde_json::to_vec(&next).unwrap().len();
        if next.finished() {
            return Ok(bytes);
        }
        if mode != "complete" && index % 13 == 12 && turn >= moves / 2 {
            break;
        }
    }
    if mode == "complete" {
        return Err("Game did not reach an engine result".into());
    }
    Ok(bytes)
}

/// Group failures by their leading words so a run reports every kind seen.
fn tally(kinds: &mut BTreeMap<String, usize>, stage: &str, e: &str) {
    let kind: String = e.chars().take(96).collect();
    *kinds.entry(format!("{stage}: {kind}")).or_default() += 1;
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let usage =
        "room_load <complete|paced|light|fast|overflow|denied> <even players> <decisions per room>";
    if args.len() != 4 {
        return Err(usage.into());
    }
    let mode = args[1].as_str();
    let players: usize = args[2].parse().map_err(|_| usage)?;
    let moves: usize = args[3].parse().map_err(|_| usage)?;
    if !matches!(
        mode,
        "complete" | "paced" | "light" | "fast" | "overflow" | "denied"
    ) || !(2..=500).contains(&players)
        || players % 2 != 0
        || !(1..=1500).contains(&moves)
        || (matches!(mode, "complete" | "denied") && players != 2)
    {
        return Err(usage.into());
    }
    let local = std::env::var("TCGGYM_LOAD_LOCAL").ok();
    if local
        .as_deref()
        .is_some_and(|a| !a.starts_with("127.0.0.1:"))
    {
        return Err("TCGGYM_LOAD_LOCAL must be 127.0.0.1:PORT".into());
    }
    let mut data = String::new();
    if local.is_some() {
        data = "local\nlocal".into();
    } else {
        std::io::stdin()
            .take(32768)
            .read_to_string(&mut data)
            .map_err(|_| "Missing test sessions")?;
    }
    let local_target = local.is_some();
    LOCAL.set(local).unwrap();
    let access: Access = Arc::new(
        data.lines()
            .map(String::from)
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "Expected two test sessions")?,
    );
    let server = Server::public_packs()?;
    let game = Arc::new(
        server
            .game("onepiece-ruleset")
            .ok_or("Missing game")?
            .clone(),
    );
    if mode == "denied" {
        return match open(&game, &access, &mut 0).await {
            Err(e) if e.contains("available for this account") => {
                println!("uninvited admission denied");
                Ok(())
            }
            _ => Err("Unexpected admission response".into()),
        };
    }
    let mut jobs = JoinSet::new();
    let limit = Arc::new(tokio::sync::Semaphore::new(8));
    let mut errors = 0;
    let mut kinds = BTreeMap::new();
    let mut seats = Vec::new();
    let start = Instant::now();
    for _ in 0..players / 2 {
        let permit = limit.clone().acquire_owned().await.unwrap();
        let game = game.clone();
        let access = access.clone();
        jobs.spawn(async move {
            let _permit = permit;
            let mut retries = 0;
            let result = open(&game, &access, &mut retries).await;
            (result, retries)
        });
    }
    let mut admission_retries = 0;
    while let Some(r) = jobs.join_next().await {
        let (r, retries) = r.map_err(|_| "admission task failed")?;
        admission_retries += retries;
        match r {
            Ok(pair) => seats.push(pair),
            Err(e) => {
                errors += 1;
                tally(&mut kinds, "admission", &e);
            }
        }
    }
    let rooms = seats.len();
    println!(
        "mode={mode} requested={players} rooms={rooms} admission_ms={} admission_errors={errors} admission_retries={admission_retries}",
        start.elapsed().as_millis()
    );
    if mode == "overflow" {
        match open(&game, &access, &mut 0).await {
            Err(e) if e.contains("queue") => println!("extra room queued"),
            Ok(extra) => {
                finish(&extra).await?;
                errors += 1;
            }
            Err(e) => {
                eprintln!("unexpected overload: {e}");
                errors += 1;
            }
        }
    }
    let began = Instant::now();
    let mut work = JoinSet::new();
    for (i, mut pair) in seats.into_iter().enumerate() {
        let mode = mode.to_string();
        work.spawn(async move {
            let mut times = Vec::new();
            let result = play(&mut pair, i, &mode, moves, &mut times).await;
            let finish = finish(&pair).await;
            (pair, times, result, finish)
        });
    }
    let mut times = Vec::new();
    let mut bytes = 0;
    let mut closed_rooms = Vec::new();
    while let Some(job) = work.join_next().await {
        let (pair, mut latencies, result, closed) = job.map_err(|_| "play task failed")?;
        times.append(&mut latencies);
        match result {
            Ok(n) => bytes += n,
            Err(e) => {
                errors += 1;
                tally(&mut kinds, "move", &e);
            }
        }
        match closed {
            Ok(()) => closed_rooms.push(pair),
            Err(e) => {
                errors += 1;
                tally(&mut kinds, "finish", &e);
            }
        }
    }
    let play_ms = began.elapsed().as_millis();
    // Every closed room: both seats' downloads must rebuild their final positions.
    let verify_began = Instant::now();
    let mut checks = JoinSet::new();
    let gate = Arc::new(tokio::sync::Semaphore::new(8));
    // A loopback test referee has no accounts, so no personal downloads.
    let closed_rooms = if local_target {
        Vec::new()
    } else {
        closed_rooms
    };
    for pair in closed_rooms {
        let access = access.clone();
        let gate = gate.clone();
        checks.spawn(async move {
            let _permit = gate.acquire_owned().await.unwrap();
            let mut steps = 0;
            for (viewer, seat) in pair.iter().enumerate() {
                let file = patient(&mut 0, || {
                    download::fetch(address(), &access[viewer], seat.code())
                })
                .await?;
                let replay = download::Replay::open(&file)?;
                let last = seat.read().await?.ok_or("Missing final position")?;
                if replay.both_sides() || replay.frame(replay.steps(), viewer)? != &last {
                    return Err("Replay mismatch".to_owned());
                }
                steps = replay.steps();
            }
            Ok::<_, String>(steps)
        });
    }
    let (mut rebuilt, mut rebuild_errors, mut steps) = (0, 0, 0);
    while let Some(check) = checks.join_next().await {
        match check.map_err(|_| "verify task failed")? {
            Ok(n) => {
                rebuilt += 1;
                steps += n;
            }
            Err(e) => {
                rebuild_errors += 1;
                tally(&mut kinds, "rebuild", &e);
            }
        }
    }
    errors += rebuild_errors;
    println!(
        "rebuilt={rebuilt} rebuild_errors={rebuild_errors} replay_steps={steps} verify_ms={}",
        verify_began.elapsed().as_millis()
    );
    if mode == "complete" && !local_target && rebuilt != rooms {
        errors += 1;
    }
    times.sort_unstable();
    let n = times.len();
    let pct = |p: usize| {
        times
            .get((n * p).div_ceil(100).saturating_sub(1))
            .copied()
            .unwrap_or_default()
            / 1000
    };
    println!(
        "play_ms={play_ms} moves={n} p50_ms={} p95_ms={} p99_ms={} max_ms={} bytes={} errors={errors}",
        pct(50),
        pct(95),
        pct(99),
        times.last().copied().unwrap_or_default() / 1000,
        bytes
    );
    for (kind, count) in &kinds {
        println!("error_kind count={count} {kind}");
    }
    if mode == "overflow" {
        let mut extra = open(&game, &access, &mut 0).await?;
        extra[0].replace_session().await?;
        finish(&extra).await?;
        println!("queued room admitted and reconnected");
    }
    if errors > 0 || n == 0 {
        return Err("Load test failed".into());
    }
    Ok(())
}
