# Switching hosted referees

Main and beta each have one release accepting games. Each release has one front door and zero or more helpers. Each machine has its own slot, clock, database session and writer lock. The same public address continues to work throughout the switch. The database retains the owner of each game and the retirement deadline across process restarts.

Use the channel's build instructions with a clean, pushed commit. Use only the build and push flags. A normal app-wide Fly deployment could replace a machine that still owns a game. Keep compatible rules and signed card lists installed for the entire replay window. Check migration compatibility with both versions, including a rollback. Run the following against disposable PostgreSQL before staging.

```sh
scripts/test-room-postgres.sh
scripts/test-room-postgres.sh --rollout
scripts/test-room-fleet.sh
```

## Stage and promote

Apply `20261222000000_referee_fleet.sql` after `20261220000000_referee_rollouts.sql`, before staging. Both schemas change together. The previous binary can still use its original heartbeat, routing and game SQL. Leave this migration in place on rollback. Stage older images with zero helpers. The initial production migration assigned both legacy machine IDs to slot zero. Slot zero requires a clear window and manual shutdown because the old binary cannot forward requests or retire itself. Keep its historical matches intact.

Point `TCGGYM_PSQL` at a trusted executable that runs psql as the migration owner. The referee login cannot create or promote releases. Use `fly`, `jq` and `curl` from the operator machine. Run each command independently. In this example slot 1 is active and slots 10 through 17 are unused. Substitute the current and next slot numbers and the verified registry digest. Use `beta` and the beta registry for beta.

```sh
deploy/rooms/rollout.sh main status
deploy/rooms/rollout.sh main stage 10 "registry.fly.io/tcggym-rooms@sha256:$DIGEST"
deploy/rooms/rollout.sh main status
```

Stage reads the channel’s machine size, memory, helper count, idle time, front share and limits from `fly.toml`. An optional final integer overrides the helper count, for example `stage 10 "$IMAGE" 0`. The first slot is the front door. Helpers occupy the next consecutive slots. The script verifies each machine’s digest and service settings, registers all slots in one transaction, and starts only the front. Check for unregistered machines by name if staging is interrupted. Never assign their IDs to another slot.

Status reports slot, parent front, phase, machine, heartbeat age, accepting flag, reported rooms, sleep flag, earliest retry, open lobbies, active games, drain start and retirement time. A sleeping helper can have a missing or old heartbeat. A newly promoted helper reports capacity on its next pulse. Check the candidate digest, Fly HTTP check, database heartbeat, signed-in read and compatibility with registered programs. Verify the current channel's settings before staging. The script inherits the remaining service and environment switches from the active front. Any other new switch or service change requires an explicit configuration review.

A warming machine forwards requests to the current owner. Promotion rechecks the expected owner, recent heartbeat and absence of waiting rooms throughout the outgoing group, including unclaimed program invitations. Wait for any pending lobby to start or expire before retrying. A full-capacity waiting line and program presence are process-local and may need a refresh. Admission racing the switch may require a retry.

```sh
deploy/rooms/rollout.sh main promote 10 1
deploy/rooms/rollout.sh main status
```

Check sign-in, program polling, prior records and reconnects through the public address. Each new game and rematch goes to the current owner. Fly replays ongoing seat requests to the original owner. Authorization still runs at the destination. On a failed owner, restart its same machine and verify the lock, recovery and health. Another release cannot take over an unfinished match.

## Rollback and retirement

To switch back while the old owner is healthy and draining, run `deploy/rooms/rollout.sh main promote 1 10`. Promotion and rollback change all helpers with their front in one transaction. Rollback cancels the previous retirement deadline. After retirement, stage a compatible build under a fresh slot. Builds from before December 22, 2026 accept at most 250 rooms, so set `TCGGYM_MAX_ROOMS` in `fly.toml` to the value they ran with (30 on main, 10 on beta) before staging one. Never reuse a retired slot.

A draining release keeps playing until empty. Only this phase enables the 24-hour backstop. Use the latest of drain start, deal and last committed command. Polling, chat, clock checkpoints and restarts give no extension. Normal timeouts still run. The room lock, revision and database check protect a concurrent move or rollback. A server closure preserves the record and awards neither player a win, loss or draw.

After at least one minute of draining, the old front checks for a healthy successor and no unfinished rooms anywhere in its group. It retires the entire group together. Running machines drop readiness, forward late requests for 35 seconds, then wait for connections and writes to finish before exiting successfully. Each current or draining front stays awake, including beta. Verify stopped state and cordon retired helpers after the drain. They retain autostart for wake during service, and a later accidental start exits on its first heartbeat. Keep historical ownership rows.

## Capacity and cost

Main uses one shared-cpu-1x with 256 MB at rest. Its first 90 rooms leave 40 places for programs. Seven helpers with 130 places each bring the ordinary ceiling to 1,000. Beta defaults to a single 130-room machine. These are configured ceilings. CPU allowance, withheld time, memory and connection pressure may reduce them. The [previous measurements](../../docs/LOAD_TEST.md) used a different machine size. Verify cold recovery, long games with rewind, downloads and simultaneous reconnects at 256 MB. Set `memory = "512mb"` before staging if the smaller size lacks headroom.

Keep a TLS session connection per running machine. The main and beta logins each have 15 pooler connections. With two fronts, **13 helpers total** fit, or **six per release** for two equally sized fleets that can both be fully awake. Main provisions seven per release. The dispatcher postpones the fourteenth helper wake while the old group drains. It counts recent pulses, pending starts, forwarding sleepers and unfinished games. Never stage a third release. Check actual session counts before promotion or manual starts. Allow for stale connections after crashes, and verify the proxy never starts extra helpers independently. Use six per release if all machines must fit even on simultaneous restarts.

The front tries local space first, then the lowest available running helper, then a cold helper. Each overflow gets a short-lived, single-use reservation bound to its authenticated account and destination. The dispatcher counts committed rooms and pending requests under database locks. The local room lock checks pressure and the hard limit again through commit. A failed replay returns to the front with `fly-replay-failed` and the player gets the usual 425 queue response. Cold attempts back off for about a minute, cleared by a new heartbeat. After ten empty minutes a helper checks for outstanding reservations and durable games under the same deployment lock, records sleep and uses the retirement shutdown sequence. Fly autostop stays off everywhere.

Before relying on this on Fly, verify a targeted replay starts a **created** helper and a **stopped** helper and preserves the request, authorization, replay state and client address. Test helper → front → helper, WebSocket upgrade, failed wake fallback and legacy clients’ five-second deadline. The replay timeout is three seconds. The isolated `wake` function in `host/rollout.rs` is where to change the startup mechanism. Test a full drain and rollback with a busy helper. Confirm no starts from ordinary proxy balancing during quiet time. See [Fly replay and preference semantics](https://docs.fly.io/networking/dynamic-request-routing) and [proxy startup](https://docs.fly.io/launch/autostop-autostart).

## State and limits

| State | Scope and behavior |
| --- | --- |
| Room, clock, turn, command receipts, rewind, chat, seat listeners and disconnect grace | Single slot. Recovery reconstructs its own games from Postgres. A missing front delays new admissions and between-game work. Running helper games still play. |
| Three unfinished rooms per person | Database transaction lock per account on creation or join across deployed slots and both channels. Registered programs are exempt. Legacy slot zero keeps its original checks. Session claims additionally enforce one open visit across both channels when enabled. |
| Queue | Front only, 500 accounts and a 90-second retry window. Lost on restart or promotion. A second seat uses its existing room. |
| Sign-in, address and account limits | Each verifying process has independent failure and human windows of 120 per address per minute and 600 per program account. A dispatched admission verifies again on the helper. Aggregate allowances can grow with the fleet for routed requests. Program polling and ordinary creates always pass the front. Account service restrictions remain shared. |
| Program presence, named invites, publication semaphore | Front only. Poll presence expires in 30 seconds. Named lobbies recover from the owning log. Program registry, deck menus and later offers live in Postgres. |
| Human invitations and legacy rematches | Lookup includes rotated lobby codes. Both returning players reach the same new room even when the first went to a helper. An old seat is rechecked against the stored digest and finish time. |
| Session presence and proposals | Front handles 15-second contact and proposed changes. Offers, break chat, claims and score live in the shared directory. Only the selected channel stores proposed decks. A helper can consume a verified human acceptance in the deal transaction. Program deals stay on the front. |
| Replays, summary and statistics | Durable per channel with existing authorization, retention and practice exclusions. Beta stays out of public statistics. Each process has its own bounded reconstruction cache. |
| Owner hints | At most 4,096 dealt games per ingress process for 30 seconds. Replayed requests bypass that cache. Finished games, abandoned invitations, rematches and session changes use fresh routing. Hints never authorize a seat. |
| Capacity, sockets, authorization permits, requests, streams and alerts | Per machine. Each process samples CPU and memory, logs its own metrics and applies its own alert windows, including the daily limit. Waking can send a startup notice. Aggregate counts and alert volume can rise with the number of running machines. |
