# One Piece cards

TCGgym is unofficial and unaffiliated with the publisher. Pictures and names belong to their respective owners.

The One Piece add-on has three parts, each from its own place:

- **Rules**: the [rules repository](https://github.com/pyrotank41/tcggym-onepiece), installed and updated as a [signed game release](GAMES.md).
- **Card list**: numbers, names, text, stats and the engine's card definitions, in the public [card list repository](https://github.com/pyrotank41/tcggym-onepiece-cards). The app installs and updates it by itself. No sign-in is needed.
- **Card pictures**: a separate private download for signed-in players (about 400 MB).

Card text and pictures are never in this repository, the app download or the website. `npm run check:public` fails if card objects, card packages or picture files appear in shipped sources. With `TCGGYM_CARD_REPO` set to a tcggym-onepiece-cards checkout, it also fails on any card text line of 24 characters or more, or any card name next to its number. `scripts/card-text-baseline.json` lists the only exceptions: a known set of existing lines in Rust tests that still quote real card text. They're due to be replaced with invented wording, and no new entries may be added.

## The card list

The app reads the stable feed named in `crates/tcggym-app/onepiece-cards.json` at launch, hourly, after waking from sleep and when the connection returns. Choose **Check for updates** in **Game settings** to check manually. **Beta rules (test formats)** in **One Piece → Game settings** adds the beta feed. Both use the same on/off setting, signing key and version rules as rules updates. A stable feed may only name stable versions and the beta feed only betas, and the app never goes backwards. A new version is installed in the background and used from the next game, never mid-game. Each version is kept under `card-releases/<version>/` in the app data folder and checked (signature, SHA-256 and contents) at each start.

A card list may also carry ready-made decks (`decks/<id>.json` in the package: card numbers and counts only, such as an official starter deck). The app shows them as ready-made decks and checks each one in every format like any other deck. From app 0.3.7, a ready-made deck with a leader and a product code such as `[ST-01]` at the end of its name appears under **Starter decks** in **Decks**, in each current format that allows it. Players can preview the cards and choose **Edit a copy**. The section stays hidden if the installed game has no such decks. Rules' own test decks stay with the rules alone. A deck that names a card left out of the combination (a preview card without beta rules) is left out too. Before a release with decks, run the ignored `ready_made_decks_with_the_real_rules` test in `tcggym-app` (`cargo test -p tcggym-app --features cards ready_made -- --ignored`) with `TCGGYM_RULES_DIR` and `TCGGYM_CARDS_DIR` set to the two checkouts, and optionally `TCGGYM_CARD_PACKAGE` set to the built tar. It loads the combined game and checks each deck's allowed formats against `deck-formats.json` in the card list checkout.

Card list 1.1.0 needs app 0.3.4 (`min_engine` 0.3.4) for the new starter deck cards.

The signed feed and the package manifest can specify `"pack_id": "onepiece-ruleset"`. Earlier releases identify that same target through `onepiece-cards`. The app and referee reject any other pairing, even when the rules versions match.

A game combines the rules with one card list version. Its pack version names both, for example `0.1.1+cards.1.0.0`. Saves, replays and rooms keep the version they started with. If a room needs a card list version the app lacks, it fetches that exact version from its signed feed (`releases/download/v<version>/onepiece-cards.json`) and keeps it. Preview cards play only with beta rules in the Preview format. A card list that needs newer rules than the installed ones waits until those rules arrive.

Without a card list, for example on a first launch offline, the two practice decks of invented cards still work. The One Piece hub and Game settings say: “The One Piece card list isn't installed yet. You can play the practice decks. It's added automatically when you're online.”

### Community card source

With the advanced panel enabled, under **One Piece → Game settings → Rules & formats → Community card source**, a player can load a card package from a local `.tar` file or an `https://` link to one. It's loaded once on request and never updated automatically. TCGgym checks only its format and contents, not who made it, and the app marks it “Community card source, not verified by TCGgym”. It is stored apart from official card lists in `card-community/`. While it's set, new games use it, with pack version `<rules>+community.<first 12 hex digits of its SHA-256>`. Removing it returns new games to the official card list. The hosted room server never uses a community source.

### Publish a card list release

Card list releases are made in the tcggym-onepiece-cards repository with its own `release.py` (deterministic archive, signed feed, stable and beta channels). See that repository for the steps. Before publishing, run the desktop's ignored `public_card_candidate` test with `TCGGYM_CARD_CANDIDATE` set to that repository's `dist/` (signed `onepiece-cards.json` and tar), `TCGGYM_CARD_DECK_A` and `TCGGYM_CARD_DECK_B` set to two external deck files, and the production public key. It installs the release and plays both decks in every dated format. With `TCGGYM_PRIVATE_ROOM_DIR` set to an older unpacked room catalog of the same rules and card version, it also checks that both give the same game hash. To refresh the card files from the private inputs, run this on the release computer with the pinned rules archive, the private card-facts directory and a matching engine pack with its coverage report:

```sh
python3 scripts/build_card_release.py cards --rules "$TCGGYM_ONEPIECE_ARCHIVE" \
  --facts "$FACTS" --pack "$ENGINE_PACK" --count "$COUNT" --repo "$TCGGYM_CARD_REPO"
```

This replaces the card files under `cards/` (released cards) and `beta/cards/` (rows with `"status": "preview"`) in that checkout. Other files are left alone. It prints the count. Review the diff there, set the version and commit. Extra numbers in the pack are left out. A preview card release needs `min_rules` no higher than the rules beta it pairs with, for example 0.1.1 for `0.1.2-beta.1`. To promote a preview card, remove its status from the facts and publish the next card list release.

### Online rooms

The hosted room server loads the same signed card list releases from `TCGGYM_CARD_RELEASES`, built into its image by `deploy/rooms/context.sh` and checked with the pinned key at startup. It offers compatible One Piece rules and card lists, plus the rules on their own. The main referee accepts only stable rooms. Beta formats use a separate referee and records. Desktop and server combine them with one shared function, so their game hashes agree. To add a card list version to the server, rebuild and deploy the image. Keep old versions so saved rooms still load. Operators of other servers can still add reviewed directories with `TCGGYM_ROOM_PACKS`.

## Card pictures

In the installed app, open Settings, sign in and accept the current agreement. Then open **One Piece → Game settings → Card pictures → Add a source** and choose **Download from TCGgym**. You can also start from the game hub. TCGgym hosts this unofficial source and may remove it if rights holders ask. No invitation is needed: any signed-in account that accepted the current agreement and isn't blocked or banned can download them. For an installed pack, opening **Card pictures** checks the signed release list. **Update** appears only for a newer version. This check uses no downloads. Each account can start up to 10 downloads a day. After that the app says “Too many downloads today. Try again tomorrow.”

Once you have a picture pack, TCGgym checks for a signed update at launch, hourly, on wake and when the connection returns. At Home or on the Play tab, choose **Update now** to download it or **Later** to wait seven days. A newer release can prompt you sooner. The reminder links straight to **Game settings → Card pictures**.

**Update pictures automatically** is off by default. Turn it on to download updates in the background while idle. The same notice and daily limit apply. Switching off automatic checks in **Settings → App updates** also stops automatic picture downloads. Verified pictures become available immediately, even during a session. Card data and rules follow their own update schedule.

### Picture sources

For player instructions and the package format, see [How to make your own pictures](CARD_PICTURES.md).

**Add a source** can also import a local .tcgart file, download one from a direct HTTPS link or copy images from a folder. Folder images are matched by card number. **Open folder** shows the game’s local folder. Each source has its own subfolder. The **Card source** menu selects a single source. Only that source supplies pictures, missing-card counts and personal exports. Missing artwork shows a placeholder.

Use **Update** to choose a replacement file or folder, reuse a saved address or change the link. The local index stores the address only when **Save link on this computer** is checked and there is no query string. For a one-time import it keeps only the source name and pictures. Third-party downloads require an explicit action each time. Updates are staged before replacing an existing source. If a remote source disappears, its local copy keeps working. **Remove** deletes only that source’s local copy. Original files, other sources, decks, saves and card lists stay in place. Sharing exports personal pictures only.

The desktop uses `art-library/<game>/sources.json` to record source order. It moves the existing signed archive to the hosted subfolder, keeps the previous active library generation and copies matching files from the previously selected personal folder. This needs no download. The first entry is selected. This preserves an existing choice across upgrades. New installations default to the hosted source where available.

### Private pictures procedure

Never put pictures, generated packages, keys or bucket credentials in Git, app resources, site assets, CI logs or release attachments. Build outside every checkout. Use Python 3.9 or later. Use the card list repository checkout to decide which pictures belong in the package. Every card in `cards/` and `beta/cards/` (except DON) needs a picture. Extra pictures are left out.

On an authorized signing machine, supply the desktop Tauri key path and password through the usual protected environment and add node_modules/.bin to PATH. Use a new stable pictures version and an unused output directory. To reuse the already-verified WebP files of an earlier package without encoding them again (this is how 1.0.0 is made from the private 1.0.0 package), use `--from-package`. If that package has a `signed.json` beside it, the package is first checked against it. Each picture is then checked against the package's own SHA-256 list:

```sh
python3 scripts/build_card_release.py pictures --from-package "$OLD/onepiece.tcgcards" \
  --repo "$TCGGYM_CARD_REPO" --version "$VERSION" --out "$TCGGYM_CARD_CANDIDATE" --sign
```

To encode new originals instead (needs Pillow with WebP support; one PNG or JPEG per number), replace `--from-package …` with `--images "$PICTURES"`. Give both to add new cards to an earlier package: each number with an original in `$PICTURES` is encoded (it also replaces that number's earlier picture), and every other number is reused from the package.

The output folder holds `onepiece.tcgcards` (a zip of `pictures.json` and `images/<number>.webp`), `release.json` and, when signed, `signed.json`. The signed payload has `id` `onepiece-pictures`, the version, `min_engine`, the count, size and SHA-256 of the package, and `index_sha256` for `pictures.json`. Check the count before signing. Run the desktop's ignored `pictures_candidate` test with `TCGGYM_PICTURES_CANDIDATE` set to the output folder and the production public key. `TCGGYM_CARD_TEST_PUBLIC_KEY` is only for isolated tests with a throwaway key.

## Storage policy and authorization

The Supabase function (`onepiece-cards`) and the account migrations are unchanged by the move to a public card list. They issue links only for the pictures package now.

Use a dedicated private R2 Standard bucket with public development URL disabled, no custom domains, no public Worker bindings, no CORS rules and no lifecycle deletion of active objects. Keep public access disabled for the bucket's lifetime. Give the issuer a bucket-scoped Object Read only token. Keep the separate bucket-scoped Object Read & Write token on the operator machine. The storage script checks both domain settings with a separate Cloudflare API token with read access to bucket settings. It never creates a bucket.

Deploy the onepiece-cards Supabase function to the account project. Set CARDS_READ_ID and CARDS_READ_SECRET as function secrets through a protected environment file. Leave CARDS_ENABLED unset or set to no until publication. Check that SUPABASE_URL and SUPABASE_ANON_KEY are available. PostgREST verifies the bearer. For a feed check, account_status checks the session, current acceptance and that the account isn't blocked (`tcggym_private.blocked_accounts`) or banned in Supabase Auth. For a download, claim_card_link applies the same check, requires the current card notice (below) and then counts the link in `tcggym_private.card_links`, at most 10 per account per UTC day. Over the limit the function answers 429 and issues no link, so a script can't spend storage reads in bulk. To reset an account's count, delete its row as the database owner. Invitations and `one_piece_access` grants are kept but no longer affect downloads. The function does not use a service role, client-supplied player ID or purchase information. A feed check gets only signed metadata and doesn't count. Each download gets an opaque, individually signed 120-second GET link. Like any bearer URL it can be reused during its lifetime. Keep links out of logs.

Apply the account migrations through `20261218020000_card_notice.sql` before deploying this function version and before shipping a desktop build with the card notice. The function needs claim_card_link's `card_notice` flag, and against an older database every download is refused.

### Card notice

The desktop uses the original `card-notice-1` text and hosted-download checks until the service reports a newer notice. The player ticks “I understand” and confirms. Cancel downloads nothing. The server records the version and time with `accept_card_notice`. Without current acceptance, `claim_card_link` refuses the download without counting it against the daily limit. A check for updates does not need acceptance.

The [proposed change](../supabase/proposals/card_notice_2.sql) stays outside automatic migrations pending approval. It preserves previous acceptances and adds the current version to `account_status`. The public `card_notice_version()` function returns only the notice version for signed-out players. Both use the same version as the download check.

When the server reports `card-notice-2`, the desktop asks for a fresh acknowledgement before adding or updating pictures from any source. This explains unofficial hosting, possible removal, storage on this computer and personal practice only. Signed-in players confirm through their account. Signed-out players acknowledge local imports on this computer. The app remembers the revised version for offline imports. A device that has never learned about the change still follows the original notice until it connects. Older clients cannot confirm the revised notice.

### Upload and switch on

Set CARDS_ACCOUNT and CARDS_BUCKET, CLOUDFLARE_API_TOKEN and the AWS CLI credentials for the write token on the release computer. Then upload the signed pictures package:

```sh
python3 scripts/card_storage.py publish "$TCGGYM_CARD_CANDIDATE" --approved --upload-only
```

This checks the signed release, checks the bucket is private, uploads the package to a new random path (`<prefix>/onepiece.tcgcards`), reads it back and compares its size and SHA-256. Supabase is left alone. It writes two private files next to the package: the withdrawal receipt `storage-<prefix>.json` and `supabase-secrets-<prefix>.env` (mode 0600) holding CARDS_ACCOUNT, CARDS_BUCKET, CARDS_RELEASE and `CARDS_ENABLED=no`. The owner applies the settings and later opens downloads:

```sh
supabase secrets set --project-ref "$TCGGYM_SUPABASE_PROJECT_REF" --env-file "$TCGGYM_CARD_CANDIDATE/supabase-secrets-<prefix>.env"
supabase secrets set --project-ref "$TCGGYM_SUPABASE_PROJECT_REF" CARDS_ENABLED=yes
```

Keep the receipt and delete the env file once applied. On a computer with Supabase CLI access and `TCGGYM_SUPABASE_PROJECT_REF`, `publish` without `--upload-only` applies the settings directly. `--disabled` keeps issuance off, and without it downloads open immediately.

Test signed-out, unaccepted, blocked and banned sessions (refused), an uninvited account that accepted the agreement (gets a link), and its 11th link of the day (refused with 429). Verify direct anonymous GET is denied and expiry is enforced. Install pictures on a clean desktop, disconnect, play and resume, and check **Remove pictures** keeps saves, decks, personal art and the card list.

## Withdrawal

To withdraw the pictures:

```sh
python3 scripts/card_storage.py withdraw "$RECEIPT" --approved
```

This disables new grants, invalidates the release pointer and removes the object named in the receipt. Repeat for any older copies still hosted. If storage is unreachable, leave issuance disabled and retry the deletion. If the function control plane is unreachable, revoke the issuer's R2 token and delete the object from the bucket directly. Verify the function refuses an eligible account and that a link issued earlier stops working. A transfer already in progress may finish. Installed copies stay on disk. Every later upload uses a fresh random path.

`withdraw --storage-only` deletes only the receipt's object and changes nothing in Supabase. Use it for an upload that was never switched on, or after setting `CARDS_ENABLED=no` yourself.

A card list release can't be recalled from players who already have it. To replace one, publish a newer version. Rooms and saves that use the old version keep working.

## Tests

Local tests use `node --test scripts/card-issuer.test.mjs scripts/public-cards.test.mjs`, `python3 -B scripts/test_card_storage.py`, `python3 -B scripts/test_build_card_release.py` and the desktop `card_pictures` tests. They don't contact storage. The access rule and daily cap are covered by the [account schema check](ACCOUNTS.md#check-the-account-schema-locally).
