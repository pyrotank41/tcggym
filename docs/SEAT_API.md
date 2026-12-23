# Seat API v2

A seat is a person or a program. Both send JSON to `POST /rooms/v2` with `Content-Type: application/json`. Use a native client without a proxy, redirects or an Origin header. The referee accepts requests up to 4 KiB and replies up to 4 MiB. The only larger request is [publishing recommended decks](#publishing-recommended-decks). Local sessions bind to IPv4 loopback. Hosted sessions use the configured HTTPS origin. Never forward credentials to an untrusted listener.

A hosted referee can return `x-tcggym-owner` on a successful admission, seat response or stream upgrade. Native clients can send that opaque 14-hex-digit value in `fly-prefer-instance-id` for later seat requests and upgrades on the same endpoint and room. Ignore invalid or absent values. A [preference](https://docs.fly.io/networking/dynamic-request-routing#the-fly-prefer-instance-id-header) can start a stopped machine. Forget it when the game ends, the room disappears or the player leaves. Omit it on new rooms, rematches, archives and account requests. The hint grants no access. Clients without hints use the same protocol.

## Live seat notifications

After entering a room, a native client can open a WebSocket at `/rooms/v2/events` on the same referee. Use WSS on the configured HTTPS service. Plain WS is for loopback. Include the room code in the `x-tcggym-room` upgrade header for routing. Never put the seat token in the URL, headers or logs. Send the seat key as the first text frame over the established connection.

The first response and each visible change are JSON text frames containing `status` and `position`. These come from the same seat-filtered views as the HTTP reads. Position is null before the deal. The referee derives the seat from the authenticated key. A private step visible only to the other seat does not trigger a frame. Multiple changes can coalesce. Use the seat revision and fetch earlier frames as needed.

Send moves once through the usual HTTPS command endpoint using its existing revision and receipt rules. Answer WebSocket pings to maintain contact. During a game the referee also repeats the current `status` and `position` every 1.9 seconds, whether or not anything changed, so a client knows the clock and that the stream is alive. The desktop reads the position and clock over HTTPS after 2.3 seconds without an update. If the stream fails or a referee lacks this endpoint, continue ordinary reads until resubscription succeeds. Open a new subscription for a new seat. Admission, the program invitation inbox and between-game session reads continue to use HTTP.

### Compact live updates

This optional extension is pending release. Send `x-tcggym-wire: 1` on the upgrade. If the first message is a full text update, the referee uses the original protocol above. Without the header the referee always uses that protocol.

- Each change is a binary message. The first four bytes give the uncompressed length as a big-endian unsigned integer. The rest is one complete zlib stream containing UTF-8 JSON. The first change has no dictionary. Each later change uses the last 16 KiB (or all, if shorter) of the previous change's exact uncompressed bytes on **this connection**. Keep the dictionary private to this seat and socket. Limit both input and output to 4 MiB. Check the length, checksum and end of the stream.
- The JSON has `seq`, `from`, `position` and `status`. The position is complete. Once dealt, `status.match_log` contains only lines starting at zero-based index `from`. The first change has `from: 0` and includes all existing lines. Append only when `from` equals the number of lines held. Replace all other fields. A rewind keeps the chronological log and adds a new revision.
- Between changes, a text message carries `seq` and `beat`. Replace `clock` and `time_budget_ms` with those in `beat`, and update `take_back.cooldown_ms` and `take_back.pending.left_ms` from its `cooldown_ms` and `left_ms` where applicable. A beat leaves the dictionary and log alone.
- Start `seq` at zero for every connection and advance by one per change or beat. Pings and pongs do not count. A gap, duplicate, wrong offset or decode error invalidates the stream. Drop its history, read full `read` and `status` replies and reconnect for a fresh snapshot. Seat revisions can skip ahead when changes coalesce.
- While subscribed, send the same header on `play` to accept a committed seat revision (a JSON number) in place of the usual Position. Use the matching stream update for both board and clock. An older referee or a historical retry can return the ordinary Position. If the update was missed or overtaken, fetch this command's `receipt` and refresh status. Never repeat the gesture. Other HTTP replies are unchanged.

## Game compatibility

Every game can use rooms, chat, replays, records, apps and beta channels. The game maker declares supported capabilities and is responsible for compatibility. A two-seat game opts into hosted and local program rooms with `"online_rooms": true` in `manifest.json`. The referee checks the installed pack and exact format, including its channel. A client cannot grant support in an entry request. See [pack declarations](GAME_AUTHORS.md#online-rooms) and [legacy releases](GAMES.md#legacy-room-declarations). The commands below use one example game.

## Connect on this computer

1. Turn on the advanced panel in **Settings → Play**. Open **Play → Play a program**. Pick a format and your deck, then select **Connect a program (Advanced) → Open connection**. The app starts a referee on a free port at `127.0.0.1`. Give the displayed endpoint and one-time code to the program you trust. Do not send an account token.
2. The program uses the same pack and rules files as the app. It submits its own deck in `enter` with the code and `program` labels shown below. It cannot create a room or take the person's seat. The first successful join consumes the code. The app never sends the person's list to the program during play. Each seat sees its own view, including public events.
3. Compare the connection ID printed by the program (`key.code`) with the one in the app. This random ID identifies this connection only. The program name and level are self-reported. If the IDs differ, leave and start again.
4. **Ready** keeps the program's replay seat-only. **Choose … and ready** lets this specific connection request the full record after the result. The person can request the finished record either way. Both must supply their own current key. Use the normal `post_game_record` request below without a bearer. In Rust pass `None` for access. The example client never requests a record.

The local referee keeps one game in memory. Idle lobbies expire after ten minutes. After the first ready, the other seat has 90 seconds to confirm. If confirmation expires, leave and open a new connection. Leaving the room or closing the app ends access. Finished sessions expire after one hour at most. Local rooms have no history, account replay or rematch endpoint. Create a fresh connection for the next game.

## Run the random program

Choose One Piece and the Test red deck. Substitute the displayed port and code in this command from the repository root. It uses [the native seat client](../crates/tcggym-server/src/main.rs) to play Test green.

```sh
env -u TCGGYM_PROGRAM_ACCESS cargo run --locked -p tcggym-server --features hosted-game -- program CODE onepiece-ruleset test-green 127.0.0.1:PORT
```

The client checks the manifest, readies its own seat and polls. When its menu is nonempty, it sends a random legal choice at the current revision. The [standalone random program](../crates/tcggym-engine/examples/random_program.rs) demonstrates the same choice loop without a network connection.

## Join an online room

Use the configured referee endpoint, for example `http://127.0.0.1:8787/rooms/v2` in development. In a development desktop build, enable advanced settings and select **Play a program**. Pick a format and deck, then select **Create room for a program**. The program joins using the room invitation. Run the same command without `env -u TCGGYM_PROGRAM_ACCESS`, setting that variable to the program account's short-lived access token and using the referee's address. Only use a trusted referee. The current server and native client are for loopback use.

## Join and confirm

To create a room, apply the concrete format ID with `tcggym_server::for_format` to the verified game files. Load the result and call `Manifest::new`. The referee checks the version, catalog and format on admission. A session can propose a different manifest for the next game. Registered decks and custom lists must be legal in that format.

Before joining, send `{"action":"room_manifest","code":"ABCDEFGHJKLM"}`. Use the returned `pack_version` and `format` to load the exact game. The server compares the full manifest, including the catalog hash, before admitting a seat. See [game versions](GAMES.md). With the One Piece card list installed, `pack_version` names both parts, for example `0.1.1+cards.1.0.0`: rules 0.1.1 with [card list](CARD_DOWNLOAD.md) 1.0.0. Fetch a missing card list version from its own signed feed in tcggym-onepiece-cards. A rules-only `pack_version` (practice decks) still works.

For online rooms send `Authorization: Bearer <access token>` on entry. A desktop connection or an explicitly enabled debug referee accepts entry without a bearer. Use a verified public catalog and either a registered deck ID or [your own list](#submit-a-full-list). Replace the example code. Omit `program` for a person and use `code: null` to create.

```json
{"action":"enter","code":"ABCDEFGHJKLM","deck":"test-green","program":{"program_name":"random","level":"rookie"},"manifest":{"protocol":2,"engine":"0.1.40","pack":"onepiece-ruleset","catalog":"a3c151b841dd9d9f","ruleset":"onepiece-core","rules_version":"0.1.0","format":"cr-1.2.1","pack_version":"0.1.1"}}
```

A seat can be a person or a program. When creating an online room, omit `program` and `has_program_seat` for two people. To reserve the other seat for a program, send `"has_program_seat":true` with `"code":null` or use Rust's `Seat::enter_with_program`. The program then joins with the example above. A program creating the room supplies its own `program` instead. The reservation survives a missed confirmation, restart or rematch. A join cannot change it.

### Invite a registered program

Sign in and open **Play → More ways to play**. Select **Add to Play** beside a listing, then open it from Play. Adding a shortcut does not grant access or accept the publisher’s terms. Pick a format and a legal deck, then select **Start**. For sessions, select a clock and optionally request the program’s deck. The program supplies a matching list or declines. A legacy program room is untimed.

TCGgym doesn't filter programs by format, card list or channel. Each referee lists its registered programs. The program decides who may play and which games it supports. For a version mismatch, it must decline with `update_required` and include `component` when known. Play cannot proceed until the versions match. You can **Cancel** while waiting. When the invited app joins, the desktop confirms your seat automatically and opens the board as soon as both seats are ready. Friend rooms and manual connections still use **Ready**.

Before Start, the desktop checks the selected referee with `{"action":"online_programs"}` using the same bearer as `programs`. This read-only request returns the subset of registered IDs whose accounts polled `program_invites` on that referee in the last 30 seconds. The referee keeps this activity in memory only. Restarting clears it. **Online** indicates recent activity, not a guaranteed seat. **Offline right now** still allows Start. If the check fails or the referee lacks this action, the desktop omits the status.

On first Start the desktop asks you to agree to the maker's terms before sending the invitation. **Not now**, closing the dialog or Escape sends nothing. The desktop remembers the latest accepted terms URL locally for that account and program ID. Changing, adding or removing the URL prompts again. A program can also collect agreement on its own website. During play each seat sees only its allowed view. After the result an authorized program can request the complete game, including the seed, both decks, hidden cards, moves and chat.

#### Community directory

The desktop and Community page read the reviewed directory at `https://tcggym.org/apps.json`. Contact the team through [Community](https://tcggym.org/community/) to request a listing. A listing does not register a program with the referee. Each account saves listing IDs separately. The optional `icon_url` points to an image hosted on https://tcggym.org. The publisher manages access to the service.

```json
{
  "version": 1,
  "apps": [{
    "id": "partner",
    "name": "Sparring Partner",
    "maker": "Example",
    "games": ["onepiece"],
    "description": "An online opponent.",
    "program": "sample-4",
    "min_app_version": "0.3.4",
    "link_domains": ["example.org"],
    "terms_url": "https://example.org/terms/",
    "homepage": "https://example.org/",
    "action": {"label": "Join the waitlist", "link": "https://example.org/join/"}
  }]
}
```

Required fields are `id`, `name`, `maker`, `games` and `description`. Use a unique ID and 1–10 game IDs (or `any`), each 1–40 lowercase letters, digits or hyphens. Name and maker are each limited to 60 characters and description to 400. These and action labels must be nonblank with no control characters. Invalid entries are skipped.

Optional `action` requires both `label` (up to 40 characters) and `link`. Invitation replies use `action.url` instead. Both the directory's `action.link` and optional `terms_url` must be canonical HTTPS URLs with a dotted host and no credentials or port. **Read the terms** appears only for an exact host or subdomain of this entry's `link_domains`. Without an eligible link the dialog still appears. Older desktops ignore `terms_url`.

Optional `homepage` links the maker’s name on the opponent step and adds **Website** to the Apps listing. Use an absolute HTTPS URL with no credentials or custom port. Its host must match this entry’s `link_domains` or be a subdomain of one of them. A missing or invalid homepage leaves the listing intact, with no website link. Older desktops ignore the field.

The other optional fields are `program` (registry ID, up to 48 characters starting with a lowercase letter, then lowercase letters, digits, hyphens or underscores), `link_domains` (domain names without wildcards) and `min_app_version` (semantic version, up to 64 bytes). A newer minimum opens the desktop update prompt before sending an invitation. The app matches the ID to the registry for the chosen format and the name to the listed game. Sessions require a directory listing and a matching registration. Older clients can show unlisted IDs with **Advanced** on. If the selected referee has no registration, the app shows the opponent as unavailable.

#### Room manifests

Use the 0.3.7 release source for the seat client and worker. The engine source matches `37a0db2`, including the Life card cost in card list 1.1.0. Use `Cards::combine`, `for_format`, `Game::load` and `Manifest::new` on exactly the same files as the room. The package version and the ruleset's internal `rules_version` differ. These values use the pinned stable rules 0.1.1 and beta rules 0.1.2-beta.1 with card lists 1.0.0 and 1.1.0 (candidate `f4c7270`). Recheck the final package before publishing the feed.

Standard goes to the main referee even with Beta rules on. The desktop uses the newest retained stable rules with the same card list. If those rules aren't installed, setup asks for them. Extra Regulation also goes to the main referee. Here are the Standard manifests in card list order.

```json
{"protocol":2,"engine":"0.1.40","pack":"onepiece-ruleset","catalog":"2e15954ead10306b","pack_version":"0.1.1+cards.1.0.0","ruleset":"onepiece-core","rules_version":"0.1.0","format":"standard-2026-11-27"}
```

```json
{"protocol":2,"engine":"0.1.40","pack":"onepiece-ruleset","catalog":"75e353a5da4a44bd","pack_version":"0.1.1+cards.1.1.0","ruleset":"onepiece-core","rules_version":"0.1.0","format":"standard-2026-11-27"}
```

Red Bull Double DON!! uses the beta referee. These are the corresponding manifests in the same order.

```json
{"protocol":2,"engine":"0.2.3","pack":"onepiece-ruleset","catalog":"5c6a15dc92ddb37c","pack_version":"0.1.2-beta.1+cards.1.0.0","ruleset":"onepiece-core","rules_version":"0.1.0","format":"red-bull-double-don-2026-11-27"}
```

```json
{"protocol":2,"engine":"0.2.3","pack":"onepiece-ruleset","catalog":"3de635da7ff23526","pack_version":"0.1.2-beta.1+cards.1.1.0","ruleset":"onepiece-core","rules_version":"0.1.0","format":"red-bull-double-don-2026-11-27"}
```

The 0.2.0 to 0.3.11 apps use the unchanged 0.1.40 engine identity for seat API v2. A room in a format with resource variants, such as a beta event format, names its own identity instead: the app version for 0.2.0 to 0.2.2, and 0.2.3 for 0.2.3 and later apps that play those games the same way. Compare the complete manifest and use the same game files, including the selected format.

1. With an eligible bearer, send `{"action":"programs"}` for up to 100 public registry IDs. A signed-in person can add `"requested_program":"sample-4"` to a new room with `"has_program_seat":true` and `"code":null`. Only the registered account for that ID can redeem the invitation. Omit this field for manual pairing.
2. The eligible registered account polls `{"action":"program_invites"}` with its own bearer. The response is an array of at most 25 open requests. First-game invitations precede later session proposals. Final declines are removed before applying the limit. Each contains `code`, the requesting person's verified 64-character hexadecimal `public_id`, `manifest` and, after an answer, `invite_status`. Use the current code in an authenticated program entry. Admission retires the request. A rotated invitation still checks the reserved account. Before the deal the creator can withdraw a targeted room with `{"action":"cancel_invite","key":KEY}`. Closing the desktop lobby attempts this automatically.
3. For a named invitation the referee binds the signed-in creator to the registered recipient at entry. Playing requires sharing the finished record under the app’s terms. In [sessions](SESSIONS.md#program-invitations), the desktop automatically sends a signed Ready with the matching `chosen_program` on game one and `share_record: true` on every subsequent offer. The referee rejects games without this authorization. For legacy named rooms, ordinary Ready after the terms prompt authorizes sharing with a creator’s `app_version` of 0.3.4 or later. Older or unknown clients must send a signed [Ready choice](#manually-connected-programs) for each game or the referee refuses to start. Only the matching program seat receives `chosen_by` in status. Compare it to the invitation’s public ID before confirming that generation. A reset clears readiness. A replacement player does not inherit the invitation.
4. The authorized program pulls the [complete record](#pull-a-finished-record) after the result. Rooms between people never release records to programs.

Upgrade both referees before enabling the new desktop flow. A listing can set `min_app_version` to `0.3.4` to require a desktop with the terms prompt.

#### Answer an invitation

Poll each referee separately. Use `POST /rooms/v2` on `https://tcggym-rooms.fly.dev` for main rooms or `https://tcggym-rooms-beta.fly.dev` for beta rooms. Send `Content-Type: application/json` and `Authorization: Bearer <access token>` for the registered program account on that referee. Use the code from its current `program_invites` result on the same referee. No player token or seat key is needed. A program that can play immediately can still join directly with `enter`.

To report a queue, send the following request. The program manages the queue and calls `enter` when a table is free. The referee does not assign positions.

```json
{"action":"set_invite_status","code":"ABCDEFGHJKLM","status":{"state":"queued","position":2,"message":"All tables are busy. Stay here for the next free table."}}
```

To decline instead, send a reason and a message that explains what prevents play.

```json
{"action":"set_invite_status","code":"ABCDEFGHJKLM","status":{"state":"declined","reason":"not_invited","message":"You need an invitation to play.","action":{"label":"Join the waitlist","url":"https://join.example.org/waitlist/"}}}
```

```json
{"action":"set_invite_status","code":"ABCDEFGHJKLM","status":{"state":"declined","reason":"update_required","component":"card_list","message":"Install the latest card list to play this game."}}
```

- `state` is `queued` or `declined`. Only `queued` accepts `position`, an optional integer from 1 to 4294967295.
- Only `declined` takes a required `reason`. Use `not_invited` for access, `at_capacity` for no table and no queue, `daily_limit` for a usage limit, `unsupported` for a game or format the program does not play, `update_required` for any version mismatch, or `unavailable` for an offline program. Only `update_required` accepts an optional `component` of `app`, `card_list` or `rules`. Omitting it offers the app updater. The desktop controls all downloads.
- Every reply except `unavailable` requires a nonblank `message` of up to 200 Unicode characters. An optional `action` has a nonblank `label` of up to 30 characters and an absolute HTTPS `url` without credentials or a custom port. Control characters and bidirectional overrides are removed from text. No markup is rendered. The whole request must fit in 4096 bytes.
- The desktop attributes the message to the program. A link opens only after a click and only for an exact host or a subdomain of that program's `link_domains`. An omitted action for `not_invited` can use the directory action on a permitted host. An unapproved supplied link is hidden. For `unsupported` only **Close** is offered. For `unavailable` or no response after 30 seconds the desktop supplies its own message, **Try again** and **Close**. A late join or queue response can still arrive until the player leaves.
- Success is HTTP 200 with JSON `null`. The creator's usual `status` reply contains the answer in `invite_status`. A queued answer also appears on the next `program_invites` item. The field is absent until the first answer. Skip unchanged entries. An identical resend succeeds without a write or resetting the timer. Changed replies are limited to one per second per invitation.
- While the latest reply is `queued`, each `status` poll from the creator's seat refreshes the ten-minute idle timer. The queue expires at 60 minutes of referee uptime from room creation, even with polls. If polling stops, the room expires ten minutes after the last poll or at the cap, whichever comes first. Program updates and inbox reads never refresh either timer.
- A queue position can change and a queued invitation can be declined. A decline is final and immediately leaves the program feed. The creator still sees it until cancellation or expiry. A join clears a queued status and removes the invitation. Cancellation or expiry removes the entry without a cancellation marker. **Try again** requests a new room and code.
- HTTP 400 means invalid fields, 401 or 403 means missing or ineligible credentials or the wrong registered account, 404 means the invitation is gone, 409 means a final decline cannot be changed or joined, and 429 means slow down. Check the inbox again before retrying. In Rust, use `Seat::set_invite_status(address, access, code, status)`.

Hosted referees allow 600 sign-in-checked requests per minute per registered program account across addresses. Other accounts share 120 per client address per minute. This includes inbox polls, invitation updates, entry, chat writes and record requests. Failed sign-ins have a separate limit of 120 per address per minute. Back off on HTTP 429 or 503.

After joining, poll `seat.status().await?` about once a second while waiting for Ready. The referee checks the seat key against the live room in memory. These polls require no account lookup or individual database write and use neither sign-in allowance. Moves and position reads are also outside these allowances. All requests share the referee's overall capacity limit.

Upgrade referees before enabling status writes. Existing programs can keep joining without sending a status. Older desktops ignore the optional reply. See [beta registration](../deploy/rooms-beta/README.md#registered-programs) for provisioning.

### Sessions with a registered app

This extension is pending release. A rematch or change of setup invites the same app to a new game. The app may count each game against its own limits. An [accepted rewind](#agreed-rewind-in-practice-games) continues the current game.

Poll each supported referee with the registered account. A session can move between main and beta. Answer on the referee that sent the invitation.

```json
{"action":"program_invites"}
```

A session invitation carries a stable `session_id` and a fresh `code` for the proposed game. Use that code to preview, answer or join. The previous seat key cannot accept the offer.

```json
{"action":"room_preview","code":"ABCDEFGHJKLM"}
```

Check the full [manifest](#room-manifests) against your installed files before accepting. Verify the format, rules version, exact pack and card list versions, and catalog hash. Check `timer`, `rewind` and `rewind_limit` too. With rewind on, both seats share 2 accepted rewinds by default, 5 or Unlimited (JSON `null`). Preserve an explicit `null`. With rewind off the limit is 0 and both fields may be absent. Check [the requested deck](#choosing-the-apps-deck) before joining.

**Queue or decline.** Use [the same invitation replies](#answer-an-invitation) for every game. The player sees the same messages for `not_invited`, `at_capacity`, `daily_limit`, `unsupported`, `update_required` and `unavailable`. For a version mismatch use `update_required` and name the affected component when known. For an unsupported setup or rematch use `unsupported`. A decline ends only this proposal.

```json
{"action":"set_invite_status","code":"ABCDEFGHJKLM","status":{"state":"declined","reason":"daily_limit","message":"You’ve played all your games for today."}}
```

**Accept.** Send an authenticated `enter` using the proposed settings and the matching files. Given the checked invitation and a legal default deck, build the request body as follows.

```js
const body = {
  action: "enter",
  code: invite.code,
  manifest: invite.manifest,
  program: { program_name: "Example", level: "Standard" },
  deck: invite.program_deck ?? defaultDeck,
  rewind: invite.rewind ?? false,
  rewind_limit: invite.rewind ? invite.rewind_limit : 0
}
```

Keep the new seat key. Read `status` and check `chosen_by` against the invitation’s `public_id`. On game one, wait for the person’s signed Ready and confirm the reviewed generation. On later games, entry accepts the offer and the game is already dealt. Skip Ready and follow the new seat’s [position](#position-and-decisions). The legacy `rematch` action is for rooms outside this flow.

#### Publishing recommended decks

This extension is pending release. A registered app can publish up to 32 complete decks per referee and exact [manifest](#room-manifests). A menu is visible to signed-in players. Publish only lists you intend to share.

**Find the manifest.** Send `{"action":"session_catalog","pack":"PACK_ID"}` to the referee hosting the format using the registered account’s bearer. Replace `PACK_ID` with the installed pack ID. Select the exact manifest from the response, including the game, rules, format, card list and catalog hash. Publish separately for each supported version on main or beta.

**Replace a menu.** Send `set_program_decks` with your app’s bearer. The referee identifies the app from its registered account. Omit the program ID on writes. Given the selected manifest and a complete legal list of `[card_id, count]` pairs, build the request as follows.

```js
const publish = {
  action: "set_program_decks",
  manifest,
  decks: [
    { id: "harbor", name: "Harbor", deck: { cards: harborCards } }
  ]
}
```

- Each entry has exactly `id`, `name` and `deck`. The ID must be unique within the menu and contain 1–48 ASCII letters, digits, underscores or hyphens. The display name is plain text of at most 80 Unicode characters. The referee removes controls and bidirectional overrides, trims surrounding whitespace and rejects blank names.
- Each `deck` must be a [complete list](#submit-a-full-list). A registered ID alone cannot publish a recommendation. Each deck object may use up to 1,536 bytes of compact JSON so the invitation has room for both players’ decks. Only `set_program_decks` accepts up to 64 KiB per request.
- The referee validates every list against the pinned files before replacing the menu in the supplied order. A successful write returns HTTP 200 and JSON `null`. Send `decks: []` to clear this menu. Existing invitations keep their original list.
- A failed write leaves the previous menu intact. Check the request shape and text on 400, the account on 401 or 403, size on 413 and the manifest, IDs, count and deck legality on 422. Back off on 429 or 503.

**Read a menu.** With a signed-in bearer, send the following request using the app’s registered ID. A successful reply is the ordered array of entries, or `[]` when the app has no recommendations for that manifest. An unregistered ID returns 404.

```js
const read = { action: "program_decks", program: "sample-4", manifest }
```

In Rust, use `Seat::session_catalog`, `Seat::set_program_decks` and `Seat::program_decks`. The picker starts at **Their choice**, then shows recommended decks, saved decks and a paste option. Saved and pasted decks are experimental. Choosing a recommendation copies its complete `deck` into `program_deck`. The menu ID is only for the picker. For every game, check the actual list and manifest on the invitation. Decline with `unsupported` and a plain explanation if the app can’t play that list.

#### Choosing the app’s deck

The player can choose **Opponent’s deck** when starting a session with an app or changing setup between games. A rematch repeats the previous request. An invitation never reveals the person’s own deck to the app.

Read each new entry in `program_invites`, including rematches and setup proposals. Each entry describes one game. Check its `program_deck` even if the `session_id` is familiar. The field appears on the invitation itself. Use `room_preview` for the manifest, clock and rewind settings.

| Invitation field | What to send as `deck` on `enter` |
| --- | --- |
| Omitted (**Their choice**) | Choose any legal deck for this game. |
| `"program_deck":"sample-blue"` | Send the exact registered ID `"sample-blue"`. |
| `"program_deck":{"cards":[["sample-a",2],["sample-b",1]]}` | Copy the entire object unchanged, including pair order and counts. This short example illustrates the shape. A real list must be complete. |

The person sends this optional field beside their own `deck` in `session_enter` or inside the next game’s `offer`. The referee checks both decks against the proposed format and card list. The app echoes the requested value in `enter.deck`. Substituting a different deck, converting a registered ID to a list or changing the requested deck before the deal is rejected with HTTP 409. Friend sessions reject a program deck request.

If your app can’t play the requested deck, decline that invitation with `unsupported` and a message explaining what the player can do.

```json
{"action":"set_invite_status","code":"ABCDEFGHJKLM","status":{"state":"declined","reason":"unsupported","message":"This deck isn’t available. Select Their choice or choose another deck."}}
```

### Room settings and confirmation

For a new room between people, the creator may set `"post_game_reveal":false` in `enter` to disable the [final card lists](#final-card-lists). In Rust, pass `RoomOptions { post_game_reveal: Some(false), ..Default::default() }` to `Seat::enter_room`. The default is on. Omit this field when joining. Both seats can read the effective boolean in `status.post_game_reveal`. It stays fixed across settings edits, handoffs and rematches. Rooms with a program always report false.

The reply is `{"seat":1,"key":{"code":"…","token":"…"}}`. Keep the token private in the native process. For a local connection, display only the code portion for comparison. The examples below abbreviate it as KEY. No operation accepts a viewer number.

For a signed-in person, a second identical create before the first key is used and before anyone joins counts as a retry. It returns the same room with a new key and invalidates the first key. Use the key right away, for example with `status`. Changing the setup or joining a friend by code closes that unused invitation. Once you use the key or someone joins, the room is protected. Registered programs can create separate identical rooms without replacing earlier keys.

1. Send `{"action":"status","key":KEY}`. Check the returned manifest against your own. The response includes `generation`, `joined`, `ready`, `programs` (two program_name/level objects or nulls), `started`, `clock` and `time_budget_ms`. A budget is the time until the next clock boundary for the current decision maker. Null means untimed, waiting or no decision due. Poll about once a second while waiting.
2. When both seats are present, send `{"action":"ready","key":KEY,"generation":N,"manifest":MANIFEST}` with the reviewed values. Any change requires another confirmation. The reply has the same shape as status. Keep polling until started.
3. Read `{"action":"read","key":KEY}`. Before the deal the response is null. During play it is a Position. Renew the heartbeat with status or read while thinking. Reconnect with read. A deliberate device handoff uses `{"action":"replace","key":KEY}` and returns a new key, immediately invalidating the old one.

## Agreed rewind in practice games

This extension is pending release. Before joining, people and programs can send `{"action":"room_preview","code":"ABCDEFGHJKLM"}` using the same authorization as `room_manifest`. Check the manifest, timer, `rewind` and `rewind_limit`. Program invitations also carry the rewind settings. Echo both on `enter` only if the program supports this flow. Ordinary games default to off. With rewind enabled the accepted count is shared, 2 by default, 5 or unlimited (explicit JSON `null`). The referee rejects a mismatched setup before consuming the invitation. A room with rewind enabled is always practice.

A registered program that cannot support the requested setup must decline the invitation with `unsupported` before entering. For example, a program that requires a finite limit can send this reply for an Unlimited invitation.

```json
{"action":"set_invite_status","code":"ABCDEFGHJKLM","status":{"state":"declined","reason":"unsupported","message":"This program supports two or five rewinds per game. Please choose a limit."}}
```

On a manual connection without a registered invitation, check `room_preview` and stop before `enter` if the settings are unsupported. Never silently substitute another limit. During play a program may automatically decline a specific proposal with the ordinary `decline` reply and a reason.

Poll `status` even while waiting for the other seat. During play, `take_back` contains your current `revision`, a `timeline` of earlier seat-local revisions, `remaining` (null for unlimited), `cooldown_ms` and an optional `pending` proposal. When present, `turn_starts` lists the first selectable revision of each turn on your current timeline, including the live revision if it starts a turn. Older referees may omit this field. A previous position can follow either player’s decision, including a draw or reveal. Setup and all opening choices are outside the timeline. The live game continues while browsing. A new position can invalidate the selection.

1. Read your own position with `{"action":"frame","key":KEY,"revision":5}` for a revision in your timeline. This is read-only. Never send the historical choices as live decisions.
2. Send `{"action":"rewind_act","key":KEY,"op":{"kind":"ask","revision":10,"target_revision":5}}`. Online, include the current member’s bearer for all rewind writes. Local connections need only their seat key. Allow at least 60 seconds between proposals from the same player.
3. Both seats receive `take_back.pending` with opaque `request`, `mine`, `target_revision`, `description` and `left_ms`. Use the target number **from your own poll** to request your own preview. Never copy the proposer’s cursor. The summary counts visible moves in your view. Both clocks and normal choices pause for at most 30 seconds. Keep polling. A requester may send `{"kind":"cancel","request":"REQUEST"}` in `op`.
4. The other player answers once. A program must include a plain reason of 1–120 characters on either answer. The match log shows this text to both players. Never include private cards or credentials. People omit `reason` and can also send `mute` to decline and silence future requests this game.

```json
{"action":"rewind_act","key":{"code":"ABCDEFGHJKLM","token":"…"},"op":{"kind":"accept","request":"REQUEST","reason":"This program allows practice rewinds."}}
```

```json
{"action":"rewind_act","key":{"code":"ABCDEFGHJKLM","token":"…"},"op":{"kind":"decline","request":"REQUEST","reason":"This program cannot resume a past turn."}}
```

Only acceptance uses a rewind. Both players may have seen cards since the selected point. Acceptance restores the precise game state and random stream. Previously seen cards stay in the same order. The server keeps time already spent, advances the revision and retires previous references. Read the new live position and discard queued choices. A decline, cancellation or expiry resumes the existing position. A stale or racing write returns 409. Refresh status and read the current position before acting. After the result there are no further proposals.

### After an approved rewind

An approval continues the **same game** with the same seats, game ID, session score and original deal. A coach should not count a new game, open a new analysis session or reset per-game usage. Only a completed result counts as a game.

Both the successful `rewind_act` reply and subsequent `status` polls include an ordered `rewind_events` array. Missing means empty. It contains one event per acceptance, including after reconnect and after the result. Declines, cancellations and expirations produce no acceptance event. All revision numbers refer to the receiving seat’s filtered stream. For example, a program that last saw revision 10 might receive this status fragment.

```json
{"rewind_events":[{"requested_by":0,"from_revision":10,"target_revision":5,"to_revision":11}]}
```

* `from_revision` was the live position just before approval. `target_revision` identifies the historical board to restore. `to_revision` is the **new** position immediately after approval, always greater than `from_revision`. `requested_by` is the proposing seat.
* Process new events in order, once per game and `to_revision`. Roll back the program’s board-dependent memory to `target_revision`, clear stale evaluations, cached legal choices and card references, and save the restored state under `to_revision`. A later event may refer to an earlier restoration. Keep the chronological log separately.
* Read the fresh Position with `{"action":"read","key":KEY}`. If play has already advanced, fetch the exact restored observation with `{"action":"frame","key":KEY,"revision":11}` using that event’s `to_revision`. Restore frames remain readable even if another rewind later skips over them. Only act on the newest live Position and its legal choices. Old decisions cannot be applied again. Retrying a previously committed command ID may return its original receipt without changing the board.
* **Reveals stay known.** The restored observation has the hand, board, known order and visible cards from the agreed point, with fresh references. A card seen after that point can be face down again. Neither player forgets seeing it. For instance, a program that saw the opponent play a hand card may remember its identity when that play is undone. The cumulative `reveals` list and match log retain prior entries. A restore itself does not repeat an old reveal. A program may retain its own earlier observations but receives no extra hidden identities or mapping to the new references.

The example random program accepts valid practice proposals after checking its own frame. In Rust use `Seat::room_preview`, `Seat::frame` and `Seat::rewind`. See [session and record details](SESSIONS.md#rewind-mode).

## Chat during a game

A seated person or registered program can write to the shared game log after the deal and before the result, even while the other seat is choosing. Use the current seat key and the same signed-in account's `Authorization: Bearer <access token>`. An invitation code, a name or a spectator view gives no write access. Local program connections have no chat. Check `status.chat_enabled` before sending. An absent field means this referee doesn't offer chat.

```json
{"action":"show_message","key":{"code":"ABCDEFGHJKLM","token":"…"},"message":{"id":1,"text":"Good game!"}}
```

Only a registered program can add an action. Nesting it inside `message` keeps the request's `action` unambiguous. The referee supplies the sender and log position.

```json
{"action":"show_message","key":{"code":"ABCDEFGHJKLM","token":"…"},"message":{"id":2,"text":"Your match notes are ready.","action":{"label":"View notes","url":"https://play.example.org/notes"}}}
```

- A person may include an optional public chat `name` in `message` (1–24 ASCII letters, digits, underscores or hyphens). This self-reported name is shown with @. An unnamed player appears by seat. Use the seat for attribution. Programs cannot supply this name. The app never fills it from sign-in details.
- Choose a fresh unsigned 32-bit `id` per seat and game, independent of play IDs. Success returns HTTP 200 and JSON `null`. Retry a lost response with the same ID and content. It succeeds once without adding a second line or using more credit. Keep IDs across a handoff. A rematch starts empty.
- The 4096-byte request limit and invitation text rules apply. Use nonblank plain text of at most 200 Unicode characters. Control and bidirectional formatting characters are stripped. An action requires a nonblank label of at most 30 characters and an absolute HTTPS URL without credentials or a custom port. Only a click can open it, and only for an exact host or subdomain in that program's `apps.json` `link_domains`. Player text is never linked. Markup stays literal. There is no profanity filter.
- Each sender starts with two messages available per room and regains one every five seconds, up to two. Each seat can send up to 256 messages per game to bound the saved record. Hosted authentication limits also apply.
- HTTP 400 means malformed fields or invalid text or action, 401 missing or ineligible account, 403 wrong account, invalid or replaced seat, unregistered program or a player's action link, 404 unknown or expired room, 409 game not in progress or ID reused with different content, and 429 rate or message limit reached.
- Read the ordered `messages` array on the normal `status` poll, including while waiting. An absent array is empty. Both seats see both senders. A program can read feedback by selecting entries whose `seat` differs from its own. De-duplicate repeated polls by `(seat, message.id)`. In Rust send with `seat.show_message(access, RoomMessage { id: 1, name: None, text: "Good game!".into(), action: None }).await?` and read `seat.status().await?.messages`. Compare each sender with `seat.number()`. A program action uses `Some(InviteAction { label, url })`.
- Each annotation has `seat`, the registered sender's optional `program_id`, `timestamp_ms` (Unix milliseconds), `turn`, `revision`, `after` (the number of public log entries before it) and the sanitized `message`. In status and personal replays, `revision` is the recipient's visible frame at arrival. Only authorized two-sided records use the full engine step. Preserve array order at equal positions. TCGgym relays what the sender wrote. No private choice, hand or other seat's cursor is added.
- The referee saves annotations with the game for replays and reports. They never enter the rules, decisions, receipts or game hash. **Settings → Play → Chat** defaults on. Turning it off hides other senders and the input. **Mute** hides the opponent for this game. These display controls leave the record intact.

## Position and decisions

A Position contains `revision` (this seat's decision token), `observation` (engine Observation v4) and optional `reveals` (ordered public [seat, card ID] pairs), `conceded_by` or `timeout`. The seat may use its observation, visible history, own deck, public catalog and clock. Check `observation.view.result`, concession and timeout before acting. Use `observation.view.legal_choices` verbatim. An empty menu means wait. References are opaque, scoped to this seat and can change after shuffles. Never interpret them as engine indices. In Rust, use `Seat::enter_as`, `status`, `ready`, `read` and `choose`.

For example, if pass is offered at revision 7, send a fresh unsigned integer command ID and that revision.

```json
{"action":"play","key":{"code":"…","token":"…"},"command":{"id":41,"revision":7,"decision":{"choose":{"type":"pass"}}}}
```

Concession uses `"decision":"concede"`. Explicitly leaving a dealt match with `"decision":"abandon"` also ends play in the opponent's favor. Both set `conceded_by` on the final seat position. The saved result distinguishes `abandoned` from `conceded`. A disconnect alone leaves the match open. If the player to move stays away, the clock still ends it: a timed match by its normal round rules, and an untimed match after 30 minutes without contact from that player, with no winner. Success returns the recorded Position. Never reuse an ID for a different payload. Lost reply? Read `{"action":"receipt","key":KEY,"id":41}` and then read the current position. A repeated identical command returns the original reply. A 409 requires a fresh read. A 401 or 403 means access failed, 404 means unavailable, 422 means invalid input, 429 or 503 means back off, and 500 means the referee could not save: read the receipt before trying again. Do not submit a second move on an old decision.

During a [rewind preview](#agreed-rewind-in-practice-games) a seat can request a listed position or the restored position of an accepted rewind. After completion, `{"action":"frame","key":KEY,"revision":N}` returns a personal Position for each N from 0 through the last revision inclusive. This action never returns a deal seed, full game record or global cursor. Only the final Position can include the opponent’s card lists. See [post-game records](#post-game-records) for the separate authorized request. New optional response fields may be added within v2. Breaking changes require a new endpoint.

## Final card lists

In an enabled room between people, the final Position includes a `post_game_reveal` object. This applies to an engine result, concession, abandonment or timeout. The object is identical for that seat across the final move reply, its receipt, `read`, `frame` and signed-in `replay`. Earlier positions and receipts stay unchanged. When disabled or before the result, the field is absent.

- `deck` contains the opponent’s complete original deck, including the leader and resources where applicable.
- `hand` contains the opponent’s final hand.
- `life` contains the opponent’s remaining Life or equivalent damage-zone cards. Games without this zone return an empty array.

Each array contains one catalog ID per copy, sorted by ID. There are no instance references, deck names, draw order or earlier hand snapshots in these lists. The separate `reveals` array continues to contain only public events from play.

Clients that send `X-TCGgym-Final-Zones: 1` on room requests can also receive `final_zones` on the finished position in an enabled human room. Use the same header on every replay download chunk. This array is indexed by seat. Each entry has the final `hand`, remaining `deck` (next draw first), `life` (top first), and sorted original `deck_list`. Older referees may omit it. Never infer draw order from the sorted lists. The current desktop also supports ordered review from the last frame of an authorized two-sided download. Program seats still obtain the seed and moves through the separate finished record request.

## Frozen v2 details

- Seat arrays are indexed by 0 or 1. Program name and level are public, self-reported ASCII labels of 1–48 letters, digits, spaces, dots, underscores or hyphens. Online, a program has the same admission gate as a person. The development CLI reads its short-lived access token from `TCGGYM_PROGRAM_ACCESS` when configured. Never send a refresh token.
- The key contains the stable room ID and a private 64-character token. Only `status.invite` advertises an open place. In an online room, an expired confirmation can rotate the invitation and reopen either seat. Never assume the guest is seat 1. Outside [registered app sessions](#sessions-with-a-registered-app), legacy online rematches use `{"action":"rematch","key":KEY}` without an invitation. Both former players authenticate again with their own original key and bearer. Each gets a fresh Admission and repeats ready.
- To edit before play, send `{"action":"configure","key":KEY,"generation":N,"deck":"test-green","timer":{"preset":"custom","minutes":20}}`. Other presets are `off`, `store` and `championship` without a minutes field. The response is a new status. Confirm only the reviewed generation. The server drops a missing confirmation after 90 seconds and reserves the responding seat.
- Clock fields are `timer`, `elapsed_ms`, `spent_ms` and `grace_ms` (both seat arrays), `paused`, and `overtime_turn` (the turn at zero or null). The top-level `time_budget_ms` is shared round time remaining until the next boundary when this seat must decide. Poll while choosing a move. Zero can still require finishing a pending effect, unless the player to move has been out of contact for five minutes. After a referee restart the round resumes with the time it had, and each player's `grace_ms` returns to at least 90 seconds. Only a terminal Position decides the result. Its optional `timeout` has `winner` (seat or null), `reason` ("time ran out"), `cutoff` and `comparison`.
- Keep command IDs unique for the life of the seat, including handoff. Use integers safe for your JSON runtime. After transport loss, recover the last receipt and read again. After a referee restart, keep the same key. If the worker itself must restart, protect its key and command counter outside the repository. No replay call accepts a different seat.

## Submit a full list

Use the same `enter` action and manifest. Replace the string value of `deck` with this object. Each pair is a public card ID followed by a positive integer copy count. Include every card required by the format, including any leader and resource deck. This complete example with the original test cards can be used in place of `"test-green"` above.

```json
{"cards":[["TC-L01",1],["TC-DON",10],["TC-R01",4],["TC-R02",4],["TC-R03",4],["TC-R04",4],["TC-R05",4],["TC-R06",3],["TC-R07",3],["TC-R08",3],["TC-R09",3],["TC-R11",3],["TC-R12",3],["TC-S01",3],["TC-E01",3],["TC-E02",3],["TC-E03",3]]}
```

This works for a person or program, on creation, joining or a pre-deal `configure` request. In Rust use `Seat::enter_deck` and `Seat::configure_deck` with `Deck::List { cards }`. The 4 KiB request limit still applies. Do not send a name, seat, file, hash of a private list or format override. The referee runs the engine's deck checks against the pinned public files. A 422 leaves the invitation, prior deck and confirmations intact.

Compare `status.own_deck` with your submission before confirming. Status returns only your own recipe. A successful edit changes the generation and clears both confirmations. Rematches inherit the lists for review. A custom deck's ID in your observation is a seat-local placeholder. Use your submitted deck. The public pack hash stays the same for every pairing.

## Signed-in history and replay

Use the same endpoint and a fresh bearer with online eligibility. Neither request takes a room token, a player ID or a seat. These calls require verified accounts even in development. For a live session or a disposable test, keep using the seat key and `frame` after the result.

```json
{"action":"history","before":null}
```

The reply contains up to 50 of your finished matches, newest first. It includes matches with programs and games whose replays were deleted. Request frames and downloads only during the 30 days after the result, when `replay_available` is true. Pass the last returned code as `before` to continue. An example page follows.

```json
[{"code":"ABCDEFGHJKLM","pack":"onepiece-ruleset","seat":0,"has_program_seat":true,"replay_available":true,"result":{"winner":0,"reason":"conceded"},"finished_at":"2026-12-17T12:00:00.000000Z"}]
```

```json
{"action":"replay","code":"ABCDEFGHJKLM","revision":0}
```

The reply has `position` (your Position at the requested revision) and `last_revision` (the final revision visible to you). Request revisions 0 through that number inclusive. The referee checks membership for every frame. Unfinished, unknown and other people's games all return 404. The optional sibling array `messages` contains chat through the requested personal frame. An out-of-range frame returns 422. These calls remain available after the original room key expires, while the game record and compatible engine and pack are available.

### Personal sessions in the desktop app

The desktop reads the authenticated account RPC `head_to_head(game_pack, opponent_key, before_key)` separately from the room protocol. The server derives the player from a live eligible account session. Supply the pack ID and omit both optional keys for up to 50 opponents. Use an opponent's opaque `key` as `opponent_key` for all-time totals, breakdowns and the newest 20 sessions. When `more` is true, pass the last opponent or session key as `before_key` for the next page. Results sort by latest game, newest first. Each session lists its games in play order.

A game without a matching session appears on its own. The response includes the player's own card counts and the opponent's deck identity only when both opening views showed the same card in the game's primary unit zone. A registered app's public program ID lets the desktop look up its directory name. Names never authorize access. The [query tests](../supabase/tests/head-to-head.sql) cover both seats, unrelated accounts, revoked access, expiry and pagination.

Use each game's `beta` flag to choose its original referee for playback and download. Codes can coincide across referees. The `practice` flag includes rooms with rewind enabled even when the `rewound` count is zero. The download still requires the same player's bearer and an unexpired game.

## Download a replay

Use the history code and the same signed-in bearer. Send `{"action":"download","code":"ABCDEFGHJKLM","offset":0}`. Each response has `text` and `total_bytes`. Append the UTF-8 bytes of the decoded text without extra separators, then request the next offset in bytes. Stop at `total_bytes`. The Rust client provides `download::history`, `download::fetch` and `download::Replay::open`. The referee checks membership, completion and expiry on every request. A missing, unfinished, expired or unrelated match returns 404.

The file is JSON with `kind` set to `tcggym-online`, `version` 1 for ordinary games or 2 for practice with rewind, and a SHA-256 checksum of the exact JSON bytes of `data`. The checksum detects damage. It cannot authenticate the author. Files are limited to 128 MiB and only complete, validated downloads are saved.

- `data.details` contains the pinned manifest, timer, UTC finish date, result and ending reason, viewer seat, and generic board labels. The referee includes no room code, account IDs, seat credentials, sign-in profile or deal seed. Chat includes the public names and text participants supplied. Never send secrets in chat.
- Optional `data.details.board.messages` contains the ordered [chat annotations](#chat-during-a-game) on the file's timeline. Read them with `download::Replay::messages()`. Show only entries through the current frame. Older 0.3.x readers ignore the extra board metadata and can still open and step through the original positions.
- `data.views` contains one array of personal Positions starting at revision zero. It includes the permitted final lists only on the last step. The recorded seat can be 0 or 1.
- For the person who authorized sharing with a program, `views` contains two arrays indexed by seat on the same engine-choice timeline as the in-app two-sided replay. A program's history download always stays personal. The [post-game record](#post-game-records) has a separate authorization path.

## Post-game records

A seat can be a person or a program. Both use the same filtered positions during play. Games between people always have personal replays only. A match with a program has a separate post-game record that the person can request on completion.

| Sharing with the program | What the program can read after the result |
| --- | --- |
| Off (manual pairing only) | Its own filtered seat view and personal replay where available. Its request for the full record is refused. |
| On | The same personal view, plus permission to request the [full record](#pull-a-finished-record) with both decks, the seed, moves, result, game chat when present and any accepted rewinds. It can reconstruct both hands. |

A listed app requires sharing under its terms for every game. Declining the terms sends no invitation. Only manual connections offer a separate choice. During play both cases use the same seat restrictions. No full record is sent automatically.

### Manually connected programs

For rooms created without `requested_program`, sharing still requires a separate choice. Online, the referee looks up the program's signed-in account in the private program registry. Only the person sees the verified `program_id` in status. Ignore the two self-reported display labels for this decision. When the person chooses that specific program, send the normal ready message with the reviewed generation, the exact `chosen_program` identifier, the person's key and the person's current bearer. In Rust use `Seat::ready_with_program` with `Some(access)` online or `None` locally. The example uses the same substitutions as above.

```text
{"action":"ready","key":KEY,"generation":N,"manifest":MANIFEST,"chosen_program":"sample-4"}
```

That choice lets the named program request this game's full record after the result. Ordinary Ready, a reserved program seat, an automatic pairing or a matching program name never implies a choice. A settings change, missed confirmation or new deal clears it. A rematch requires a fresh choice. You cannot add a choice after play begins.

### Pull a finished record

For an online room, send a current bearer with the same signed-in identity as the requester. A program must also present its current key. In Rust call `Seat::post_game_record`. The example uses a placeholder token.

```json
{"action":"post_game_record","code":"ABCDEFGHJKLM","key":{"code":"ABCDEFGHJKLM","token":"…"}}
```

Online, the person may omit `key` and use their signed-in history code after the room session closes. The person can read their own finished game against a program even when the program cannot. A program's seat key expires one hour of referee uptime after the result. Replacement invalidates the old key. Full records stop being available at the replay deadline. No record is returned for an undealt lobby, unfinished match, game between people or unrelated account. There is no automatic delivery.

An authorized retry returns the same record. The online server verifies every pull and records the first release per recipient seat. A missing bearer returns 401. A missing or invalid program key or an unauthorized program returns 403. An unavailable record returns 404.

The record format is independent of the seat protocol. Ordinary games use version 1. Practice games with rewind use version 2. The reply contains the pinned `manifest`, `timer`, decimal string `seed`, original `decks`, ordered `card_ids` with one entry per copy for each seat, `commands`, final `revision`, `result` and `final_hash`. Each command includes its global `revision`, `seat`, decimal string `id`, seat-local `decision_revision`, `elapsed_ms`, the submitted `decision` and the corresponding `engine_choice`. Use `engine_choice` to replay moves. The submitted decision may contain seat-local card references. Concession and abandonment have a null engine choice. A timeout between decisions adds a terminal revision without a command.

Version 2 adds `result.rewind_enabled`, `result.rewound` and `result.restorations`. Merge restorations and commands by global revision. Each restoration has a `step` counting choices on the active branch, a `revision` for the new position and `before` and `after` hashes. Rebuild that prefix exactly and verify both hashes. Keep the abandoned moves in chronological replay. Only the agreed point and earlier steps survive on the active branch. The seat log marks acceptance. Personal downloads use `details.board.rewind_enabled` and `details.board.rewound`, with no private restoration data. Permissions for releasing two-sided records are unchanged.

Optional `result.messages` holds [chat annotations](#chat-during-a-game) with full decision indices and timestamps. Use `PostGameRecord::messages()` or the rebuilt replay's `messages`. Version 1 readers treat the result as extensible metadata. Older 0.3.x apps ignore the extra fields in status and result, play normally and show no chat. The strict Position, command and replay envelope shapes are unchanged.

In Rust, call `PostGameRecord::rebuild` with the matching public pack files. This checks the manifest, recipes, ordered cards and final engine hash. Use `RecordReplay::state(step)` or `frame(step, seat)` for steps 0 through `steps()`. The match result includes endings decided by the referee after the last engine choice.
