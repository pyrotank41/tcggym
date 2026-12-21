# Games and updates

Gin Rummy ships directly from the [included game folder](../packs/gin-rummy/). Its standard deck is fixed.

## Legacy room declarations

Any game can declare `"online_rooms": true` in its pack manifest. The desktop and referee use the same declaration. The game maker is responsible for compatibility. See [the pack guide](GAME_AUTHORS.md#online-rooms).

Three signed rules releases predate the field. The engine reads the [legacy declarations](../crates/tcggym-engine/src/legacy_online_rooms.rs) only when the field is missing. The game ID, pack ID and rules release must all match.

| Game ID | Pack ID | Rules releases declaring rooms |
| --- | --- | --- |
| `onepiece` | `onepiece-ruleset` | `0.1.0`, `0.1.1`, `0.1.2-beta.1` |

An attached card list leaves the rules release unchanged. The lookup preserves the original bytes, signatures and room fingerprints. An explicit `false` always takes precedence. These releases also declare `"life_tiebreaks": true` for the tournament clock. The next One Piece rules release should include both `"online_rooms": true` and `"life_tiebreaks": true`. Retire the legacy entries when the corresponding signed releases are no longer served or needed for recovery.

## Building One Piece

The [game repository](https://github.com/pyrotank41/tcggym-onepiece) owns the rules, dated formats and two decks of invented cards. The [build pin](../crates/tcggym-app/onepiece.json) records the reviewed commit, version, repository, archive SHA-256 and download and feed URLs. The verified badge is reserved for trusted catalog packages. Loading a folder cannot replace it.

Desktop 0.3.7 builds do not fetch or embed One Piece rules. No game-related environment variable is needed to build the desktop. Gin Rummy remains included. On desktop, One Piece installs from the publisher's signed, pinned release in `onepiece.json`, then receives signed updates. After installation it works offline. A first launch without internet cannot install One Piece; existing installed games and older bundled versions remain available.

Rust tests use a test-only fixture dependency, separate from production builds. Hosted referee images explicitly enable game embedding; their reviewed pinned archive and room compatibility checks remain separate from desktop packaging. The private card importer takes `--rules DIR` pointing at the separate game checkout.

The desktop release workflow runs platform tests with isolated fixtures, preserves the separate two-desktop/referee tests, and checks the actual Mac app and Windows executable for embedded rule payloads. Release configuration rejects extra bundle resources and sidecars. These packaging checks supplement the publisher's signature, archive SHA-256 and engine validation; they do not replace them. `node scripts/release.mjs rules DIR v0.3.7` remains the separate publisher-artifact check (the tag follows the desktop version; game version follows the pin).

For later upgrades change the commit, version, URL and SHA-256 together. Refresh the fixtures and append a digest to `bundled_sha256`. Keep all previous entries. This digest covers the compact UTF-8 JSON array of sorted [path, text] pairs after normalization. The game release script prints this digest and the build reports its computed value on mismatch. Verify the archive against the reviewed release first.

To verify a candidate on the release computer, set `TCGGYM_GAME_CANDIDATE` to its dist directory and run `cargo test -p tcggym-desktop --lib verify_release_candidate -- --ignored`. It uses the production verification key by default. For a dry run with a throwaway key, point `TCGGYM_GAME_TEST_PUBLIC_KEY` at the signer’s public key file. Only the test reads this override.

### Library behavior in 0.3.7

The desktop and website read [the same catalog](../packages/games.json). The game identifier matches Community listings. The package identifier selects the rules. Only the native installer can choose download locations from the trusted signed metadata. The first installation stays hidden until the signed game and a compatible signed card list both pass validation. An interrupted installation can reuse the verified download on retry.

Removing a game takes it off Home and pauses background updates. It keeps versioned files for offline reinstallation, saved games and replays. Previously bundled copies are checked against the pinned contents digests. The directory offers Restore when it finds old installation files without usable rules.

To check a published release in a disposable profile, run `cargo test --locked -p tcggym-desktop --lib directory_public_download -- --ignored --nocapture`. The test downloads public data and exercises a local game, recovery and offline reinstallation. Build the hosted referee with `cargo build --locked -p tcggym-server --features hosted-game`. Keep that build separate from the desktop.

## Updates and history

On desktop the automatic updates switch controls both checks. The app checks for games at launch and every 24 hours. Unreachable feeds leave the installed game available. Joining a room explicitly can also request the version named in its invitation.

The signed envelope contains a payload string and a base64 Tauri signature. The desktop verifies the exact payload with its pinned app update key before trusting the ID, version, minimum engine, URL, digest or note. Using the existing signer keeps the private key on the same release computer. The signature covers the archive through its SHA-256. The loader rejects unsupported pack formats and engines, unsafe paths, links, duplicates and oversized archives. It unpacks the JSON in memory. It stores the original archive and signed envelope together under `game-releases/<version>/` in the app data folder and verifies them again offline. Earlier bundled games stay under `bundled-games/` and are checked against the embedded digest table.

An open game holds its original catalog. A later game can use the latest compatible version. **Standard Regulation** defaults to the latest list in effect on the UTC date. **Previous ban list** selects its predecessor. Upcoming rotations and restrictions show their start dates. **Extra Regulation** allows every block. Both formats check banned cards, banned pairs and copy limits. The deck screen lists each format a deck qualifies for.

When importing cards, point `tcggym-op-import --rules` at the pinned game checkout. The importer reads the block on the card or looks up its set prefix or promo number in `ruleset/blocks.json`. Updated numbers take precedence over printed icons. Standard rejects missing block data and gives the rotation date for a block that has left the format.

Saves and replays store pack version, catalog fingerprint and deck formats. Rebuilding checks these fields and stops if the recorded game is unavailable.

## Preview cards (beta)

**Beta rules (test formats)** in **One Piece → Game settings** is off by default. When it is on, the same check also reads the signed beta feed named in the build pin (`beta_feed`). Betas use pre-release versions such as `0.1.2-beta.1`. The stable feed may only name stable versions and the beta feed only betas. Both use the same signature checks, minimum engine and storage under `game-releases/<version>/`. Semver sorts a beta below its own stable version, so the official release supersedes it. A beta player gets the higher of the two.

A beta contains the stable rules, a **Preview** format for each dated Standard (same blocks, bans and pairs, plus preview cards) and any preview test cards. Real preview cards come only from the beta channel of the [card list](CARD_DOWNLOAD.md) (`onepiece-cards-beta.json` in tcggym-onepiece-cards), read when the same setting is on. Each card has `"status": "preview"`. The app adds them only on top of beta rules. Standard and Extra Regulation reject preview cards with a reason. The deck builder, card view and match details show a **Preview** mark, the note "Officially revealed, not yet released. Text and rules support may change." and **Report a problem with this card**. That opens a pre-filled public issue with the card number and game version.

Switching never changes an open match or room. It applies at the next game. Turning it off returns new games to the latest stable version. Installed betas stay on disk, so saves and replays keep their recorded version and Preview format. If that version is missing, the app names it and says it is a beta instead of using other rules. Rooms compare the beta version like any other. A mismatch names the version as a beta. Operators add the beta release directory to `TCGGYM_ROOM_PACKS` like any other.

## Rooms

The [seat protocol](SEAT_API.md) fixes the engine, pack version, core rules version, catalog fingerprint and format when the host creates the room. A joiner reads the invite manifest before admission. Missing versions come only from the pinned publisher's versioned signed release. The client and referee both reject mismatches. Record playback rebuilds that same catalog and verifies the final result.

The referee loads games that declare rooms and have two seats. It serves each game’s default and dated formats on their matching channel, including undated beta formats on the beta referee. Operators can supply additional reviewed release directories in `TCGGYM_ROOM_PACKS`, separated by the system path separator. Verify the signed release and SHA-256 before extracting it into a dedicated directory. Keep the old directories and restart the server with the full list so stored rooms and records can be restored.

The server also loads signed One Piece card list releases from `TCGGYM_CARD_RELEASES`, a directory laid out like the desktop's `card-releases/<version>/{signed.json, cards.tar}`. It verifies each with the pinned key at startup and combines each card release only with compatible versions of its target pack in the same shared way as the desktop, so game hashes match. The hosted server has them baked into its image. See [One Piece cards](CARD_DOWNLOAD.md#online-rooms).

Unofficial; not affiliated with any card game publisher.
