//! Hold many games open against a loopback test referee, reading each seat the
//! way the desktop does. `TCGGYM_LOAD_LOCAL=127.0.0.1:PORT room_seats GAMES
//! HOLD_SECONDS [push|poll] [DECISION_MS]`. Games deal over the first quarter
//! of the hold. Each game decides once per DECISION_MS on average.
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tcggym_engine::{Game, Rng};
use tcggym_server::{BUSY, Decision, Deck, Position, Seat, host::Server};
use tokio::time::{sleep, sleep_until};

#[derive(Default)]
struct Totals {
    dealt: AtomicUsize,
    ended: AtomicUsize,
    moves: Mutex<Vec<u32>>,
    pushed: AtomicUsize,
    reads: AtomicUsize,
    errors: Mutex<BTreeMap<String, usize>>,
}
impl Totals {
    fn fail(&self, what: &str, error: &str) {
        let kind = format!("{what}: {}", error.chars().take(80).collect::<String>());
        *self.errors.lock().unwrap().entry(kind).or_default() += 1;
    }
}

/// The players bring their own lists, as most do.
fn list(game: &Game, deck: &str) -> Deck {
    let mut counts = BTreeMap::new();
    for &card in &game.decks[game.deck_index(deck).expect("test deck")].cards {
        *counts.entry(game.cards[card].id.clone()).or_insert(0) += 1;
    }
    Deck::List {
        cards: counts.into_iter().collect(),
    }
}

async fn open(address: &str, game: &Game) -> Result<[Seat; 2], String> {
    let a = Seat::enter_deck(address, game, list(game, "test-red"), None, None, None).await?;
    let code = Some(a.code().to_owned());
    let b = Seat::enter_deck(address, game, list(game, "test-green"), code, None, None).await?;
    let g = a.status().await?.generation;
    a.ready(g).await?;
    b.ready(g).await?;
    Ok([a, b])
}

/// One desktop: wait for a pushed update, and otherwise read the position and clock.
async fn seat(seat: Seat, push: bool, pace: u64, end: Instant, seed: u64, all: Arc<Totals>) {
    let mut random = Rng::new(seed);
    let mut decide: Option<(u64, tokio::time::Instant)> = None;
    let mut latest: Option<Position> = None;
    while Instant::now() < end {
        let due = decide.map(|(_, at)| at);
        let waiting = async {
            let start = Instant::now();
            let update = if push {
                let events = seat.events();
                events
                    .wait()
                    .await
                    .and_then(|u| seat.validate_update(&events, u))
            } else {
                None
            };
            if let Some(update) = update {
                all.pushed.fetch_add(1, Relaxed);
                return Ok(update.position);
            }
            sleep(Duration::from_millis(750).saturating_sub(start.elapsed())).await;
            all.reads.fetch_add(2, Relaxed);
            let position = seat.read().await?;
            seat.status().await?;
            Ok::<_, String>(position)
        };
        let next = tokio::select! {
            next = waiting => next,
            _ = async { sleep_until(due.unwrap()).await }, if due.is_some() => {
                decide = None;
                let Some(position) = &latest else { continue };
                let start = Instant::now();
                let legal = &position.observation.view.legal_choices;
                let choice = legal[random.below(legal.len() as u64) as usize];
                match seat.play_live(position.revision, Decision::Choose(choice)).await {
                    Ok((next, status)) => {
                        all.moves.lock().unwrap().push(start.elapsed().as_micros() as u32);
                        if status.is_none() {
                            all.reads.fetch_add(1, Relaxed);
                            if let Err(e) = seat.status().await { all.fail("clock", &e); }
                        }
                        Ok(Some(next))
                    }
                    Err(e) => {
                        all.fail("move", &e);
                        if e == BUSY { sleep(Duration::from_millis(700)).await; }
                        Ok(None)
                    }
                }
            }
        };
        match next {
            Ok(Some(position)) => {
                if position.finished() {
                    all.ended.fetch_add(1, Relaxed);
                    return;
                }
                let revision = position.revision;
                if latest.as_ref().is_some_and(|p| p.revision > revision) {
                    continue;
                }
                if position.observation.view.legal_choices.is_empty() {
                    decide = None;
                } else if decide.is_none_or(|(r, _)| r != revision) {
                    let pause = pace / 2 + random.below(pace + 1);
                    decide = Some((
                        revision,
                        tokio::time::Instant::now() + Duration::from_millis(pause),
                    ));
                }
                latest = Some(position);
            }
            Ok(None) => {}
            Err(e) => {
                all.fail("read", &e);
                sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), String> {
    let usage = "room_seats GAMES HOLD_SECONDS [push|poll] [DECISION_MS]";
    let args: Vec<_> = std::env::args().skip(1).collect();
    let number = |i: usize| args.get(i).and_then(|a| a.parse::<u64>().ok());
    let games = number(0).ok_or(usage)?;
    let hold = Duration::from_secs(number(1).ok_or(usage)?);
    let push = args.get(2).is_none_or(|m| m == "push");
    let pace = number(3).unwrap_or(6000);
    let address = std::env::var("TCGGYM_LOAD_LOCAL").map_err(|_| "Set TCGGYM_LOAD_LOCAL")?;
    if !address.starts_with("127.0.0.1:") {
        return Err("TCGGYM_LOAD_LOCAL must be 127.0.0.1:PORT".into());
    }
    let server = Server::public_packs()?;
    let game = Arc::new(
        server
            .game("onepiece-ruleset")
            .ok_or("Missing game")?
            .clone(),
    );
    let all = Arc::new(Totals::default());
    let start = Instant::now();
    let end = start + hold;
    let mut tasks = tokio::task::JoinSet::new();
    let salt = getrandom::u64().unwrap_or(1);
    for i in 0..games {
        let (address, game, all) = (address.clone(), game.clone(), all.clone());
        tasks.spawn(async move {
            sleep(hold.mul_f64(0.25 * i as f64 / games as f64)).await;
            let mut tries = 0;
            let pair = loop {
                match open(&address, &game).await {
                    Ok(pair) => break pair,
                    Err(e) if e == BUSY && tries < 5 => {
                        tries += 1;
                        sleep(Duration::from_millis(900)).await;
                    }
                    Err(e) => return all.fail("deal", &e),
                }
            };
            all.dealt.fetch_add(1, Relaxed);
            let [a, b] = pair;
            let seed = salt.wrapping_add(i * 2);
            tokio::join!(
                seat(a, push, pace, end, seed, all.clone()),
                seat(b, push, pace, end, seed + 1, all.clone())
            );
        });
    }
    let mut seen = 0;
    let mut tick = tokio::time::interval(Duration::from_secs(15));
    tick.tick().await;
    loop {
        tokio::select! {
            job = tasks.join_next() => if job.is_none() { break },
            _ = tick.tick() => {
                let mut recent = {
                    let moves = all.moves.lock().unwrap();
                    let recent = moves[seen..].to_vec();
                    seen = moves.len();
                    recent
                };
                recent.sort_unstable();
                let pct = |p: usize| recent.get(recent.len().saturating_sub(1) * p / 100).copied().unwrap_or(0) as f64 / 1000.;
                println!(
                    "t={} dealt={} ended={} moves={} p50_ms={:.1} p95_ms={:.1} p99_ms={:.1} pushed={} reads={} errors={}",
                    start.elapsed().as_secs(), all.dealt.load(Relaxed), all.ended.load(Relaxed) / 2,
                    recent.len(), pct(50), pct(95), pct(99),
                    all.pushed.load(Relaxed), all.reads.load(Relaxed),
                    all.errors.lock().unwrap().values().sum::<usize>()
                );
            }
        }
    }
    let errors = all.errors.lock().unwrap();
    println!(
        "done dealt={} moves={}",
        all.dealt.load(Relaxed),
        all.moves.lock().unwrap().len()
    );
    for (kind, count) in errors.iter() {
        println!("error count={count} {kind}");
    }
    Ok(())
}
