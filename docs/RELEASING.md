# Desktop releases

Publish the [signed game release](GAMES.md) first. Check that the archive, checksum and signed feed match the app’s game pin. The desktop workflow runs only on new `v*` tags from the public `pyrotank41/tcggym` repository. Pull requests run the separate CI workflow without release secrets.

## Credentials

Set repository Actions secrets from protected files. Never commit credentials or paste them into a command line.

- `APPLE_CERTIFICATE` contains the base64 Developer ID Application certificate and private key exported as a .p12. Set `APPLE_CERTIFICATE_PASSWORD` and the complete `APPLE_SIGNING_IDENTITY` including the team ID.
- Set `APPLE_TEAM_ID`, `APPLE_API_ISSUER`, `APPLE_API_KEY` (key ID) and `APPLE_API_KEY_CONTENT` (the complete .p8 text). The Mac job writes the key into a temporary file and sets `APPLE_API_KEY_PATH`.
- Set `TAURI_SIGNING_PRIVATE_KEY` to the contents of the updater key matching the app’s public key. Set `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` for an encrypted key. The rules feed uses the same signing key.
- Supply `TCGGYM_SUPABASE_PROJECT_REF` and `TCGGYM_SUPABASE_PUBLISHABLE_KEY` from the same account project as the referee and card issuer. Both values ship in the app. Use only the public project reference and an `sb_publishable_` key. Keep database, service role and storage credentials out of Actions.
- GitHub supplies the workflow token. Only the final job needs permission to write releases.

Mac jobs run on GitHub's Intel Macs (`macos-15-intel`). The Apple chip runners often have no free machine for hours, and GitHub then cancels the job after 15 minutes. The build is universal either way. The launch test therefore opens the Intel half of the app, so open the draft once on an Apple chip Mac before you publish it.

## Release-day checks for online play

The Mac and Windows packaging job sets `VITE_TCGGYM_ONLINE=1` for both Vite and Cargo. Leave it unset for local development. Before release, apply the account migrations, check the [hosted referee](../deploy/rooms/README.md) in Chicago, its health endpoint, its account project and its alert email. Its limits are in `deploy/rooms/fly.toml`.

On both installed builds, verify a new account without an invitation can accept the agreement, create or join a One Piece room, reconnect and download a finished replay. Confirm a blocked account and a signed-out app cannot enter. The app must use `https://tcggym-rooms.fly.dev` without a server address field. Rooms in a beta format use the [beta referee](../deploy/rooms-beta/README.md) at `https://tcggym-rooms-beta.fly.dev`: redeploy it with each app release that changes the engine and each new beta rules release, then check a beta room with Beta rules on in both apps.

## Release-day checklist for One Piece cards

The desktop tag publishes neither the card list nor the pictures. Follow [One Piece cards](CARD_DOWNLOAD.md). Keep picture inputs, packages, receipts and settings files outside Git, CI, the site and public release assets.

- [ ] Upgrade the main and beta referees to 0.3.6 before rolling out [named app sharing](SEAT_API.md#invite-a-registered-program). Check ordinary Ready and the finished record on both channels.
- [ ] Before tagging, check that card list 1.1.0 in [tcggym-onepiece-cards](https://github.com/pyrotank41/tcggym-onepiece-cards) requires app 0.3.4. Keep 1.0.0 available for older clients and saved rooms. Check that the stable feed at `releases/latest/download/onepiece-cards.json` matches the app pin in `crates/tcggym-app/onepiece-cards.json`. A fresh install must find it on first launch online and show the practice-deck message when offline.
- [ ] Run `TCGGYM_CARD_REPO=/path/to/tcggym-onepiece-cards npm run check:public`, and pass the same variable to `scripts/publish-public.sh`. Without the variable, the check covers only card objects, card packages and picture files. There is no allow-list: tests and comments use invented wording, so any real card text line fails the check.
- [ ] Before publishing the new card feed, rebuild both referees with card lists 1.0.0 and 1.1.0 (`TCGGYM_CARD_RELEASES`). Compare each Standard room manifest with the desktop and check that registered programs accept the new version. See [program invitations](SEAT_API.md#invite-a-registered-program).
- [ ] Apply the account migrations through `20261218020000_card_notice.sql`. This change leaves the Supabase function and migrations unchanged. Pictures need no invitation or `one_piece_access` grant: a signed-in account that accepted the current agreement and isn't blocked or banned can download them. Confirm the desktop and referee use the same account project.
- [ ] On the signing machine, build and sign the pictures package with `build_card_release.py pictures` (1.0.0 reuses the verified pictures of the private 1.0.0 package), then run `pictures_candidate` with the production public key. Run `public_card_candidate` against the signed card list release first.
- [ ] Confirm R2 is private and has no public routes. Separate the issuer's read-only token from the operator's write token. Deploy `onepiece-cards` with issuance disabled and check that it refuses requests.
- [ ] Upload with `card_storage.py publish --upload-only` and save the withdrawal receipt privately. The owner applies the printed settings file with `supabase secrets set --env-file`, then sets `CARDS_ENABLED=yes` once approved. Test that an uninvited account that accepted the agreement gets a link, and that signed-out, unaccepted, blocked and banned sessions are refused. Check the 11th link in a day is refused with “Too many downloads today. Try again tomorrow.”, direct access is denied and links expire after 120 seconds.
- [ ] Before opening downloads, add pictures on a clean desktop, play and resume offline, then check a fresh online room. Verify **Remove pictures** keeps personal art, saves and the card list.
- [ ] If picture access must stop, follow [withdrawal](CARD_DOWNLOAD.md#withdrawal) for every hosted copy. Verify both new grants and previously issued links fail. Withdrawal cannot erase installed copies.

## How a version goes out

If it's public on GitHub, it works. Every test happens while the release is still a draft. The website and the app's updater read the latest *published* release from GitHub, so publishing is the only step that makes a version live. The website is never redeployed for a new version.

1. **Tag.** A release maintainer tags a reviewed commit on public main (commands below).
2. **Draft.** The [release workflow](../.github/workflows/release.yml) builds, signs and notarizes both downloads, wraps the stapled Mac app in a signed, notarized and stapled disk image, signs the updater files and creates the GitHub release as a **draft**. Beside it, an online-room smoke test runs the desktop's room tests on the tagged code with the published game archive (two desktops create, join and play a room on a local referee; beta formats go to the beta referee; rule versions must match). It needs no accounts or secrets, and the draft waits for it. The same job warns, without failing, if either hosted referee's `/healthz` doesn't answer. Drafts never count as "latest", so `releases/latest/download/...` links, `latest.json` (the updater) and [tcggym.org/api/latest](https://tcggym.org/api/latest) keep pointing at the previous version, and the draft's files are not public.
3. **Automatic launch tests.** The [launch test](../.github/workflows/launch-test.yml) takes the exact files the draft holds. On a clean macOS runner it unpacks the universal zip and checks `codesign`, `spctl`, `stapler`, both architectures and the version. It checks `codesign`, `spctl` and `stapler` on the disk image, mounts it out of sight (`hdiutil attach -nobrowse`), checks the drag-to-Applications layout, copies the app to a stand-in Applications folder, repeats the app checks there and confirms it matches the zip's app byte for byte. Then it opens that copy with an empty home folder for 60 seconds and again for 20 seconds on the folder it created, and keeps a picture of the disk image window. On a clean Windows runner it installs the setup exe silently (`/S`) and does the same. A test fails if the app closes early, logs a panic or Windows records a crash. Logs and screenshots are kept as `launch-test-mac` and `launch-test-windows` on the run.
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

Update the workspace, app and package versions, lockfiles, seat example and [release notes](../RELEASE_NOTES.md). The website needs no change: it carries no version number. Before tagging, build the app and open it with an empty profile, for example `HOME=$(mktemp -d) TCGgym.app/Contents/MacOS/tcggym-desktop`. It must keep running for 30 seconds, then start again on the folder it created. CI runs the desktop crate tests, including the first-launch sequence, on macOS. Restrict tag creation to release maintainers. Run these commands from a clean **public** main checkout after approval.

```sh
git switch main
git pull --ff-only
node scripts/release.mjs check . v0.3.11
git tag -a v0.3.11 -m "TCGgym 0.3.11"
git push https://github.com/pyrotank41/tcggym.git refs/tags/v0.3.11
```

Never move a release tag. Check the Actions run and the draft on [Releases](https://github.com/pyrotank41/tcggym/releases). The Mac disk image (`TCGgym-mac-universal.dmg`) and the Mac ZIP contain the same signed, notarized universal app; the disk image is itself signed, notarized and stapled. Windows ships an x64 NSIS installer without Authenticode. Both updater payloads carry version-bound signatures. Tauri verifies the payload signatures in `latest.json`. The release also includes a detached signature for the manifest.

## Verify downloads by hand

Download the eight assets and `SHA256SUMS` from the draft to a clean directory (`gh release download vX.Y.Z` works on drafts for maintainers). Run the checksum command there. Keep only the eight assets in `downloads` when verifying the feed from the source checkout.

```sh
shasum -a 256 -c SHA256SUMS
ditto -x -k TCGgym-mac-universal.zip .
for a in arm64 x86_64; do lipo TCGgym.app/Contents/MacOS/tcggym-desktop -verify_arch "$a"; done
codesign --verify --strict --deep TCGgym.app
spctl -a -vv -t execute TCGgym.app
xcrun stapler validate TCGgym.app
codesign --verify --strict TCGgym-mac-universal.dmg
spctl -a -vv -t open --context context:primary-signature TCGgym-mac-universal.dmg
xcrun stapler validate TCGgym-mac-universal.dmg
scripts/mac-dmg.sh install TCGgym-mac-universal.dmg "$(mktemp -d)"   # from the checkout: layout check and copy
```

On a clean Mac, open the disk image from the browser download: the window shows TCGgym next to Applications with an arrow. Drag it across, open it from Applications and confirm there's no Gatekeeper warning.

Run `node scripts/release.mjs verify downloads vX.Y.Z` from the checkout. After publishing, the [Release published](../.github/workflows/release-published.yml) workflow checks that both download links resolve on the latest release.

## Mac disk image

The Mac download people install from is `TCGgym-mac-universal.dmg`: a window with the app, an Applications shortcut and an arrow between them. [`scripts/mac-dmg.sh`](../scripts/mac-dmg.sh) builds it with `dmgbuild` (pinned by hash in [`apps/desktop/dmg/requirements.txt`](../apps/desktop/dmg/requirements.txt), Python 3.10 or later). `dmgbuild` writes the Finder window settings itself. Tauri's own DMG step arranges the window with Finder through AppleScript and skips that on build machines, which would leave an unarranged window. The layout lives in [`apps/desktop/dmg/settings.py`](../apps/desktop/dmg/settings.py); the background comes from `background.swift` in the same folder (`swift background.swift` there redraws both sizes).

[`scripts/check_dmg_layout.py`](../scripts/check_dmg_layout.py) reads the mounted image's window settings and fails with a plain reason if the app, the Applications shortcut, their positions or the background are missing. The build, the release workflow and the launch test all run it. The [Mac disk image](../.github/workflows/mac-dmg.yml) workflow builds an image around a stand-in app on a headless runner whenever these files change, without secrets, and keeps a picture of the window.

To try it locally with an unsigned build:

```sh
npm run tauri -- build --debug --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'
scripts/mac-dmg.sh build target/debug/bundle/macos/TCGgym.app /tmp/TCGgym.dmg
scripts/mac-dmg.sh install /tmp/TCGgym.dmg "$(mktemp -d)"
```

The website's Mac button links the disk image. The zip stays in the release for older links. The updater uses `TCGgym.app.tar.gz`. The website is kept in a separate repository; keep the download names the same.
