# Sources and third-party notices

The app, rules engine and online server use the [GNU AGPL, version 3 or later](LICENSE). Third-party materials retain their own licenses.

## Rules and examples

The [One Piece game repository](docs/RULESET_OP.md) maintains the original rulebook, source links, Comprehensive Rules 1.2.1 document hash and dated format sources under AGPL-3.0-or-later. The [engine fixtures](tests/fixtures/) mirror the pinned game. Pebble Duel and the test cards are original examples. No published card catalog or pictures are included.

Unofficial; not affiliated with any card game publisher.

The engine's [random number generator](crates/tcggym-engine/src/rng.rs) implements `xoshiro256**` and `SplitMix64` from the public algorithm descriptions by David Blackman and Sebastiano Vigna.

## Font

Barlow Condensed, copyright 2017 The Barlow Project Authors, is distributed under the SIL Open Font License 1.1. The full notices accompany the [desktop app](apps/desktop/public/Barlow-LICENSE.txt) and [website](site/public/Barlow-LICENSE.txt).

## Libraries

The [Cargo lockfile](Cargo.lock) and [npm lockfile](package-lock.json) pin dependency versions. The tables group direct dependencies by their declared licenses.

| Rust libraries and tools | License |
| --- | --- |
| Hyper, hyper-util, http-body-util, jsonwebtoken, minisign-verify, open, Tokio, tokio-postgres, zip | MIT |
| Tauri, tauri-build, tauri-plugin-dialog, tauri-plugin-updater, Serde, serde_json, serde_path_to_error, wasm-bindgen, reqwest, getrandom, native-tls, postgres-native-tls, keyring, uuid, url, regex, image, flate2, tar, tempfile, semver, base64, httparse, sha2, blake2, time, p256 | MIT or Apache-2.0 |
| rustls | Apache-2.0 or ISC or MIT |
| ring | Apache-2.0 and ISC |

| Interface and build tools | License |
| --- | --- |
| React, React DOM, TanStack Router, Motion, Zustand, Tailwind CSS, Vite, Vitest, jsdom, Testing Library, React and Node type definitions | MIT |
| Tauri JavaScript API and CLI | Apache-2.0 or MIT |
| TypeScript | Apache-2.0 |
| Fontsource Barlow Condensed | OFL-1.1 |

Transitive dependencies include cssparser, cssparser-macros, dtoa-short, option-ext, selectors and Lightning CSS under MPL-2.0. The build uses [caniuse-lite](https://github.com/browserslist/caniuse-lite) by Ben Briggs and contributors, based on [Can I use](https://caniuse.com/) data by Alexis Deveria and contributors, under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

For the full dependency tree, run `cargo metadata --locked --format-version 1` and inspect the packages in the npm lockfile. Keep the license and copyright notices supplied with each dependency when distributing a build.

## 2026-12-17 — Gin Rummy and the knock-rummy rules family

The owner chose Gin Rummy as the second built-in game. Claude implemented a generic "rules family" extension to the engine (a ruleset may name a built-in mechanic and configure it with options instead of describing phases and actions), the first family `knock-rummy`, and the Gin Rummy pack with its fifty-two card files. The rules reference is the Gin Rummy page on pagat.com (https://www.pagat.com/rummy/ginrummy.html), including the common 25/25/25 bonus values it lists. The rules in `packs/gin-rummy/RULES.md` are written in our own words; no code or text was copied from that page or any other source. The meld optimiser, lay-off rule, scoring, program seat and tests are original to this repository. No new dependencies.

## 2026-12-17 — Room invitation wave

Codex added a 50-account invitation limit and waiting line from the owner's requirements. Local checks use disposable synthetic accounts. The production upgrade preserved the existing account and identity key. No live identifiers or credentials are included in the migration.

## 2026-12-17 — Hosted rooms

Codex adapted the public v2 seat client and referee for an owner-approved Fly deployment. The build uses the repository’s pinned public One Piece archive and Supabase's published Postgres root certificate. Limits, admission, log reconstruction and desktop settings use this repository's code. The Chicago tests use temporary sessions and the public test cards. Measurements are aggregate timings, byte counts and resource samples.

### Registered program invitations

The v2 invitation flow, seat checks and desktop selector are original extensions of this repository's room protocol. Tests use the existing public game fixtures and synthetic account IDs. Operator-installed catalogs and credentials stay outside source control and build inputs.
