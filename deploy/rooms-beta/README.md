# Beta room referee

Rooms in a beta format of the beta rules (for example Red Bull Double DON!!) run on their own referee, `tcggym-rooms-beta` (`https://tcggym-rooms-beta.fly.dev`). Every other room, including Standard rooms made by a player with Beta rules on, stays on the [main referee](../rooms/README.md).

## How it differs from the main referee

- **Beta game records** (`TCGGYM_ROOM_RECORDS=beta`). Beta games are saved like any other game, with history, replays and downloads, in the same database but in their own `game_beta` schema (migration `supabase/migrations/20261218030000_beta_records.sql`). The beta referee signs in as its own role, `tcggym_beta_referee`, which can reach only `game_beta`, keeps its own uptime row, and takes its own writer lock, so it runs next to the main referee. Every match and summary row is marked `beta`. Statistics, bounty and leaderboards read only the main `game` schema, so beta games never count. The main referee never loads a beta game.
- **Records off, as a fallback** (`TCGGYM_ROOM_RECORDS=off`, no `TCGGYM_DATABASE_URL`). No database: rooms live in memory until they expire or the machine stops, with no history or downloads. Beta formats always use one of these two settings, never the main records.
- **Beta formats only** (`TCGGYM_ROOM_FORMATS=beta`). It loads the beta rules (`TCGGYM_ROOM_PACKS`) and the card releases, keeps only games in a beta format, and refuses rooms in any other format.
- **Stops when idle.** One `shared-cpu-1x` machine with 512 MB, `auto_stop_machines = "stop"`, `min_machines_running = 0`, automatic start on. The first request after a stop waits while the machine starts; the desktop allows 20 seconds for it.
- **Lower limits.** `TCGGYM_MAX_ROOMS=10`, `TCGGYM_MAX_CONNECTIONS=32`, proxy limits soft 28 and hard 36.
- **Same sign-in checks.** `TCGGYM_SUPABASE_PROJECT_REF` and `TCGGYM_SUPABASE_PUBLISHABLE_KEY` as Fly secrets, as on the main referee, plus `TCGGYM_DATABASE_URL` for the `tcggym_beta_referee` login (a TLS session connection on port 5432, like the main referee). No alert secrets: with automatic stops, start and stop notices would arrive on every idle cycle.

## How the app finds it

A new room in a beta format goes to the beta referee. A join code is looked up on the main referee first, then on the beta referee. Online history lists the games from both referees, newest first, and a replay download that the main referee doesn't have is fetched from the beta referee. A player without Beta rules who enters the code of a beta room reads "This room uses a beta format. Turn on Beta rules in Settings to join." Rooms in a format with resource variants name the variant engine identity from `WIRE_ENGINES` (0.2.3 for 0.2.3 and later), so players on any of those versions meet each other and the beta referee. Each new app version adds its row there (0.3.2: `("0.3.2", "0.1.40", "0.2.3")`). If a version plays those games differently, give it a new identity and redeploy the beta referee with it.

## Build and deploy

Set `TCGGYM_ONEPIECE_ARCHIVE` and `TCGGYM_CARD_RELEASES_DIR` as for the main referee, plus `TCGGYM_BETA_RULES_ARCHIVE` (the beta rules release tar) and `TCGGYM_BETA_RULES_SHA256` (the SHA-256 published with it). Run from the checkout root after committing changes:

```sh
build=$(mktemp -d)
deploy/rooms-beta/context.sh "$build/context"
(cd "$build/context" && flyctl deploy -a tcggym-rooms-beta --remote-only --depot=true --ha=false --strategy immediate)
curl -fsS https://tcggym-rooms-beta.fly.dev/healthz
```

Deploy again whenever a new beta rules release is published, before players update to it: a room names its exact rules version.
