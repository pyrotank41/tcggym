//! Exact heap use of the installed games, and of matches between two custom decks.
//! Set the same variables as the referee: TCGGYM_ROOM_PACKS, TCGGYM_CARD_RELEASES, TCGGYM_ROOM_FORMATS.
//! `--match` also plays one local match between two custom decks and prints what the room adds.
//! `--identity` prints each game's fingerprint instead, to compare two builds.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(live, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static HEAP: Counting = Counting;

fn mib(bytes: usize) -> f64 {
    bytes as f64 / 1048576.0
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), String> {
    let start = std::time::Instant::now();
    let server = tcggym_server::host::Server::public_packs()?;
    let games: Vec<_> = server.games().collect();
    if std::env::args().any(|a| a == "--identity") {
        for g in &games {
            println!(
                "{} {} {:?} {} cards={} decks={:?} index={} names={}",
                g.manifest.pack_id,
                g.manifest.pack_version,
                g.ruleset.deck_rules.default_format,
                g.pack_hash,
                g.cards.len(),
                g.decks
                    .iter()
                    .map(|d| (&d.id, &d.format, &d.cards))
                    .collect::<Vec<_>>(),
                hash(&format!("{:?}", g.card_index)),
                hash(&format!(
                    "{:?} {:?} {:?}",
                    g.formats, g.ruleset, g.trigger_mask
                )),
            );
            for (i, c) in g.cards.iter().enumerate() {
                println!(
                    "{i} {} {} {}",
                    c.id,
                    name_group(g, i),
                    hash(&stripped(&format!("{c:?}")))
                );
            }
        }
        return Ok(());
    }
    println!(
        "games={} live={:.1} MiB peak={:.1} MiB load={:.2}s",
        games.len(),
        mib(LIVE.load(Relaxed)),
        mib(PEAK.load(Relaxed)),
        start.elapsed().as_secs_f64()
    );
    if std::env::args().any(|a| a == "--match") {
        play_match().await?;
    }
    Ok(())
}

async fn play_match() -> Result<(), String> {
    use tcggym_server::{Deck, Program, RoomOptions, Seat, host};
    let files = host::one_piece_test_files()?;
    let game = tcggym_engine::Game::load(&files).map_err(|e| e.to_string())?;
    let custom = |i: usize| {
        let mut counts = std::collections::BTreeMap::new();
        for &c in &game.decks[i].cards {
            *counts.entry(game.cards[c].id.clone()).or_insert(0) += 1;
        }
        Deck::List {
            cards: counts.into_iter().collect(),
        }
    };
    let report = |name: &str, base: usize| {
        println!(
            "{name}: live +{:.0} KiB, peak +{:.0} KiB",
            (LIVE.load(Relaxed) as f64 - base as f64) / 1024.0,
            (PEAK.load(Relaxed) as f64 - base as f64) / 1024.0
        );
        PEAK.store(LIVE.load(Relaxed), Relaxed);
    };
    let (room, person) = host::LocalRoom::open_with_rewind(files.clone(), custom(0), None).await?;
    let invite = person.status().await?.invite;
    let base = LIVE.load(Relaxed);
    PEAK.store(base, Relaxed);
    let program = Program {
        program_name: "random".into(),
        level: "rookie".into(),
    };
    let options = RoomOptions {
        rewind: true,
        rewind_limit: None,
        ..Default::default()
    };
    let other = Seat::enter_room(
        room.address(),
        &game,
        custom(1),
        invite,
        Some(program),
        None,
        options,
    )
    .await?;
    report("joined", base);
    let generation = person.status().await?.generation;
    person.ready(generation).await?;
    other.ready(generation).await?;
    report("dealt", base);
    let mut rng = tcggym_engine::Rng::new(7);
    for step in 1..=4000 {
        let mut finished = false;
        // Stay inside a local room's request limit.
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        for seat in [&person, &other] {
            let position = seat.read().await?.ok_or("no position")?;
            finished |= position.finished();
            if !finished && !position.observation.view.legal_choices.is_empty() {
                seat.program_step(&position, &mut rng).await?;
                break;
            }
        }
        if finished || step % 100 == 0 {
            report(&format!("after {step} decisions"), base);
        }
        if finished {
            break;
        }
    }
    Ok(())
}

fn hash(s: &str) -> String {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}
fn stripped(s: &str) -> String {
    match (s.find("name_group: "), s.find("alt_names: ")) {
        (Some(a), Some(b)) => format!("{}{}", &s[..a], &s[b..]),
        _ => s.to_owned(),
    }
}
fn name_group(g: &tcggym_engine::Game, i: usize) -> usize {
    g.name_groups[i]
}
