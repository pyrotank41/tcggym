# Switching hosted referees

Main and beta each have one release accepting games. Each release runs on a separate machine and has its own writer lock. The same public address continues to work throughout the switch. The database retains the owner of each game and the retirement deadline across process restarts.

Use the channel's build instructions with a clean, pushed commit. Use only the build and push flags. A normal app-wide Fly deployment could replace a machine that still owns a game. Keep compatible rules and signed card lists installed for the entire replay window. Check migration compatibility with both versions, including a rollback. Run the following against disposable PostgreSQL before staging.

```sh
scripts/test-room-postgres.sh
scripts/test-room-postgres.sh --rollout
```

## Stage and promote

Apply migration `20261220000000_referee_rollouts.sql` once. The initial production migration assigned both legacy machine IDs to slot zero. Slot zero requires a clear window and manual shutdown because the old binary cannot forward requests or retire itself. Keep its historical matches intact.

Point `TCGGYM_PSQL` at a trusted executable that runs psql as the migration owner. The referee login cannot create or promote releases. Use `fly`, `jq` and `curl` from the operator machine. Run each command independently. In this example slot 1 is active and 2 is unused. Substitute the current and next slot numbers and the verified registry digest. Use `beta` and the beta registry for beta.

```sh
deploy/rooms/rollout.sh main status
deploy/rooms/rollout.sh main stage 2 "registry.fly.io/tcggym-rooms@sha256:$DIGEST"
deploy/rooms/rollout.sh main status
```

Status reports slot, phase, machine, heartbeat age, open lobbies, active games, drain start and retirement time. Check the candidate digest, Fly HTTP check, database heartbeat, signed-in read and compatibility with registered programs. Verify the current channel's settings before staging. The script takes the room, connection, CPU share and proxy limits from the channel's `fly.toml` in this checkout, and inherits the rest of the active service and environment switches. Any other new switch or service change requires an explicit configuration review.

A warming machine forwards requests to the current owner. Promotion rechecks the expected owner, recent heartbeat and absence of waiting rooms, including unclaimed program invitations. Wait for any pending lobby to start or expire before retrying. A full-capacity waiting line and program presence are process-local and may need a refresh. Admission racing the switch may require a retry.

```sh
deploy/rooms/rollout.sh main promote 2 1
deploy/rooms/rollout.sh main status
```

Check sign-in, program polling, prior records and reconnects through the public address. Each new game and rematch goes to the current owner. Fly replays ongoing seat requests to the original owner. Authorization still runs at the destination. On a failed owner, restart its same machine and verify the lock, recovery and health. Another release cannot take over an unfinished match.

## Rollback and retirement

To switch back while the old owner is healthy and draining, run `deploy/rooms/rollout.sh main promote 1 2`. This cancels the previous retirement deadline. After retirement, stage a compatible build under a fresh slot. Builds from before December 22, 2026 accept at most 250 rooms, so set `TCGGYM_MAX_ROOMS` in `fly.toml` to the value they ran with (30 on main, 10 on beta) before staging one. Never reuse a retired slot.

A draining release keeps playing until empty. Only this phase enables the 24-hour backstop. Use the latest of drain start, deal and last committed command. Polling, chat, clock checkpoints and restarts give no extension. Normal timeouts still run. The room lock, revision and database check protect a concurrent move or rollback. A server closure preserves the record and awards neither player a win, loss or draw.

After at least one minute of draining, an empty owner checks for a healthy successor, marks itself retired, drops readiness, forwards late requests for 35 seconds and waits for connections and writes before exiting. Verify the Fly state is stopped. Clean exit and disabled automatic startup keep the retired machine offline. Stopped machines and historical ownership rows remain available for inspection. Each current or draining release stays awake, including beta, so the retirement check runs even without client traffic.
