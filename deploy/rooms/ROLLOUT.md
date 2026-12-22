# Switching hosted referees

Main and beta each have one release accepting games. Each release has one front door and zero or more helpers. Each machine has its own slot, clock, database session and writer lock. The same public address continues to work throughout the switch. The database retains the owner of each game and the retirement deadline across process restarts.

Use the channel's build instructions with a clean, pushed commit. Use only the build and push flags. A normal app-wide Fly deployment could replace a machine that still owns a game. Keep compatible rules and signed card lists installed for the entire replay window. Check migration compatibility with both versions, including a rollback. Run the following against disposable PostgreSQL before staging.

```sh
scripts/test-room-postgres.sh
scripts/test-room-postgres.sh --rollout
scripts/test-room-fleet.sh
```

## Stage and promote

Apply `20261222000000_referee_fleet.sql` after `20261220000000_referee_rollouts.sql`, before staging. Both schemas change together. The migration locks both match tables before either deployment table. If the 250 ms lock timeout fires, rerun the entire file. The local rollout test forces that timeout and retries with 2,000 checkpoints using the prior writer’s SQL. With 50,000 finished games and 50,000 closed sessions, it checks that lobby retries use `owned_games` and idle expiry uses `idle_sessions`. The previous binary can still use its original heartbeat, routing and game SQL. Leave this migration in place on rollback. Stage older images with zero helpers. The initial production migration assigned both legacy machine IDs to slot zero. Slot zero requires a clear window and manual shutdown because the old binary cannot forward requests or retire itself. Keep its historical matches intact.

Point `TCGGYM_PSQL` at a trusted executable that runs psql as the migration owner. The referee login cannot create or promote releases. Use `fly`, `jq` and `curl` from the operator machine. Run each command independently. In this example slot 1 is active and slots 10 through 18 are unused. Substitute the current and next slot numbers and the verified registry digest. Use `beta` and the beta registry for beta.

```sh
deploy/rooms/rollout.sh main status
deploy/rooms/rollout.sh main stage 10 "registry.fly.io/tcggym-rooms@sha256:$DIGEST"
deploy/rooms/rollout.sh main status
```

Stage reads the channel’s machine size, memory, helper count, idle time, front share and limits from `fly.toml`. An optional final integer overrides the helper count, for example `stage 10 "$IMAGE" 0`. The first slot is the front door. Helpers occupy the next consecutive slots. The script verifies each machine’s digest and service settings, registers all slots in one transaction, and starts only the front. After an interruption, rerun the same command with the same digest and settings. It checks existing machines by slot name, creates missing machines and resumes registration or startup. Autostart and autostop stay off for every machine. Keep these and the on-failure restart policy with ten retries in the machine JSON. [flyctl v0.5.15](https://github.com/superfly/flyctl/blob/v0.5.15/internal/command/machine/run.go#L847-L936) replaces the restart block when given `--restart`. [VM flags](https://github.com/superfly/flyctl/blob/v0.5.15/internal/flag/machines.go) apply size before memory.

If a registered front fails before promotion, run `deploy/rooms/rollout.sh main discard 10`. This retires the group before stopping and removing its machines. It refuses promoted groups or any group with match history. Repeat after interrupted cleanup. Use fresh slots for a replacement.

Status reports slot, parent front, phase, machine, heartbeat age, any hold deadline, accepting flag, reported rooms, sleep flag, earliest retry, open lobbies, active games, drain start and retirement time. A sleeping helper can have a missing or old heartbeat. A newly promoted helper reports capacity on its next pulse. Check the candidate digest, Fly HTTP check, database heartbeat, signed-in read and compatibility with registered programs. Verify the current channel's settings before staging. The script inherits the remaining service and environment switches from the active front. Any other new switch or service change requires an explicit configuration review.

A warming machine forwards requests to the current owner. Promotion rechecks the expected owner, recent heartbeat and absence of waiting rooms throughout the outgoing group, including unclaimed program invitations. On a busy fleet run `deploy/rooms/rollout.sh main hold` before promotion or rollback. Existing games and lobby joins continue. New rooms get the normal waiting response. Check `status` for `HELD until` and wait for open lobbies to start or expire. A successful promotion clears the hold. Otherwise use `deploy/rooms/rollout.sh main resume` or let it expire after 15 minutes. Use a quiet window for the first switch from a pre-fleet build, which cannot display the waiting response for a database hold. The script refuses a hold there unless you use `hold --force`, which makes new rooms return HTTP 500 until the hold ends. A full-capacity waiting line and program presence are process-local and may need a refresh. Admission racing the switch may require a retry.

```sh
deploy/rooms/rollout.sh main promote 10 1
deploy/rooms/rollout.sh main status
```

Check sign-in, program polling, prior records and reconnects through the public address. Each new game and rematch goes to the current owner. Fly replays ongoing seat requests to the original owner. Authorization still runs at the destination. On startup a hosted referee retries connection failures, timeouts, temporary database unavailability and a busy writer lock for up to five minutes. An attempt already recovering games can finish after that deadline. Health stays down during recovery. A wrong mode, unknown deployment, retired front, bad login or missing migration fails immediately, unless the pooler reports it as an internal error. On a failed owner, restart its same machine and verify the lock, recovery and health. Another release cannot take over an unfinished match.

## Rollback and retirement

To switch back while the old owner is healthy and draining, run `deploy/rooms/rollout.sh main promote 1 10`. Promotion and rollback change all helpers with their front in one transaction. Rollback cancels the previous retirement deadline. After retirement, stage a compatible build under a fresh slot. Builds from before December 22, 2026 accept at most 250 rooms, so set `TCGGYM_MAX_ROOMS` in `fly.toml` to the value they ran with (30 on main, 10 on beta) before staging one. Never reuse a retired slot.

A draining release keeps playing until empty. Only this phase enables the 24-hour backstop. Use the latest of drain start, deal and last committed command. Polling, chat, clock checkpoints and restarts give no extension. Normal timeouts still run. The room lock, revision and database check protect a concurrent move or rollback. A server closure preserves the record and awards neither player a win, loss or draw.

After at least one minute of draining, the old front checks for a healthy successor and no unfinished rooms anywhere in its group. It retires the entire group together. Running machines drop readiness, forward late requests for 35 seconds, then wait for connections and writes to finish before exiting successfully. Each current or draining front stays awake, including beta. Verify stopped state and cordon retired helpers after the drain. An accidental start of a retired helper exits on its first heartbeat. Keep historical ownership rows.

## Capacity and cost

Main uses one shared-cpu-1x with 256 MB at rest. Its first 50 rooms leave 80 places for programs and processor time for requests that only pass through. Eight helpers with 130 places each bring the ordinary ceiling to 1,090 across nine machines. About 1,000 is what they sustain. Beta defaults to a single 130-room machine. These are configured ceilings. CPU allowance, withheld time, memory and connection pressure may reduce them. See the [hosted fleet measurements](../../docs/LOAD_TEST.md#hosted-fleet-22-december-2026). Set `memory = "512mb"` before staging if the smaller size lacks headroom.

Keep a TLS session connection per running machine. The main and beta logins each have 15 pooler connections. With two fronts, **13 helpers total** fit, or **six per release** for two equally sized fleets that can both be fully awake. Main provisions eight per release. The dispatcher postpones the fourteenth helper wake while the old group drains. It counts recent pulses, pending starts, forwarding sleepers and unfinished games. Never stage a third release. Check actual session counts before promotion or manual starts. Allow for stale connections after crashes, and verify the proxy never starts extra helpers independently. Use six per release if all machines must fit even on simultaneous restarts.

The front tries local space first, then the lowest available running helper, then a cold helper. Each overflow gets a short-lived, single-use reservation bound to its authenticated account and destination. The dispatcher counts committed rooms and pending requests under database locks. The local room lock checks pressure and the hard limit again through commit. A `fly-replay-failed` response queues the player only when the destination and verified account match a live reservation. Cancellation includes claimed tickets. A helper must consume a live ticket in the same transaction that saves a new room. Cold attempts back off for about a minute, cleared by a new heartbeat. After ten empty minutes a helper checks for outstanding reservations and durable games under the same deployment lock, records sleep and uses the retirement shutdown sequence. Fly autostop stays off everywhere.

Tests on 256 MB shared-cpu-1x Fly machines on December 22, 2026 showed that targeted replay started both created and stopped machines with autostart disabled. Requests took 2.0–3.1 seconds including roughly one second of app startup. WebSocket upgrades worked. A six-second startup took 7.4–8 seconds even with a three-second replay timeout and fallback. The released client gives up after five seconds. All signed requests wait up to 750 ms for a sign-in slot. A saturated front records a connection alert and returns HTTP 503. A saturated helper drops its unclaimed ticket and returns HTTP 425 for a dispatched admission so the client can retry. Failed or timed-out sign-ins also release the ticket. A retry by the same verified person can recover an unused lobby key on the owning machine. Changed settings replace the unused lobby. A successful join by code closes that person’s unused solo invitation in either channel. The old owner removes it from memory at the next heartbeat. A rematch checks the previous seat and account again. The database stores only key digests.

On disposable local PostgreSQL, a 223-step game with rewind enabled took 241 ms to reconstruct and encode through the first download chunk. The normal client then fetched and validated the cached 3,696,500-byte file in 273 ms. These are separate timings from the selected-program test, run at background priority with release optimizations and the server’s test assertions enabled. The fixture build requires a development profile. Reconstruction and file encoding run on blocking workers. The one-game cache also serves record requests and earlier frames after authorization. Up to four requests can wait for it for up to one second. Excess requests receive HTTP 503.

A preference header can wake a stopped machine too. Clients forget the owner after a game ends or a room disappears. Test a full drain and rollback with a busy helper. See [Fly replay and preference semantics](https://docs.fly.io/networking/dynamic-request-routing) and [proxy startup](https://docs.fly.io/launch/autostop-autostart).

## State and limits

| State | Scope and behavior |
| --- | --- |
| Room, clock, turn, command receipts, rewind, chat, seat listeners and disconnect grace | Single slot. Recovery reconstructs its own games from Postgres. A missing front delays new admissions and between-game work. Running helper games still play. |
| Three unfinished rooms per person | Database transaction lock per account on creation or join across deployed slots and both channels. Registered programs are exempt. Legacy slot zero keeps its original checks. Join enforcement starts when the owner reports fleet support. Session claims additionally enforce one open visit across both channels when enabled. |
| Queue | Front only, 500 accounts and a 90-second retry window. Each waiting player reserves one vacancy across the eligible fleet. While the fleet is full, one database refusal answers everyone behind it for a second. Lost on restart or promotion. A second seat uses its existing room. |
| Sign-in, address and account limits | Each verifying process has independent failure and human windows of 120 per address per minute and 600 per program account. A dispatched admission verifies again on the helper. Aggregate allowances can grow with the fleet for routed requests. Program polling and ordinary creates always pass the front. Account service restrictions remain shared. |
| Program presence, named invites, publication semaphore | Front only. Poll presence expires in 30 seconds. Named lobbies recover from the owning log. Program registry, deck menus and later offers live in Postgres. |
| Human invitations and legacy rematches | Lookup includes rotated lobby codes. Both returning players reach the same new room even when the first went to a helper. An old seat is rechecked against the stored digest and finish time. |
| Session presence and proposals | Front handles 15-second contact and proposed changes. Offers, break chat, claims and score live in the shared directory. Only the selected channel stores proposed decks. A helper can consume a verified human acceptance in the deal transaction. Program deals stay on the front. |
| Replays, summary and statistics | Durable per channel with existing authorization, retention and practice exclusions. Beta stays out of public statistics. Each process has its own bounded reconstruction cache. |
| Owner hints | At most 4,096 dealt games per ingress process for 30 seconds. Replayed requests bypass that cache. Each heartbeat removes expired entries and retired or discarded destinations. Finished games, abandoned invitations, rematches and session changes use fresh routing. Hints never authorize a seat. |
| Capacity, sockets, authorization permits, requests, streams and alerts | Per machine. Each process samples CPU and memory, logs its own metrics and applies its own alert windows, including the daily limit. A helper that wakes empty sends no startup notice. Aggregate counts and alert volume can rise with the number of running machines. |
