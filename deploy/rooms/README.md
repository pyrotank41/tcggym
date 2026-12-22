# Chicago room referee

Each release has one front door and optional helpers. Each machine has one PostgreSQL session, clock and writer lock. Use the [release switch](ROLLOUT.md) to move new games to a verified release and automatically retire the previous owner. Keep a single current release per channel.

## Runtime

- Provide `TCGGYM_DATABASE_URL`, `TCGGYM_SUPABASE_PROJECT_REF` and `TCGGYM_SUPABASE_PUBLISHABLE_KEY` with `fly secrets set --stage -a tcggym-rooms` using the owner's protected setup process. Keep credentials out of build inputs, scripts, logs and shell history. Use the dedicated referee role and a TLS session connection on port 5432. The image pins Supabase's public CA. Transaction pooling cannot hold the writer lock.
- A non-loopback bind requires `TCGGYM_ROOM_HOSTED=1`, verified account configuration and a real database lock. Fly terminates TLS and redirects HTTP to HTTPS. The health check is `GET /healthz`. Process failure or loss of the database connection removes readiness.
- Any signed-in account that accepted the current agreement can play. Blocks live in `tcggym_private.blocked_accounts` or as Supabase Auth bans ([how to block](../../docs/ACCOUNTS.md#block-an-account)). The One Piece card download uses the same rule. Invitations, their 50 slots and `tcggym_private.invite_queue` now gate only program allowlists.
- Abuse limits (see [scope across machines](ROLLOUT.md#state-and-limits)): each person can hold three unfinished rooms (registered program accounts are exempt), and each client address (`Fly-Client-IP`) shares 120 sign-in-checked requests a minute for people. Registered programs have 600 a minute per account across addresses. Failed sign-ins are capped separately at 120 a minute per address. Moves, reads and status polls use none of these allowances. Supabase Auth applies its own sign-in and email limits; check them under **Authentication → Rate Limits** before release.
- `TCGGYM_MAX_ROOMS=130` per machine reserves capacity for the joining seat. An authenticated creator who encounters the limit has 90 seconds to retry to keep their place. A free slot goes to a waiting account first. This queue is in memory and holds 500 accounts. `TCGGYM_MAX_CONNECTIONS=512` caps ordinary requests in progress. Live update streams have their own limit, two and a quarter per room plus eight, and at most three per seat. Fly's proxy limit counts requests and streams (soft 840, hard 860) so the referee, not the proxy, answers when busy. Without it, Fly applies about 25 connections and drops the rest. The room limit is a ceiling, not a promise. A shared CPU may be busy 6.25% of the time and saves what it leaves unused, up to 500 seconds; `TCGGYM_CPU_SHARE` states that share. The referee tracks what is saved, and new games wait in the queue whenever the games in progress, allowing for them to cost half as much again as they grow longer, would use it up within 30 minutes. The first 50 games never wait for this. New games also wait while the machine has less than 48 MiB available. Existing decisions, reconnections and the second seat of an admitted room retain priority. The desktop shows “Online play is busy right now. You're in the queue; we'll keep trying.” and retries every 20 seconds. Other refusals read “busy” (503) or “having trouble” (500, 502, 504, including Fly's proxy and the account service), and a missing connection says offline play still works.
- A restart resumes each unfinished game with the round time it had and at least 90 seconds of grace per player. An abandoned game ends by its clock: a timed game by the normal round rules, an untimed one after 30 minutes without the player to move, with no winner. Only waiting and unfinished games count toward `TCGGYM_MAX_ROOMS`.
- The referee reuses connections, closing them after 15 seconds idle (longer than the proxy's pool of about 4 seconds). When fewer than a quarter of its sockets are free, it answers once and closes. Each request has 5 seconds.
- Each room's changes are committed in order under that room's turn. Commits for different rooms overlap on the single writer session. Locally this raised fast-pace capacity from about 47 to about 200 moves per second with a 13 ms database round trip. At fast pace the request budget, then CPU, is the next limit.
- The referee keeps two recent positions per seat. Older replies are reconstructed from the durable log after checking the seat and command. Inspect aggregate `capacity` lines in the app's logs and the [test results](../../docs/LOAD_TEST.md) before changing limits.

## Developer alerts

The referee emails the developers when the room queue engages, connection or request limits refuse work, database writes fail or take over a second, the account service is unreachable, a handler panics, the CPU allowance is throttled for a minute, or the process starts or stops on an error. Each alert type sends at most one email per 15 minutes, then a short recovery note after 5 quiet minutes. All alerts together stop at 24 a day. Start and stop notices use a Resend idempotency key per machine and 15 minutes, so a restart loop also sends at most one email per 15 minutes. Alerts contain counts, timings and the machine ID only. Sending runs on separate tasks with a 10-second timeout and never delays game requests.

Set these as Fly secrets with the owner's protected setup process:

- `TCGGYM_ALERT_RESEND_KEY`: a Resend API key allowed to send from the verified `mail.tcggym.org` domain.
- `TCGGYM_ALERT_TO`: the address to notify, `contact@tcggym.org`.
- Optional `TCGGYM_ALERT_FROM`: defaults to `TCGgym rooms <alerts@mail.tcggym.org>`.
- Optional `TCGGYM_ALERT_DISCORD_WEBHOOK`: a `https://discord.com/api/webhooks/…` URL. Works alongside or instead of email.

Without them the referee logs `alerts off` once and sends nothing. Look for `alerts on via email` in the logs after deploy, and expect one “Referee started” email per deploy. Helpers report a start only when they come back with games. Fly's proxy can refuse connections before they reach the referee; watch Fly's own metrics for that case.

## Build and deploy

Set `TCGGYM_ONEPIECE_ARCHIVE` to the local pinned release tar and `TCGGYM_CARD_RELEASES_DIR` to the card release folder (see [Card data](#card-data)). The build checks the rules hash and game contents. Run these commands from the checkout root after committing changes.

```sh
build=$(mktemp -d)
deploy/rooms/context.sh "$build/context"
(cd "$build/context" && flyctl deploy -a tcggym-rooms --remote-only --depot=true --build-only --push)
# Stage the image by digest and promote it following deploy/rooms/ROLLOUT.md.
flyctl checks list -a tcggym-rooms
curl -fsS https://tcggym-rooms.fly.dev/healthz
```

Remove the temporary build context after deployment. Release 1 enables online play by setting `VITE_TCGGYM_ONLINE=1` for **both** Vite and Cargo during desktop packaging, alongside the public account configuration. The native client permits only `https://tcggym-rooms.fly.dev` and, for rooms in beta formats, `https://tcggym-rooms-beta.fly.dev` ([beta referee](../rooms-beta/README.md)) for hosted sessions. Leave the switch unset for local development. The [loopback test](../../docs/ONLINE_PLAY.md#try-a-local-room) runs separately.

Keep the private game schema outside the Data API. Replay access closes after 720 hours even before physical cleanup. The owner-only cleanup function remains unscheduled. Check report holds before adopting a schedule.

## Card data

The hosted referee loads the public One Piece card releases baked into the image at `/srv/card-releases` (`TCGGYM_CARD_RELEASES` in `fly.toml`). Each release is a folder `<version>/` with `signed.json` (the signed feed `onepiece-cards.json` of that release) and `cards.tar` (`tcggym-onepiece-cards-v<version>.tar`). At start the referee checks every release with the pinned app update key from `apps/desktop/src-tauri/tauri.conf.json`, the same key the desktop uses, and refuses to start if one fails. It then serves each rules version alone and combined with each card release, through the same code as the desktop, so room versions such as `0.1.1+cards.1.0.0` match exactly.

To add a card release:

1. Download `onepiece-cards.json` and `tcggym-onepiece-cards-v<version>.tar` from the release `v<version>` of [tcggym-onepiece-cards](https://github.com/pyrotank41/tcggym-onepiece-cards/releases). Keep every earlier version: rooms, saves and replays made with it still need it.
2. Store them as `<folder>/<version>/signed.json` and `<folder>/<version>/cards.tar`.
3. Set `TCGGYM_CARD_RELEASES_DIR=<folder>` for the build. `context.sh` checks each folder's name and `cards.tar` SHA-256 against its signed feed before copying it into the build context.
4. Build and deploy as below, then look for the new version in a hosted room's game version.

Deploy the room server with a new card release before publishing that release's feed. Otherwise players who update first can't create online rooms until the server has it.

For named invitations, deploy referee 0.3.4 or later on both channels before enabling the new desktop flow. Older referees require an explicit program selection at Ready. See [program terms and compatibility](../../docs/SEAT_API.md#invite-a-registered-program).

The referee checks each card release's `min_engine` against its own version and won't start if one is newer. Build the image from that app version or later: card list 1.1.0 needs 0.3.3. The beta referee loads the same card releases, so rebuild it the same way before the feed goes out.

Beta card releases (`<version>-beta.N`) work the same way; add them only while their beta rules are offered. `TCGGYM_ROOM_PACKS` still accepts unpacked rules releases for operators; card data never goes there, and a community card source is never on the server.

The `room_catalog` volume that held the earlier private catalog is no longer mounted. Detach it, but keep it until older rooms and replay records made with it have been checked against the public 1.0.0 card data (they should match exactly). Never put pictures or credentials in the build context.

The [fleet configuration](ROLLOUT.md#capacity-and-cost) targets 256 MB per machine. The earlier single shared CPU machine used 1 GiB with the full card list installed. The [December 22 load test](../../docs/LOAD_TEST.md#a-thousand-games-on-one-shared-cpu-22-december-2026) measured this size. Memory allows more than 1,000 games. The shared CPU allowance is the limit: about 140 games at human pace can continue indefinitely, and a rested machine should take a rush of about 650 before new games queue. Restarting with 958 open games took 17 seconds. It used public test decks.

## Invite a player

Online play and the One Piece card download need no invitation. Invite a player only for a program allowlist. Run `python3 scripts/invite-player.py --project "$PROJECT_REF" --token-file "$OPERATOR_TOKEN_FILE"` from the checkout root and enter the verified email on standard input. Add `--discord` to enter a linked numeric Discord user ID instead. The account must already exist. `--one-piece` still records a `one_piece_access` grant, which cards no longer need. Repeating the command is safe. The database assigns a free wave slot or returns **Queued**. The player still needs to accept the current agreement.

With separate approval for a particular program, add `--append-accepted-id /absolute/private/allowlist` to append only an invited and terms-accepted player's public ID. Use a dedicated file with mode 0600 outside the checkout. Repeat after acceptance or queue promotion. The operator token stays on the operator's machine. Never put it in a client, program or command argument.
