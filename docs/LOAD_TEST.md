# Room capacity test

## Plan

Test only the TCGgym room app, in Chicago, while there are no other invited players. Keep one referee and its Postgres writer lock. Start with one shared CPU and 256 MiB. Try 512 MiB if memory or processing time limits the first size. Use a temporary Fly client in Chicago or the low-priority Mac client. Record round trips separately from server processing time. No desktop UI, card art or external opponents are needed.

1. Create clearly marked disposable accounts in the TCGgym project. Use the normal sign-in and authorization flow, never a verifier bypass. Check that an uninvited account cannot enter. Invite only the test accounts. Use repeat sessions from those accounts to simulate multiple independent seats above the first wave. Keep the invitation limit in place. Keep real users out of the test.
2. Exercise the v2 seat protocol with a two-player pack declaring `"online_rooms": true` and decks legal for its format. The measurements below used One Piece test decks. Create, join, confirm, read, choose only from legal actions, replace some connections, re-read positions, and have some players concede. Test a complete game separately, confirm its stored result and re-open the download. There is no spectator API.
3. Start at 10 players, then 50, 100, 200 and 500, stopping on errors, unsafe memory growth or sustained p95 above 300 ms. Use one decision every 2–10 seconds per room plus a short fast burst. Increase only the machine's test room limit between isolated runs. Separately leave the production cap in place and try to admit another pair while the existing seats keep playing. Check that the extra pair sees a bounded wait, that its position advances when space opens and that reconnect and replay still work.
4. Report successful move round-trip p50, p95 and p99 separately from admission, rejections and failed moves. Capture resident memory, CPU time, open connections, database write timings and failures, and health checks. Sample after the burst too. A pass requires all requested seats playing, p95 below 300 ms, no unexpected errors, stable memory and successful recovery. A limit rejection is not a measurement of compute capacity. Include duration, sample count and client location.
5. Stop on any unrelated traffic, failed checks or lost writer lock. Restore the wave limit of 50 players and 25 rooms, one machine, no automatic stopping. Delete only records belonging to the exact test identities, remove their invitations and accounts, and verify no sample data remains. Keep no tokens in the repository or reports.

## Starting point

The loopback server has a global request budget and a socket limit. It has no health endpoint or waiting line. A single global lock covers a remote database write and blocks other rooms' reads. Admission should stop before existing seats lose their place. Room and connection limits, bounded requests, and memory headroom protect games during spikes. A single writer owns the database, so adding more identical machines needs a room ownership design first.


## Running the probe

The [native client](../crates/tcggym-server/examples/room_load.rs) accepts exactly two temporary account access tokens on standard input, one per line. It targets only the TCGgym Fly hostname. Run it only during a coordinated test window. Set the normal pinned game build input. Use a protected, temporary input file or pipe with no credentials in command arguments.

```sh
cargo build --locked -p tcggym-server --example room_load
"$CARGO_TARGET_DIR/debug/examples/room_load" denied 2 1 < "$TEST_SESSIONS"
# After granting both test accounts access
"$CARGO_TARGET_DIR/debug/examples/room_load" complete 2 1500 < "$TEST_SESSIONS"
"$CARGO_TARGET_DIR/debug/examples/room_load" paced 50 5 < "$TEST_SESSIONS"
"$CARGO_TARGET_DIR/debug/examples/room_load" overflow 50 20 < "$TEST_SESSIONS"
```

Arguments are mode, concurrent players and maximum decisions per room. To measure a change locally, start a loopback test referee with `scripts/test-room-postgres.sh --serve` and set `TCGGYM_LOAD_LOCAL=127.0.0.1:8787`. The probe then enters rooms without accounts, needs no standard input and skips the account-bound downloads. The client admits up to eight pairs at a time, then starts decisions across the admitted rooms. Like the desktop, it retries a call refused as busy after a pause of 0.5 to 2 seconds. It uses every core of the test machine. After timing ends, it downloads both seat files of every closed room and checks that each rebuilds that seat's final position. Failures are grouped by call, turn and wait time. Each seat has a separate client and room credential. The two test identities recur across rooms, so this measures concurrent seats without testing a burst of distinct account sign-ins. The paced mode reads the position and clock every 750 ms while waiting, like desktop builds before the December 18 polling change. The light mode follows the current desktop: the seat to move checks every 2 seconds, the waiting seat every 750 ms, and an unchanged position reuses a clock reading younger than 1.9 seconds. Fast and overflow modes skip the think time. Every fifth pair rotates a seat credential, and some rooms quit early. Short runs finish by concession. Complete mode requires an engine result, downloads both seat files and checks their final frames.

## Chicago measurements, 17 December 2026

The referee used one shared CPU and 256 MiB unless noted. One temporary Chicago machine ran the probe over public HTTPS. Times below are nearest-rank end-to-end move latencies. Admission time is separate. Errors count client failures, excluding the intentional queue check. The tests used only the public One Piece test cards.

| Load | Rooms | Decisions | p50 / p95 / p99 ms | Errors |
| --- | ---: | ---: | ---: | ---: |
| 10 paced, without idle polls | 5 | 20 | 22 / 33 / 34 | 0 |
| 10 fast | 5 | 100 | 34 / 49 / 60 | 0 |
| 50 paced | 25 | 123 | 22 / 25 / 40 | 0 |
| 50 fast, queue check, final build | 25 | 491 | 177 / 257 / 282 | 0 |
| 100 paced | 50 | 197 | 23 / 37 / 46 | 0 |
| 100 fast | 50 | 585 | 309 / 434 / 518 | 0 |
| 100 fast, 512 MiB | 50 | 585 | 321 / 525 / 568 | 0 |
| 200 paced | 100 | 393 | 41 / 105 / 139 | 0 |
| 500 paced, generator throttled | 250 | 52 | 238 / 9,684 / 10,158 | 398 |
| 500 requested, repeat interrupted | 249 | incomplete | unavailable | queue and timeouts |

The first 500-seat run exhausted the shared CPU allowance of the generator. Its CPU counters showed 98 stolen ticks over a two-second sample. The 398 errors include failures during play and while closing rooms, so a room can count twice. The referee remained healthy and restarted with all 156 unfinished games. No command count or result mismatch was found. This run cannot establish a server latency limit.

The repeat used a separate performance CPU for the client. An unrelated game occupied one of the 250 slots. The other pair got the queue message. We stopped when we detected unrelated activity. Some clients timed out. The run has no final percentile data and does not establish capacity for 500 people. Both size changes and cleanup were restricted to the new TCGgym machines. The temporary client was destroyed. Both batches of disposable games and the two probe accounts were removed. Other accounts and games were preserved.

### Resource samples

CPU is mean guest busy time from one-second samples across each window including setup and teardown. Memory is the lowest sampled available memory in the guest. Connection counts are peak simultaneous referee sockets. Database values are representative five-second commit p95 samples, including the remote round trip. They are separate from end-to-end move latency.

| Load | CPU | Available MiB | Peak connections | Commit p95 |
| --- | ---: | ---: | ---: | ---: |
| 10 paced | 1% | 128 | 3 | 12 ms |
| 50 paced | 5% | 123 | 8 | 12 ms |
| 50 burst | 8% | 134 | 44 | 14 ms |
| 100 paced | 8% | 145 | 15 | 12 ms |
| 100 burst | 8% | 129 | 86 | 12 ms |
| 100 burst, 512 MiB | 7% | 377 | 91 | 13 ms |
| 200 paced | 11% | 139 | 36 | 12 ms |
| 498 seated, interrupted | 12% | 118 | 242 | 14 ms |

No database commit errors or referee crashes were observed. The health check passed under load. These were short tests, with about 34–42 seconds of paced play at 50–200 seats. They do not establish long-running capacity. In the two full-game checks the server stored 220 and 233 decisions. Both seats' independent downloads passed the native reader and matched their final positions.

### Limits and recommendation

The original local implementation allowed 64 rooms and 32 sockets with one shared request budget. It had no waiting line and retained all live positions. It was never publicly stress-tested without protections. The hosted referee reserves the second seat, bounds sockets and pending work, gives priority to seated players, keeps four recent frames per seat and restores older replies from Postgres. One extra room received the wait message during each 50-seat burst. Both times it could enter and reconnect after space opened. A local test checks the same behavior, including the original seat's unchanged position after reconnect. The desktop test checks that the wait message leaves the button usable.

Use one shared CPU with 256 MiB, 25 rooms and 96 sockets for the first 50 players. This is the highest tested count that met the 300 ms target in both modes. The 100-player burst crossed the target with both memory sizes. The single writer holds a shared room lock during commits. More RAM did not fix that wait. At normal pace, 200 players passed. The 500-player run did not.

For 500 players, first partition room ownership and writer locks, route reconnects to the correct owner, and repeat the ramp and a long-running test. Budget for ten 50-seat partitions if burst tolerance is required. This is a sizing estimate. The current single-writer service cannot run ten independent replicas against this schema.

### Cost assumptions

[Fly pricing](https://fly.io/pricing/) lists a Chicago multiplier of 1.25 on the base shared CPU rate. One always-on 256 MiB machine costs about $2.74 per 30 days before credits. [North American outbound traffic](https://docs.fly.io/about/pricing/) is $0.02 per GB. The busiest ten seconds of the 50-player paced run averaged 527,894 outgoing bytes per second at the guest interface. Using that sample continuously gives roughly 1,368 GB in 30 days, or about $30 total for the month. At two full hours per day that estimate is about $5. Guest counters include traffic that might not be billed, while longer games and downloads can increase traffic. Actual charges will depend on usage. Ten equivalent partitions would cost about $27 in compute and about $301 including continuous traffic at that rate. These estimates exclude other projects, build minutes, taxes, plan credits, and any future database upgrade.

## Chicago measurements on 1 GiB, 18 December 2026

The referee ran on one shared CPU with 1 GiB and the private card catalog mounted, between 01:55 and 03:26 UTC. No invited players were active. The registered program stayed connected and idle. Games used the public One Piece test decks. Two disposable accounts were created, accepted, invited and removed afterwards. Clients ran on temporary performance machines in Chicago. Their CPU never exceeded 33% per sample, so the client did not limit any result. Latencies are end-to-end move times. With several clients, a step reports the worst client's percentile. CPU is the guest's busy share from five-second samples, and steal is time the vCPU waited to run. Memory is used memory, based on the lowest `MemAvailable` reading out of 965 MiB. The private catalog accounts for most of the 180–192 MiB resident set. Each human-pace step played 30 decisions per room over about 3.5 minutes. The sustained steps played 60 decisions over about 6.5 minutes. Fast steps played 40 decisions per room without think time.

To find the machine's limit, the test temporarily raised the referee to its code maximum of 250 rooms and 512 connections. It also set Fly's proxy limit to 512 requests. Afterwards both were set to the values recommended below.

| Games | Pace | CPU credit | Clients | p50 / p95 / p99 ms | Errors | CPU (steal) | Memory | Peak sockets |
| ---: | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 25 | human | available | 1 | 21 / 24 / 36 | 0 | 6% (0%) | 33% | 10 |
| 50 | human | available | 1 | 22 / 30 / 39 | 0 | 10% (0%) | 32% | 24 |
| 75 | human | available | 1 | 22 / 32 / 45 | 0 | 14% (0%) | 32% | 22 |
| 100 | human | available | 6 | 23 / 49 / 97 | 13 downloads refused as busy | 18% (0%) | 33% | 110 |
| 131 of 150 | human | ran out 3 minutes into the step | 6 | 26 / 622 / 958 | 48 | 19% (mean 19%, peak 68%) | 34% | 207 |
| 35 | human, sustained | spent | 6 | 23 / 46 / 213 | 0 | 9% (mean 4%) | 34% | 58 |
| 50 | human, sustained | spent | 6 | 93 / 491 / 640 | 3 | 7% (mean 42%) | 34% | 98 |
| 10 | fast | partly refilled | 6 | 74 / 100 / 126 | 0 | 17% (0%) | 34% | 18 |
| 25 | fast | partly refilled | 6 | 173 / 231 / 246 | 0 | 13% (0%) | 34% | 45 |
| 50 | fast | partly refilled | 6 | 339 / 415 / 440 | 0 | 14% (0%) | 34% | 81 |
| 75 | fast | ran out | 6 | 566 / 1,662 / 2,388 | 27, including 5-second timeouts | 9% (mean 31%) | 34% | 122 |
| 30, plus 1 queued | fast, at the new cap | partly refilled | 1 | 207 / 313 / 353 | 0 | — | — | — |

Database commits stayed at a 12 ms p95 until the CPU was throttled. They then rose to 70–160 ms, because the referee itself was waiting for CPU. No step recorded a database error, swap use or a referee restart. After every step the integrity check found no command gaps and no revision that differed from its last command, except where the clock had ended a game. It also found no finished game without a summary and no summary whose result differed from its game. Every download that completed rebuilt its seat's final position. The refused downloads failed before transfer and were not mismatches.

### What limits capacity

1. **Fly's default proxy limit.** `fly.toml` had no concurrency setting, so Fly applied its default of about 25 connections. The referee also closes every connection after each reply. At about 100 human-pace games, Fly logged "Dropped … connections … due to a full backlog for your app or rate limiting", and players saw "Cannot reach the room server". The proxy limit is now explicit.
2. **The shared CPU allowance (human pace).** Each human-pace game costs about 0.18% of the CPU, mostly from the position and clock polls every 750 ms. With 100 games the referee used 18% of the CPU, with no throttling. A shared CPU may only use 6.25% of a core over time. It can bank up to 500 seconds of extra time, and earns it back at about 3.75 minutes per idle hour ([Fly CPU performance](https://docs.fly.io/machines/cpu-performance)). Once the bank was empty, the vCPU was held to its baseline: steal rose to about 60% and the server got about 6%. Latency then grew within seconds. In this test the bank ran out about 63 minutes in, after mostly 10–25% CPU use. Two restarts during the test did not reset it. So about 35 games are sustainable indefinitely. More games last only while the bank does. A full bank would carry 100 games (12% above baseline) for about 70 minutes and 130 games for about 40 minutes. After that, latency rises sharply, and the bank takes about two idle hours to refill.
3. **One database write at a time (fast pace).** Every move commits to Supabase (about 12 ms) while holding the referee's shared room lock. The server can therefore record about 75–80 moves per second in total, whatever the CPU or memory. At fast pace each game moves several times a second, so 25 games already wait about 230 ms at p95, and 50 games about 415 ms. CPU stayed at 13–17% during those steps.
4. **Single-address client artifacts.** One client address sending more than about 500 new connections per second also got connections refused at Fly's edge. Spreading the clients over six addresses removed these errors. A busy account check returns "Servers are busy". The referee allows 24 checks at once, so large simultaneous sign-ins need the client's retry.

Memory was never close to a limit. With 1 GiB, the referee used about a third of the memory at 131 games. Swap would not have helped any result above.

### Abandoned games

A started game whose players leave keeps its room until its round timer ends. That took about 41 minutes for the store timer. The test report said a restart turns the clock off. A follow-up check found that the restart rebuilds each game with the clock off only while replaying its moves, then restores the saved clock. Restored timed games at an ordinary decision did end on time. Two kinds of game could hold a room forever, with or without a restart:

- **Timed games waiting on an effect.** Once round and extra time were spent, the referee waited for the player to move to finish an open effect. A player who had left never did.
- **Untimed games.** Every game against a registered program is untimed, and two people can also choose no timer. Nothing ended them.

The fix: once time is up, an open effect waits only for a player who has been in contact within the last five minutes. Otherwise the normal round tiebreak decides the game. An untimed game ends with no winner after 30 minutes without contact from the player to move. A restart now also gives each player at least the 90-second grace again, so reconnecting costs no round time. The round resumes with the time it had, because the referee's clock excludes downtime. These endings use the same timeout record, summary and integrity rules as any other timeout. Ended games never counted toward the room limit, and expired lobbies no longer do either. During the test, abandoned test games were removed with a scoped delete followed by an idle restart.

### Overload

With the new limits, the client filled all 30 rooms and requested one more. The extra room received "Servers are full. You're in the queue. Try again in a minute to keep your place." The 30 running games completed 582 decisions with no errors, and all 30 rebuilt. When space opened, the queued room was admitted, replaced its session and finished.

### Limits now set

`TCGGYM_MAX_ROOMS=30`, `TCGGYM_MAX_CONNECTIONS=96`, and a Fly proxy limit counted in requests (soft 80, hard 100). The proxy limit sits slightly above the referee's socket cap, so the referee answers "Servers are busy" itself instead of Fly dropping connections. Thirty rooms leaves headroom below the 35 sustainable human-pace games for lobbies waiting for a second player and recently abandoned games. Fast play is the exception: 30 rooms all moving nonstop give a p95 just over 300 ms, which is acceptable for short bursts. These values were applied to the running machine and are recorded in `deploy/rooms/fly.toml` for the next deploy.

### Options for more capacity (not done)

- Keep connections open between Fly and the referee instead of closing them after each reply. This saves a TCP setup per request; on the client side Fly forwards the `connection: close`, so every request is a new TLS session. Done, see below.
- Poll less often or push changes to waiting clients. Polling drives most of the human-pace cost. Done in part, see below.
- Commit outside the shared room lock, or partition the lock per room. This raises the fast-pace ceiling of about 80 moves per second. Done, see below.
- A larger CPU. These are estimates from the measured cost per game, not tested. A shared-cpu-2x machine has a 12.5% baseline, about 70 sustained human-pace games, at roughly $9 per month in Chicago with 1 GiB. A performance-1x machine (one dedicated core, 2 GiB, $41.25 per month) removes the burst bank and throttling entirely. Its human-pace ceiling would then be set by the database lock and the 250-room code limit, not the CPU. Neither option changes the fast-pace limit.

### Test cost

The probe machines ran for about 1.5 hours (performance-4x) and 0.7 hours each for five performance-2x machines. At Chicago prices that is about $0.75. Remote builds and outbound traffic add a few cents more. The referee's own size did not change. The temporary probe app was destroyed, and the test accounts and their 1,190 games were removed. A recheck found zero remaining rows for those identities, and the counts matched the pre-test state.

## Lighter polling, local measurement, 18 December 2026

The desktop now checks the room every 2 seconds while its player is choosing, instead of every 750 ms. Only the clock changes on the referee then, and the board counts the clock locally between readings. It never counts past the referee's 5-second contact window or the next round boundary, and only the referee pauses, starts overtime or decides a result. While waiting for the opponent, and right after its own move, the desktop still checks every 750 ms. An unchanged position reuses a clock reading younger than 1.9 seconds, so the waiting player asks for the clock about every 2.25 seconds. The seat to move still contacts the referee every 2 seconds, well inside the 5-second window that pauses an absent player.

That cuts requests per game from about 5.3 to about 2.8 per second. Measured on the Mac mini against a local debug referee and Postgres, with 10 games of 30 decisions at 2–10 seconds per decision (about 208 seconds each run). The probe ran at background priority beside other work, so treat the numbers as a relative comparison.

| Mode | Runs | Referee CPU per run (s) | Mean | Per game |
| --- | ---: | --- | ---: | ---: |
| paced (before) | 3 | 9.50, 9.09, 8.56 | 9.05 | 0.44% of a core |
| light (after) | 2 | 6.62, 6.56 | 6.59 | 0.32% of a core |

Referee CPU fell by about 27%. Moves stayed at 5 ms p50 and 7 ms p95 locally, with no errors. The rest of the per-game cost is moves and the once-a-second clock checkpoint of every active room. Repeat on the hosted machine before changing the room limit: the earlier estimate of about 35 sustainable human-pace games would rise to roughly 45–50 if the hosted cost falls by the same share.

## Connection reuse, 18 December 2026

The referee no longer closes every connection after one reply. While at least a quarter of its sockets are free, it keeps a connection open for the next request and closes it after 15 seconds idle. Fly's proxy pools idle connections to the app for about 4 seconds ([Fly load balancing](https://docs.fly.io/reference/load-balancing)), so the referee rarely closes a connection the proxy is about to reuse. The desktop drops idle connections after 10 seconds, before the referee does. Near the socket cap, new connections still answer once and close, so idle connections cannot crowd out players. Each request keeps the earlier 5-second limit for reading and answering, and a commit still finishes in its own task if the reply times out. Fly does not document whether it retries a request on a backend connection that closed at that moment, so watch for "Cannot reach the room server" errors after the next deploy.

Locally the gain is small, because loopback has no TLS and little connection cost. The same 10 games used 6.33 and 6.27 seconds of referee CPU in light mode, against 6.59 before (about 4% less), and 8.91 seconds in paced mode against a mean of 9.05. The expected benefit is on Fly, where each request opened a new TLS session at the edge and a new connection to the referee. That needs a hosted measurement.

## Commits for different games overlap, 18 December 2026

Each room now has its own turn. A request that may change a room takes that room's turn before reading it and keeps it until its commit is published. The shared room lock is released during the database write. Moves in one game therefore stay strictly in order, while commits for different games overlap on the referee's single Postgres session, which pipelines them. The clock tick skips a room whose change is in flight and handles it on the next tick. A clock checkpoint only updates a game whose stored revision it has seen, and the uptime watermark only moves forward. Admissions, rematches and cancelled invitations still commit while holding the shared lock. They are rare and also hold their room's turn.

The guarantees are unchanged. A move is answered and published only after its transaction commits. Commands have no gaps, a game's revision is its last command (a clock ending adds one revision without a command), summaries match results, and records rebuild exactly. A crash can lose only changes that were not yet answered, at most one per game, and the desktop resends those with the same command ID. The clock can lose up to one second of its last checkpoint, as before.

### Measurement

Local Postgres 17 with TLS, reached through a relay that delays each direction by 6 ms. A protocol round trip through it measured 13–15 ms, close to the 12 ms commit p95 seen on Fly. The referee was a debug build in loopback test mode with the hosted limits (30 rooms, 96 sockets). The probe ran fast mode with 40 decisions per room on the same Mac mini at background priority. The relay and harness were scratch tools and are not in the repository.

| Build | Games | Moves | Seconds | Moves per second | p50 / p95 / p99 ms | Errors |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| before | 25 | 981 | 20.98 | 46.8 | 262 / 376 / 397 | 0 |
| before | 25 | 981 | 21.40 | 45.8 | 268 / 379 / 400 | 0 |
| before | 30 | 1,162 | 24.78 | 46.9 | 310 / 442 / 468 | 0 |
| after | 25 | 981 | 5.32 | 184 | 96 / 151 / 168 | 0 |
| after | 25 | 981 | 3.91 | 251 | 75 / 100 / 109 | 0 |
| after | 30 | 1,162 | 5.05 | 230 | 89 / 128 / 154 | 0 |

The after runs lifted the referee's request budget (`TCGGYM_LOOPBACK_REQUESTS`, debug builds only). With the hosted budget of 512 requests per second, the first after run reached about 200 moves per second within a second, then got "Servers are busy" refusals, because the probe sends three requests per move. So at fast pace the request budget, then CPU, is the next limit, not the database. After the runs, all 80 games were finished, with no command gaps, no revision different from its last command or saved setup, and no summary different from its result.

### Toward partitioning

Nothing here orders changes across rooms, so rooms can later live on different machines, each routed with `fly-replay` to its owner. Still single-machine: the one Postgres session holding the writer lock, the `game.referee` row with its uptime watermark, and the in-memory room limit and waiting line. Partitioning needs a writer lock and uptime per owner, plus room ownership in the schema. Several sessions or batched transactions per tick would raise the database ceiling further, but would need that lock design first.


## One copy of each card, 21 December 2026

The referee held a full compiled copy of the game for every card list and format, and made another for every room where a player brought their own deck. With four card lists and five formats that was 25 copies, so an idle referee used about 660 MB before anyone played. Each game with custom decks added about 18 MiB more.

`Loader` now compiles each distinct card once and shares it between all card lists and formats. `Game::with_decks` adds the players' decks to an installed game with the same checks and the same pack hash, without reading the cards again. The referee no longer keeps the files it loaded, and returns the memory used for loading to the system. Desktop loads are unchanged.

Exact heap use, from [`referee_memory`](../crates/tcggym-server/examples/referee_memory.rs) with the public card lists:

| | Before | After |
| --- | ---: | ---: |
| Main referee, idle (25 games) | 556 MiB | 25 MiB |
| Beta referee, idle (5 games) | 111 MiB | 24 MiB |
| Main referee, loading | 5.5 s | 0.5 s |
| Lobby with two custom decks | — | 0.07 MiB |
| A game in progress, with rewind | about 18 MiB | about 0.4 MiB |

The game in progress keeps the latest four positions for each seat, as the hosted referee did then. Every card, deck, format and pack hash matched the previous build in all 30 installed games. `--identity` prints that comparison. In a local debug referee with Postgres, 30 full rooms with custom decks raised resident memory from 23 to 58 MB, with 4,141 moves and no errors.

A test keeps formats from holding their own copy of the cards. Run the example after changing the loader, `CardDef` or what a room keeps.

## A thousand games on one shared CPU, 22 December 2026

The hosted limit was 30 rooms. This round removed repeated work from the referee so the same machine (shared-cpu-1x, 1 GiB) can hold far more, and lets it judge for itself when to stop admitting games.

What changed:

- Each seat keeps two recent positions instead of four. A position and the match log are encoded once and reused for every update, status and move reply.
- A quiet seat gets a small update every 1.9 seconds, so the 0.3.7 desktop no longer falls back to reading over HTTP. Newer clients get only the clock. The ping leaves in the same write.
- The release build optimizes across crates.
- The room limit is a ceiling. The referee follows the processor time a shared CPU has saved, and queues new games before the current ones would use it up.

Every run used full games with the players' own decks, two sockets per game and one decision per game every 6 seconds on average, from two client machines through Fly's proxy to a temporary referee and Postgres in Chicago. Clients behaved like the released 0.3.7 desktop. The program is [`room_seats`](../crates/tcggym-server/examples/room_seats.rs).

| Games | Machine | Length | CPU | Memory | Move p50 / p95 |
| ---: | --- | ---: | ---: | ---: | ---: |
| 100, before | shared, 1 GiB | 3 min | 10–11% | — | — |
| 500 | dedicated CPU | 8 min | 15% rising to 19% | 174 MB | 6 / 9 ms |
| 982 | dedicated CPU | 10 min | 28% rising to 34% | 337 MB | 6 / 11 ms |
| 184 admitted of 800 offered | shared, 1 GiB | 30 min | 8% rising to 9% | 92 MB | 7 / 10 ms |

### What limits capacity

A shared CPU may be busy 6.25% of the time. It saves what it leaves unused, up to 500 seconds, and spends that when busier. When the saving runs out, the host withholds about 90% of the CPU and moves take 2–9 seconds. An earlier build showed this with 1,000 games after 3.5 minutes, and with 296 games after 11 minutes because games cost more as their history grows. The guard therefore assumes that games in progress will cost half as much again, and looks 30 minutes ahead.

The 30-minute run started with about 50 seconds saved, which is what a new machine has. The guard stopped at 184 games. The saving never fell below 30 seconds, no CPU was withheld, and it recovered as games ended. A machine idle for two hours has 500 seconds saved. From the measured use, it should admit about 650 games in a rush. That was calculated, not run. About 140 games can continue indefinitely.

### Restart

With 958 games in progress, the referee was accepting players again after 17 seconds on the shared machine, using 12 seconds of CPU and 279 MB.

### Errors

On one of the two client machines, new connections stalled for several seconds four times and 211 moves and 18 deals failed. The other client machine and the referee carried on normally each time. During the last stall, a separate probe from the affected machine timed out too. That points to its network path, not the referee. The affected games continued. Offers beyond the guard's limit were refused as busy.

### Not measured

- Database latency was within one region and lower than the hosted database's. Earlier local runs at 13 ms sustained about 200 moves per second; 1,000 games make about 167.
- Clients older than 0.3.5 poll instead of holding a socket and cost more.

## Compact seat updates, 22 December 2026

Local debug referee and temporary Postgres, 20 games with custom decks, one decision per game every six seconds on average. A loopback TCP relay counted all referee replies to both seats, including HTTP headers and WebSocket framing. It excluded database traffic, TLS and network headers. Each run started fresh with `room_seats 20 480 push 6000`. Games joined over the first two minutes. The relay renamed the clock header to simulate 0.3.7 against the baseline referee.

| Client | Moves | Minutes 2–4 | Minutes 4–6 | Minutes 6–8 | Last minute | CPU seconds | Peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0.3.7 behavior | 1,385 | 13,688 | 16,870 | 19,888 | 20,544 | 16.04 | 28.9 MiB |
| Before (`d098686`) | 1,400 | 4,551 | 5,578 | 6,586 | 6,877 | 14.38 | 33.0 MiB |
| Compact (`d9a41fd`) | 1,401 | 418 | 435 | 446 | 452 | 13.14 | 31.9 MiB |

Rates are bytes per second per active game, estimated from 15-second samples. CPU and resident memory cover the whole referee. All three runs had zero errors. The compact client needed no extra clock reads. One game in the 0.3.7 simulation finished in the last minute. These background runs shared a busy machine. CPU and memory vary with other work and do not establish hosted capacity.

On 478 sample seat positions, fast zlib averaged 1,542 bytes alone and 414 with the same seat's previous position as a dictionary. Levels 3 and 6 with a dictionary averaged 300 and 181 bytes but used more CPU. That version of the [compact stream](SEAT_API.md#compact-live-updates) used level 1 and retained at most 32 KiB per socket for its dictionary. The debug build optimizes the codec too. Older clients require full text updates and retain the original traffic pattern.

A separate `room_seats 20 1800 push 6000` run dealt games over 7.5 minutes. Traffic averaged about 440, 460, 470, 480 and 500 bytes/s per active game in minutes 7.5–10, 10–15, 15–20, 20–25 and 25–30 respectively. Games ended naturally, with only two still playing at minute 25 and one at minute 30. The run recorded 3,185 moves, zero errors, zero extra clock reads, 8.79 MB of replies, 32.03 referee CPU seconds and 32.8 MiB peak RSS.

Two 45-second compatibility checks also finished without errors. The compact client played 128 moves against the old referee, and the client simulating 0.3.7 played 121 against the new referee.

### Full referee and a stopped database, 22 December 2026

Two fresh debug referees on the same Mac each ran `room_seats 130 840 push 6000` with a disposable TLS Postgres cluster, 512 HTTP slots and separate push slots. The relay counted referee-to-player TCP payloads as above. For the 0.3.7 simulation it renamed `x-tcggym-wire` on upgrades and moves. The two runs used independent deals. CPU seconds and RSS are for the referee process alone, sampled with `ps` every five seconds. Traffic is divided by active game-seconds using half the open stream count. The first 210 seconds included dealing. Other background checks shared the Mac early in the runs.

When games finished naturally, a few additional one-game clients filled vacancies starting just after minute 10. Both servers had exactly 130 live games and 260 streams at the 719-second sample. RSS and cumulative CPU below are from that sample. Rates cover minutes 10–12. Peak RSS, total CPU and move counts cover the entire 14-minute run, including ramp-up and replacements.

| Client | RSS at 719 s | CPU at 719 s | Bytes/s/game | Peak RSS | Total CPU | Moves |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 0.3.7 behavior | 75.2 MiB | 130.36 s | 24,083 | 79.1 MiB | 159.72 s | 15,818 |
| Compact | 67.5 MiB | 104.88 s | 458 | 70.8 MiB | 126.60 s | 15,777 |

Both runs had zero client errors. Saved command totals and revisions matched. Including 7 replacement games in the first run and 10 in the second, the full-run rates were 19,686 and 449 bytes/s per active game. The last samples had 118 and 111 live games as clients finished. An earlier comparison was discarded when concurrent compilation delayed both clients and caused timeouts.

Short local checks did not reproduce the reported 141 MB hosted spike. Only a repeat on Linux can establish the effect there. At `ab52245` the encoder allocated and freed a compressor for each change and already held at most 32 KiB of plaintext per socket. Repeated allocation is a possible source of allocator pressure on Linux. The referee now resets a single zlib workspace on its one runtime thread. Each connection owns a two-word slice pointer and up to 16,384 plaintext bytes, or 16,400 bytes on a 64-bit target before allocator overhead. At 260 subscriptions that is at most 4.07 MiB of compression state plus one shared workspace. The pending wire extension uses the shorter dictionary on both ends. Text clock beats and revision acknowledgements bypass zlib.

A stream keeps a status without the match log and a line offset. A single watch notification coalesces changes. The desktop queues one wait. The database-backed room retains two hot positions per seat and its chronological log and receipts for recovery. These histories still grow with play. The stream accepts at most 4 KiB from a seat, starts with a 1 KiB read buffer and flushes one response at a time with a five-second deadline. The output limit is 4 MiB plus framing and control headroom. Hyper uses a 16 KiB buffer limit and drops reused connections that stop making progress. The existing Linux guard reports no vacancies below 48 MiB available, including when CPU credit remains. No live game is evicted by that guard.

In a separate 100-game 0.3.7 simulation, the probe verified the dedicated backend PID against its disposable postmaster, sent SIGSTOP to that backend and sent SIGCONT 60 seconds later. On `ab52245` the accept loop waited for a checkpoint, and pong handling waited behind writes. The client reported 1,245 failed reads and only 40 of 200 streams remained open. The revised listener polls one maintenance future alongside accepts, reserves the individual rooms being saved and lets confirmed seats read the last committed view. A retry waits at most one second for a turn. Once a save starts it retains its turn until completion, even if its HTTP reply times out.

With the revised referee, all 200 streams stayed open. The client reported zero read failures. During the pause, a separate probe made 286 successful pairs of position and status requests for one seat. Its revision stayed at 8 while elapsed time advanced 59.9 seconds. At most 169 non-stream HTTP connections were sampled at the relay during the pause, below the 512-slot limit. No move was acknowledged while stopped.

Two seconds after resuming, all 100 games had advanced once, from 477 total commands to 577. The first fresh successful move reply arrived 3.29 seconds after resumption. Median / p95 relay move times were 13 / 32 ms before the pause (179 replies), 13 / 49 ms in seconds 1–5 after (28), and 11 / 37 ms in seconds 5–15 (167). This excludes player think time. The load client reported 100 timed-out moves, 554 busy replies and 11 stale attempts. The 100 pending commits succeeded after their clients timed out. The final 1,330 commands covered every one of the 1,230 successful replies by game, seat, command ID and decision revision. Every command corresponded to an observed request. No decision occurred twice and each game's command count and highest revision matched its stored revision. This test exercised live seats during a backend stop. It did not simulate loss of the writer connection or concurrent lobby creation during the outage.

## Hosted fleet, 22 December 2026

One front and eight helpers, each shared-cpu-1x with 256 MB in Chicago, behind Fly's proxy. Clients ran on two performance machines in the same region. A temporary Postgres in Virginia added about 21 ms to each write. `room_seats` played a decision every six or eight seconds on average, a little faster than recorded games between two people. All helpers started asleep.

| Run | Commit | Games | Move p50 / p95 | Memory per 130 games | Result |
| --- | --- | ---: | ---: | ---: | --- |
| 0.3.7 behavior | `41b104e` | 990 | 29 / 70 ms | 48–70 MB | Steady until the database ran out of CPU credit after eight minutes |
| Compact | `ab52245` | about 480 | n/a | 141 MB | Machines ran out of memory |
| Compact | `ac53bcf` | 1,000 | 28–66 / 74 ms | 50–61 MB | 171,245 moves in 25 minutes, zero errors |
| Mixed, more players than places | `6049b07` | 996 | 65 / 1,900 ms | 45–73 MB | Three database deadlocks. One helper restarted and recovered |
| Mixed, more players than places | `5844b48` | about 1,000 | 65 / 85 ms | 43–71 MB | No deadlocks or restarts. Three failed clock reads |

In the mixed runs 800 games used the 0.3.7 behavior and 200 the compact stream. Compact players saw 27 / 31 ms because their moves skip the front. In the last run another 300 games waited in line and asked every five seconds, about four times as often as the desktop.

- **Processor time.** At this pace 130 games use roughly the 6.25% a shared CPU always grants. Machines stop taking new games before that allowance runs out, so nine machines sustain about 1,000 games. The front spent more than it earned while passing requests for 800 older clients, so it now keeps 50 games instead of 90.
- **Traffic.** A machine with 130 compact games sent about 130 KB/s in total.
- **Database.** Each move took about 1.7 ms of execution. The whole fleet used about 0.3 of a core at 130 moves per second.
- **Failures.** A killed helper served its 130 games again after nine seconds. After the database was frozen for 45 seconds, all 800 games resumed within seconds.

These runs did not cover sign-in with real accounts, full-length downloads or a paid pooler.
