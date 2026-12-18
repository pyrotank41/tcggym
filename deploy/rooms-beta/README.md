# Beta room referee

Rooms in a beta format of the beta rules (for example Red Bull Double DON!!) run on their own referee, `tcggym-rooms-beta` (`https://tcggym-rooms-beta.fly.dev`). Every other room, including Standard rooms made by a player with Beta rules on, stays on the [main referee](../rooms/README.md).

## How it differs from the main referee

- **Game records off** (`TCGGYM_ROOM_RECORDS=off`). No database: rooms live in memory, with every position kept for review until the room expires. There is no match history, download or post-game record for beta rooms. A restart or an idle stop ends the rooms on it.
- **Beta formats only** (`TCGGYM_ROOM_FORMATS=beta`). It loads the beta rules (`TCGGYM_ROOM_PACKS`) and the card releases, keeps only games in a beta format, and refuses rooms in any other format.
- **Stops when idle.** One `shared-cpu-1x` machine with 512 MB, `auto_stop_machines = "stop"`, `min_machines_running = 0`, automatic start on. The first request after a stop waits while the machine starts; the desktop allows 20 seconds for it.
- **Lower limits.** `TCGGYM_MAX_ROOMS=10`, `TCGGYM_MAX_CONNECTIONS=32`, proxy limits soft 28 and hard 36.
- **Same sign-in checks.** `TCGGYM_SUPABASE_PROJECT_REF` and `TCGGYM_SUPABASE_PUBLISHABLE_KEY` as Fly secrets, as on the main referee. No database login and no alert secrets: with automatic stops, start and stop notices would arrive on every idle cycle.

## How the app finds it

A new room in a beta format goes to the beta referee. A join code is looked up on the main referee first, then on the beta referee. A player without Beta rules who enters the code of a beta room reads "This room uses a beta format. Turn on Beta rules in Settings to join." Rooms in a format with resource variants name the app version as their engine, so the beta referee must run the same app version as the players. Redeploy it with each app release that changes the engine.

## Build and deploy

Set `TCGGYM_ONEPIECE_ARCHIVE` and `TCGGYM_CARD_RELEASES_DIR` as for the main referee, plus `TCGGYM_BETA_RULES_ARCHIVE` (the beta rules release tar) and `TCGGYM_BETA_RULES_SHA256` (the SHA-256 published with it). Run from the checkout root after committing changes:

```sh
build=$(mktemp -d)
deploy/rooms-beta/context.sh "$build/context"
(cd "$build/context" && flyctl deploy -a tcggym-rooms-beta --remote-only --depot=true --ha=false --strategy immediate)
curl -fsS https://tcggym-rooms-beta.fly.dev/healthz
```

Deploy again whenever a new beta rules release is published, before players update to it: a room names its exact rules version.
