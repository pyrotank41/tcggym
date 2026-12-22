use std::{net::Ipv4Addr, time::Duration};
use tcggym_engine::Rng;
use tcggym_server::{
    Deck, Program, RoomOptions, Seat,
    host::{Records, Server, WriterHeld, alerts},
};
use tokio::net::TcpListener;

/// Starting reads every release in full, then keeps one copy of what they share.
/// glibc holds on to the difference unless asked to give it back.
fn return_unused_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        unsafe { malloc_trim(0) };
    }
}

type StorageError = Box<dyn std::error::Error + Send + Sync>;

fn retryable(error: &StorageError) -> bool {
    use std::error::Error;
    if error.is::<WriterHeld>() || error.is::<tokio::time::error::Elapsed>() {
        return true;
    }
    let Some(pg) = error.downcast_ref::<tokio_postgres::Error>() else {
        return false;
    };
    // Transport failures, statement/lock timeouts, shutdown or startup, and
    // exhausted connections, which a pooler reports as an internal error
    // (XX000). Authentication and schema errors are fatal.
    pg.is_closed()
        || pg
            .source()
            .is_some_and(|e| e.is::<std::io::Error>() || e.is::<native_tls::Error>())
        || matches!(
            pg.code().map(|c| c.code()),
            Some(
                "08000"
                    | "08001"
                    | "08003"
                    | "08006"
                    | "57014"
                    | "55P03"
                    | "57P01"
                    | "57P02"
                    | "57P03"
                    | "53300"
                    | "XX000"
            )
        )
}

// The deadline limits retries. Recovery may take longer once it starts.
async fn open_storage<T>(
    hosted: bool,
    mut open: impl AsyncFnMut() -> Result<T, StorageError>,
) -> Result<T, StorageError> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    let mut delay = 1;
    loop {
        match open().await {
            Err(e) if hosted && retryable(&e) => {
                tokio::time::sleep_until(
                    deadline.min(tokio::time::Instant::now() + Duration::from_secs(delay)),
                )
                .await;
                if tokio::time::Instant::now() >= deadline {
                    return Err(e);
                }
                delay = (delay * 2).min(10);
            }
            result => return result,
        }
    }
}

#[tokio::test(start_paused = true)]
async fn storage_startup_waits_for_the_writer_and_never_interrupts_recovery() {
    let start = tokio::time::Instant::now();
    open_storage(true, async || {
        if start.elapsed().as_secs() < 180 {
            return Err(WriterHeld.into());
        }
        tokio::time::sleep(Duration::from_secs(360)).await;
        Ok(())
    })
    .await
    .unwrap();
    assert_eq!(start.elapsed().as_secs(), 185 + 360);
    let start = tokio::time::Instant::now();
    let error = open_storage(true, async || Err::<(), _>(WriterHeld.into()))
        .await
        .unwrap_err();
    assert!(error.is::<WriterHeld>());
    assert_eq!(start.elapsed().as_secs(), 300);
}

#[tokio::test(start_paused = true)]
async fn storage_startup_stops_immediately_on_configuration_errors() {
    let start = tokio::time::Instant::now();
    for error in [
        "Wrong database mode.".into(),
        "bad port"
            .parse::<tokio_postgres::Config>()
            .unwrap_err()
            .into(),
    ] {
        let mut error = Some(error);
        assert!(
            open_storage(true, async || Err::<(), _>(error.take().unwrap()))
                .await
                .is_err()
        );
    }
    assert_eq!(start.elapsed(), Duration::ZERO);
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, code, pack, deck, rest @ ..] = args.as_slice()
        && mode == "program"
        && rest.len() <= 1
    {
        let address = rest.first().map_or("127.0.0.1:8787", String::as_str);
        let packs = Server::public_packs()?;
        let access = std::env::var("TCGGYM_PROGRAM_ACCESS").ok();
        let preview = Seat::room_preview(address, &code.to_uppercase(), access.as_deref()).await?;
        let required = preview.manifest;
        let game = packs
            .matching_game(&required)
            .filter(|g| &g.manifest.pack_id == pack)
            .ok_or("The exact game version and format are unavailable.")?;
        let program = Seat::enter_room(
            address,
            &game,
            Deck::Registered(deck.clone()),
            Some(code.to_uppercase()),
            Some(Program {
                program_name: "random".into(),
                level: "rookie".into(),
            }),
            access.as_deref(),
            RoomOptions {
                rewind: preview.rewind,
                rewind_limit: preview.rewind_limit,
                ..Default::default()
            },
        )
        .await?;
        println!("Connection ID {}", program.code());
        let mut rng = Rng::new(getrandom::u64().map_err(|_| "No entropy")?);
        loop {
            let Some(position) = program.read().await? else {
                let s = program.status().await?;
                if !s.started && s.joined == [true; 2] && !s.ready[program.number()] {
                    program.ready(s.generation).await?;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            };
            if position.finished() {
                return Ok(());
            }
            if preview.rewind
                && let Some(proposal) = program.status().await?.take_back.and_then(|s| s.pending)
            {
                if !proposal.mine
                    && let Ok(frame) = program.frame(proposal.target_revision).await
                {
                    let op = if frame.finished() {
                        tcggym_server::RewindAction::Decline {
                            request: proposal.request,
                            reason: Some("The position is no longer available.".into()),
                        }
                    } else {
                        tcggym_server::RewindAction::Accept {
                            request: proposal.request,
                            reason: Some(
                                "This practice program allows a return to any earlier play.".into(),
                            ),
                        }
                    };
                    // The other seat may have withdrawn the proposal during preview.
                    let _ = program.rewind(op, access.as_deref()).await;
                }
            } else if !position.observation.view.legal_choices.is_empty() {
                if let Err(e) = program.program_step(&position, &mut rng).await
                    && (!preview.rewind || !e.starts_with("Room full or position changed"))
                {
                    return Err(e.into());
                }
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    }
    if args.len() > 1 {
        return Err("Expected [PORT] or program CODE PACK DECK [ADDRESS]".into());
    }
    let port = args.first().map_or("8787", String::as_str).parse::<u16>()?;
    let server = Server::public_packs()?;
    return_unused_memory();
    let server = match (
        std::env::var("TCGGYM_SUPABASE_PROJECT_REF"),
        std::env::var("TCGGYM_SUPABASE_PUBLISHABLE_KEY"),
    ) {
        (Ok(project), Ok(key)) => server.verified(
            tcggym_accounts::Project::new(&project, &key)
                .map_err(|_| "Invalid account configuration.")?,
        ),
        #[cfg(all(debug_assertions, room_dev))]
        (Err(std::env::VarError::NotPresent), Err(std::env::VarError::NotPresent))
            if std::env::var("TCGGYM_LOOPBACK_TEST").as_deref() == Ok("1") =>
        {
            server.loopback_test()
        }
        _ => return Err("Account configuration required.".into()),
    };
    let hosted = std::env::var("TCGGYM_ROOM_HOSTED").as_deref() == Ok("1");
    // The beta server keeps its games apart: in memory only (records off), or in the beta
    // records schema. Beta games never go into the main records.
    let records = std::env::var("TCGGYM_ROOM_RECORDS").ok();
    let beta_formats = std::env::var("TCGGYM_ROOM_FORMATS").as_deref() == Ok("beta");
    if beta_formats != matches!(records.as_deref(), Some("off" | "beta")) {
        return Err(
            "Beta formats need TCGGYM_ROOM_RECORDS=beta or off, and only they use them.".into(),
        );
    }
    let records_off = records.as_deref() == Some("off");
    let records = if beta_formats {
        Records::Beta
    } else {
        Records::Main
    };
    let server = server
        .with_sessions(std::env::var("TCGGYM_SESSIONS").as_deref() == Ok("1") && !records_off);
    let server = if let Some(slot) = std::env::var_os("TCGGYM_RELEASE_SLOT") {
        if !hosted || records_off {
            return Err("Release slots require hosted records.".into());
        }
        server.with_release(
            slot.to_str().ok_or("Invalid release slot")?.parse()?,
            std::env::var("FLY_MACHINE_ID")?,
        )?
    } else {
        server
    };
    let server = if records_off {
        if !hosted || std::env::var_os("TCGGYM_DATABASE_URL").is_some() {
            return Err("Records off is for a hosted referee without TCGGYM_DATABASE_URL.".into());
        }
        println!("game records off: rooms are kept in memory only");
        server.without_records()?
    } else {
        let url = std::env::var("TCGGYM_DATABASE_URL")
            .map_err(|_| "Set TCGGYM_DATABASE_URL for the dedicated referee login.")?;
        let ca = std::env::var_os("TCGGYM_DATABASE_CA_FILE")
            .map(std::fs::read)
            .transpose()?;
        if records == Records::Beta {
            println!("beta game records: kept apart from the main records and statistics");
        }
        match open_storage(hosted, async || {
            server
                .clone()
                .postgres_records(&url, ca.as_deref(), records)
                .await
        })
        .await
        {
            Ok(server) => server,
            Err(_) => {
                if hosted {
                    alerts::stopped().await;
                }
                return Err("Cannot open verified Postgres storage. Check TLS, login, migration and writer lock.".into());
            }
        }
    };
    // Two streams a room, plus a few for seats that reconnect before the old one is noticed.
    let streams = |rooms: usize| match std::env::var("TCGGYM_MAX_STREAMS") {
        Ok(n) => n.parse(),
        Err(_) => Ok(rooms * 2 + rooms / 4 + 8),
    };
    let (server, bind) = if hosted {
        let rooms = std::env::var("TCGGYM_MAX_ROOMS")?.parse()?;
        let connections = std::env::var("TCGGYM_MAX_CONNECTIONS")?.parse()?;
        (
            server.hosted(rooms, connections, streams(rooms)?)?,
            Ipv4Addr::UNSPECIFIED,
        )
    } else if cfg!(all(debug_assertions, room_dev))
        && std::env::var("TCGGYM_LOOPBACK_TEST").as_deref() == Ok("1")
        && std::env::var_os("TCGGYM_MAX_ROOMS").is_some()
    {
        // Measure capacity locally with the hosted limits.
        #[cfg(all(debug_assertions, room_dev))]
        let rooms = std::env::var("TCGGYM_MAX_ROOMS")?.parse()?;
        #[cfg(all(debug_assertions, room_dev))]
        let server = server.loopback_limits(
            rooms,
            std::env::var("TCGGYM_MAX_CONNECTIONS")?.parse()?,
            streams(rooms)?,
            // Optionally lift the request budget to find the next limit.
            std::env::var("TCGGYM_LOOPBACK_REQUESTS")
                .ok()
                .map(|n| n.parse())
                .transpose()?,
        );
        (server, Ipv4Addr::LOCALHOST)
    } else {
        (server, Ipv4Addr::LOCALHOST)
    };
    let listener = TcpListener::bind((bind, port)).await?;
    println!("TCGgym rooms on {}", listener.local_addr()?);
    if hosted {
        alerts::start(!server.woke_empty().await);
    }
    if let Err(error) = server.serve(listener).await {
        if hosted {
            alerts::stopped().await;
        }
        return Err(error.into());
    }
    Ok(())
}
