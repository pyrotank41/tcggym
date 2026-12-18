# Desktop releases

Publish the [signed game release](GAMES.md) first. Check that the archive, checksum and signed feed match the app’s game pin. The desktop workflow runs only on new `v*` tags from the public `pyrotank41/tcggym` repository. Pull requests run the separate CI workflow without release secrets.

## Credentials

Set repository Actions secrets from protected files. Never commit credentials or paste them into a command line.

- `APPLE_CERTIFICATE` contains the base64 Developer ID Application certificate and private key exported as a .p12. Set `APPLE_CERTIFICATE_PASSWORD` and the complete `APPLE_SIGNING_IDENTITY` including the team ID.
- Set `APPLE_TEAM_ID`, `APPLE_API_ISSUER`, `APPLE_API_KEY` (key ID) and `APPLE_API_KEY_CONTENT` (the complete .p8 text). The Mac job writes the key into a temporary file and sets `APPLE_API_KEY_PATH`.
- Set `TAURI_SIGNING_PRIVATE_KEY` to the contents of the updater key matching the app’s public key. Set `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` for an encrypted key. The rules feed uses the same signing key.
- Supply `TCGGYM_SUPABASE_PROJECT_REF` and `TCGGYM_SUPABASE_PUBLISHABLE_KEY` from the same account project as the referee and card issuer. Both values ship in the app. Use only the public project reference and an `sb_publishable_` key. Keep database, service role and storage credentials out of Actions.
- GitHub supplies the workflow token. Only the final job needs permission to write releases.

## Release-day checks for online play

The Mac and Windows packaging job sets `VITE_TCGGYM_ONLINE=1` for both Vite and Cargo. Leave it unset for local development. Before release, apply the account migrations, check the [hosted referee](../deploy/rooms/README.md) in Chicago, its health endpoint, its account project and its alert email. Start with 30 rooms and 96 connections.

On both installed builds, verify a new account without an invitation can accept the agreement, create or join a One Piece room, reconnect and download a finished replay. Confirm a blocked account and a signed-out app cannot enter. The app must use `https://tcggym-rooms.fly.dev` without a server address field. Rooms in a beta format use the [beta referee](../deploy/rooms-beta/README.md) at `https://tcggym-rooms-beta.fly.dev`: redeploy it with each app release that changes the engine and each new beta rules release, then check a beta room with Beta rules on in both apps.

## Release-day checklist for One Piece cards

The desktop tag publishes neither the card list nor the pictures. Follow [One Piece cards](CARD_DOWNLOAD.md). Keep picture inputs, packages, receipts and settings files outside Git, CI, the site and public release assets.

- [ ] Before tagging, publish the card list release in [tcggym-onepiece-cards](https://github.com/pyrotank41/tcggym-onepiece-cards) (1.0.0 for this release) and check that its stable feed at `releases/latest/download/onepiece-cards.json` matches the app pin in `crates/tcggym-app/onepiece-cards.json`. A fresh install must find it on first launch online and show the practice-deck message when offline.
- [ ] Run `TCGGYM_CARD_REPO=/path/to/tcggym-onepiece-cards npm run check:public`, and pass the same variable to `scripts/publish-public.sh`. Without the variable, the check covers only card objects, card packages and picture files. There is no allow-list: tests and comments use invented wording, so any real card text line fails the check.
- [ ] Rebuild the hosted room server image with the card list releases (`TCGGYM_CARD_RELEASES`) and compare its game hashes with the desktop. Keep earlier card list versions for saved rooms.
- [ ] Apply the account migrations through `20261218020000_card_notice.sql`. This change leaves the Supabase function and migrations unchanged. Pictures need no invitation or `one_piece_access` grant: a signed-in account that accepted the current agreement and isn't blocked or banned can download them. Confirm the desktop and referee use the same account project.
- [ ] On the signing machine, build and sign the pictures package with `build_card_release.py pictures` (1.0.0 reuses the verified pictures of the private 1.0.0 package), then run `pictures_candidate` with the production public key. Run `public_card_candidate` against the signed card list release first.
- [ ] Confirm R2 is private and has no public routes. Separate the issuer's read-only token from the operator's write token. Deploy `onepiece-cards` with issuance disabled and check that it refuses requests.
- [ ] Upload with `card_storage.py publish --upload-only` and save the withdrawal receipt privately. The owner applies the printed settings file with `supabase secrets set --env-file`, then sets `CARDS_ENABLED=yes` once approved. Test that an uninvited account that accepted the agreement gets a link, and that signed-out, unaccepted, blocked and banned sessions are refused. Check the 11th link in a day is refused with “Too many downloads today. Try again tomorrow.”, direct access is denied and links expire after 120 seconds.
- [ ] Before opening downloads, add pictures on a clean desktop, play and resume offline, then check a fresh online room. Verify **Remove pictures** keeps personal art, saves and the card list.
- [ ] If picture access must stop, follow [withdrawal](CARD_DOWNLOAD.md#withdrawal) for every hosted copy. Verify both new grants and previously issued links fail. Withdrawal cannot erase installed copies.

## How a version goes out

If it's public on GitHub, it works. Every test happens while the release is still a draft. The website and the app's updater read the latest *published* release from GitHub, so publishing is the only step that makes a version live. The website is never redeployed for a new version.

1. **Tag.** A release maintainer tags a reviewed commit on public main (commands below).
2. **Draft.** The [release workflow](../.github/workflows/release.yml) builds, signs and notarizes both downloads, signs the updater files and creates the GitHub release as a **draft**. Drafts never count as "latest", so `releases/latest/download/...` links, `latest.json` (the updater) and [tcggym.org/api/latest](https://tcggym.org/api/latest) keep pointing at the previous version, and the draft's files are not public.
3. **Automatic launch tests.** The [launch test](../.github/workflows/launch-test.yml) takes the exact files the draft holds. On a clean macOS runner it unpacks the universal zip, checks `codesign`, `spctl`, `stapler`, both architectures and the version, then opens the app with an empty home folder for 60 seconds and again for 20 seconds on the folder it created. On a clean Windows runner it installs the setup exe silently (`/S`) and does the same. A test fails if the app closes early, logs a panic or Windows records a crash. Logs and screenshots are kept as `launch-test-mac` and `launch-test-windows` on the run.
4. **Ready for owner approval.** If every check passes, the run summary says "Ready for owner approval" and the release stays a draft. The owner opens [Releases](https://github.com/pyrotank41/tcggym/releases), downloads both files from the draft and tries them.
5. **Publish.** When the owner says OK, the owner clicks **Publish release** with **Set as the latest release** ticked, or a maintainer runs `gh release edit vX.Y.Z --draft=false --latest`.
6. **Live.** Download buttons and the updater switch at once. The website shows the new number within five minutes (edge cache). The [Release published](../.github/workflows/release-published.yml) workflow checks the downloads, `latest.json` and `tcggym.org/api/latest` and fails if any still names the old version.

### If a test fails

The workflow renames the draft "(launch test failed, do not publish)" and the summary says "Not ready". Nothing reached players.

If a test job never started (for example "The job was not acquired by Runner" when GitHub is short of Mac runners), use **Re-run failed jobs** on the run. When the re-run passes, the draft gets its normal title back and the summary says "Ready for owner approval". If the app itself failed:

1. Read the failed job and its `launch-test-mac` or `launch-test-windows` files.
2. Delete the draft on GitHub or with `gh release delete vX.Y.Z` (no `--cleanup-tag`). Keep the tag: never move or delete a release tag.
3. Fix the problem on main and release a **new version number**.

### Testing a published release

Run **Launch test** from the Actions tab (or `gh workflow run launch-test.yml -R pyrotank41/tcggym -f tag=vX.Y.Z`) to repeat the Mac and Windows launch tests against the downloads of a published release. It checks the files against the release's `SHA256SUMS` first.

## Tag a reviewed commit

Update the workspace, app and package versions, lockfiles, seat example and [release notes](../RELEASE_NOTES.md). The website needs no change: it carries no version number. Before tagging, build the app and open it with an empty profile, for example `HOME=$(mktemp -d) tcggym.app/Contents/MacOS/tcggym-desktop`. It must keep running for 30 seconds, then start again on the folder it created. CI runs the desktop crate tests, including the first-launch sequence, on macOS. Restrict tag creation to release maintainers. Run these commands from a clean **public** main checkout after approval.

```sh
git switch main
git pull --ff-only
node scripts/release.mjs check . v0.2.4
git tag -a v0.2.4 -m "TCGgym 0.2.4"
git push https://github.com/pyrotank41/tcggym.git refs/tags/v0.2.4
```

Never move a release tag. Check the Actions run and the draft on [Releases](https://github.com/pyrotank41/tcggym/releases). The Mac ZIP contains a signed, notarized universal app. Windows ships an x64 NSIS installer without Authenticode. Both updater payloads carry version-bound signatures. Tauri verifies the payload signatures in `latest.json`. The release also includes a detached signature for the manifest.

## Verify downloads by hand

Download the seven assets and `SHA256SUMS` from the draft to a clean directory (`gh release download vX.Y.Z` works on drafts for maintainers). Run the checksum command there. Keep only the seven assets in `downloads` when verifying the feed from the source checkout.

```sh
shasum -a 256 -c SHA256SUMS
ditto -x -k TCGgym-mac-universal.zip .
for a in arm64 x86_64; do lipo tcggym.app/Contents/MacOS/tcggym-desktop -verify_arch "$a"; done
codesign --verify --strict --deep tcggym.app
spctl -a -vv -t execute tcggym.app
xcrun stapler validate tcggym.app
```

Run `node scripts/release.mjs verify downloads vX.Y.Z` from the checkout. After publishing, `npm run check:release` in `site/` checks that both download links resolve on the latest release.
