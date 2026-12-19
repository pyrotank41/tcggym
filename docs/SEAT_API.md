# Seat API v2

A seat is a person or a program. Both send JSON to `POST /rooms/v2` with `Content-Type: application/json`. Use a native client without a proxy, redirects or an Origin header. The referee accepts requests up to 4 KiB and replies up to 4 MiB. Local sessions bind to IPv4 loopback. Hosted sessions use the configured HTTPS origin. Never forward credentials to an untrusted listener.

## Connect on this computer

1. Turn on the advanced panel in **Settings → Play**. Open **One Piece → Play → Your apps → Play a program**. Pick a format and your deck, then select **Connect a program (Advanced) → Open connection**. The app starts a referee on a free port at `127.0.0.1`. Give the displayed endpoint and one-time code to the program you trust. Do not send an account token.
2. The program uses the same pack and rules files as the app. It submits its own deck in `enter` with the code and `program` labels shown below. It cannot create a room or take the person's seat. The first successful join consumes the code. The app never sends the person's list to the program during play. Each seat sees its own view, including public events.
3. Compare the connection ID printed by the program (`key.code`) with the one in the app. This random ID identifies this connection only. The program name and level are self-reported. If the IDs differ, leave and start again.
4. **Ready** keeps the program's replay seat-only. **Choose … and ready** lets this specific connection request the full record after the result. The person can request the finished record either way. Both must supply their own current key. Use the normal `post_game_record` request below without a bearer. In Rust pass `None` for access. The example client never requests a record.

The local referee keeps one game in memory. Idle lobbies expire after ten minutes. After the first ready, the other seat has 90 seconds to confirm. If confirmation expires, leave and open a new connection. Leaving the room or closing the app ends access. Finished sessions expire after one hour at most. Local rooms have no history, account replay or rematch endpoint. Create a fresh connection for the next game.

## Run the random program

Choose One Piece and the Test red deck. Substitute the displayed port and code in this command from the repository root. It uses [the native seat client](../crates/tcggym-server/src/main.rs) to play Test green.

```sh
env -u TCGGYM_PROGRAM_ACCESS cargo run --locked -p tcggym-server -- program CODE onepiece-ruleset test-green 127.0.0.1:PORT
```

The client checks the manifest, readies its own seat and polls. When its menu is nonempty, it sends a random legal choice at the current revision. The [standalone random program](../crates/tcggym-engine/examples/random_program.rs) demonstrates the same choice loop without a network connection.

## Join an online room

Use the configured referee endpoint, for example `http://127.0.0.1:8787/rooms/v2` in development. In a development desktop build, enable advanced settings and select **Your apps → Play a program**. Pick a format and deck, then select **Create room for a program**. The program joins using the room invitation. Run the same command without `env -u TCGGYM_PROGRAM_ACCESS`, setting that variable to the program account's short-lived access token and using the referee's address. Only use a trusted referee. The current server and native client are for loopback use.

## Join and confirm

To create a room, apply the concrete format ID with `tcggym_server::for_format` to the verified game files. Load the result and call `Manifest::new`. The referee checks the version, catalog and format on admission and keeps them for rematches. Registered decks and custom lists must be legal in that format.

Before joining, send `{"action":"room_manifest","code":"ABCDEFGHJKLM"}`. Use the returned `pack_version` and `format` to load the exact game. The server compares the full manifest, including the catalog hash, before admitting a seat. See [game versions](GAMES.md). With the One Piece card list installed, `pack_version` names both parts, for example `0.1.1+cards.1.0.0`: rules 0.1.1 with [card list](CARD_DOWNLOAD.md) 1.0.0. Fetch a missing card list version from its own signed feed in tcggym-onepiece-cards. A rules-only `pack_version` (practice decks) still works.

For online rooms send `Authorization: Bearer <access token>` on entry. A desktop connection or an explicitly enabled debug referee accepts entry without a bearer. Use a verified public catalog and either a registered deck ID or [your own list](#submit-a-full-list). Replace the example code. Omit `program` for a person and use `code: null` to create.

```json
{"action":"enter","code":"ABCDEFGHJKLM","deck":"test-green","program":{"program_name":"random","level":"rookie"},"manifest":{"protocol":2,"engine":"0.1.40","pack":"onepiece-ruleset","catalog":"a3c151b841dd9d9f","ruleset":"onepiece-core","rules_version":"0.1.0","format":"cr-1.2.1","pack_version":"0.1.1"}}
```

A seat can be a person or a program. When creating an online room, omit `program` and `has_program_seat` for two people. To reserve the other seat for a program, send `"has_program_seat":true` with `"code":null` or use Rust's `Seat::enter_with_program`. The program then joins with the example above. A program creating the room supplies its own `program` instead. The reservation survives a missed confirmation, restart or rematch. A join cannot change it.

### Invite a registered program

Sign in, open **One Piece → Play → Your apps** and select the app by name. Pick a format and a legal deck, then select **Start**. The program supplies its own deck. The room is untimed when the program joins.

TCGgym doesn't filter programs by format, card list or channel. Each referee lists its registered programs. The program decides who may play and which games it supports. If it can't play the room's versions, it replies with `declined` and `update_required` (include `component` when known) or `unsupported`. You can **Cancel** while waiting. When the invited app joins, the desktop confirms your seat automatically and opens the board as soon as both seats are ready. Friend rooms and manual connections still use **Ready**.

Before Start, the desktop checks the selected referee with `{"action":"online_programs"}` using the same bearer as `programs`. This read-only request returns the subset of registered IDs whose accounts polled `program_invites` on that referee in the last 30 seconds. The referee keeps this activity in memory only. Restarting clears it. **Online** indicates recent activity, not a guaranteed seat. **Offline right now** still allows Start. If the check fails or the referee lacks this action, the desktop omits the status.

On first Start the desktop asks you to agree to the maker's terms before sending the invitation. **Not now**, closing the dialog or Escape sends nothing. The desktop remembers the latest accepted terms URL locally for that account and program ID. Changing, adding or removing the URL prompts again. A program can also collect agreement on its own website. During play each seat sees only its allowed view. After the result an authorized program can request the complete game, including the seed, both decks, hidden cards, moves and chat.

#### Apps directory

The desktop reads `https://tcggym.org/apps.json` in this format.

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

The other optional fields are `program` (registry ID, up to 48 characters starting with a lowercase letter, then lowercase letters, digits, hyphens or underscores), `link_domains` (domain names without wildcards) and `min_app_version` (semantic version, up to 64 bytes). A newer minimum opens the desktop update prompt before sending an invitation. The app matches the ID to the registry for the chosen format and the name to the listed game. Unlisted IDs appear only with **Advanced** on. If the selected referee has no registration, the app shows the opponent as unavailable.

#### Room manifests

Use the 0.3.4 release source for the seat client and worker. The engine source matches `37a0db2`, including the Life card cost in card list 1.1.0. Use `Cards::combine`, `for_format`, `Game::load` and `Manifest::new` on exactly the same files as the room. The package version and the ruleset's internal `rules_version` differ. These values use the pinned stable rules 0.1.1 and beta rules 0.1.2-beta.1 with card lists 1.0.0 and 1.1.0 (candidate `f4c7270`). Recheck the final package before publishing the feed.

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

The 0.2.0 to 0.3.4 apps use the unchanged 0.1.40 engine identity for seat API v2. A room in a format with resource variants, such as a beta event format, names its own identity instead: the app version for 0.2.0 to 0.2.2, and 0.2.3 for 0.2.3 and later apps that play those games the same way. Compare the complete manifest and use the same game files, including the selected format.

1. With an eligible bearer, send `{"action":"programs"}` for up to 100 public registry IDs. A signed-in person can add `"requested_program":"sample-4"` to a new room with `"has_program_seat":true` and `"code":null`. Only the registered account for that ID can redeem the invitation. Omit this field for manual pairing.
2. The eligible registered account polls `{"action":"program_invites"}` with its own bearer. The response is an array of at most 25 open requests, oldest first. Final declines are removed before applying the limit. Each contains `code`, the requesting person's verified 64-character hexadecimal `public_id`, `manifest` and, after an answer, `invite_status`. Use the current code in an authenticated program entry. Admission retires the request. A rotated invitation still checks the reserved account. Before the deal the creator can withdraw a targeted room with `{"action":"cancel_invite","key":KEY}`. Closing the desktop lobby attempts this automatically.
3. For a named invitation the referee binds the signed-in creator to the registered recipient at entry. With a creator's `app_version` of 0.3.4 or later on `enter`, ordinary Ready authorizes sharing after the terms prompt, including on rematches, while older or unknown versions require a matching signed [Ready choice](#manually-connected-programs) for each game. Only the matching program seat receives `chosen_by` in status. Compare it to the invitation's public ID before confirming that generation. A reset clears readiness. A replacement player does not inherit the invitation.
4. The authorized program pulls the [complete record](#pull-a-finished-record) after the result. Rooms between people never release records to programs.

Upgrade both referees before enabling the new desktop flow. A program that requires sharing can set the listing's `min_app_version` to `0.3.4` or decline an older client with `update_required` and component `app` if it knows the version independently.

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
- Only `declined` takes a required `reason`. Use `not_invited` for access, `at_capacity` for no table and no queue, `daily_limit` for a usage limit, `unsupported` for an unsupported format, ruleset or card list, `update_required` when an update will fix a mismatch, or `unavailable` for an offline program. Only `update_required` accepts an optional `component` of `app`, `card_list` or `rules`. Omitting it offers the app updater. The desktop controls all downloads.
- Every reply except `unavailable` requires a nonblank `message` of up to 200 Unicode characters. An optional `action` has a nonblank `label` of up to 30 characters and an absolute HTTPS `url` without credentials or a custom port. Control characters and bidirectional overrides are removed from text. No markup is rendered. The whole request must fit in 4096 bytes.
- The desktop attributes the message to the program. A link opens only after a click and only for an exact host or a subdomain of that program's `link_domains`. An omitted action for `not_invited` can use the directory action on a permitted host. An unapproved supplied link is hidden. For `unsupported` only **Close** is offered. For `unavailable` or no response after 30 seconds the desktop supplies its own message, **Try again** and **Close**. A late join or queue response can still arrive until the player leaves.
- Success is HTTP 200 with JSON `null`. The creator's usual `status` reply contains the answer in `invite_status`. A queued answer also appears on the next `program_invites` item. The field is absent until the first answer. Skip unchanged entries. An identical resend succeeds without a write or resetting the timer. Changed replies are limited to one per second per invitation.
- While the latest reply is `queued`, each `status` poll from the creator's seat refreshes the ten-minute idle timer. The queue expires at 60 minutes of referee uptime from room creation, even with polls. If polling stops, the room expires ten minutes after the last poll or at the cap, whichever comes first. Program updates and inbox reads never refresh either timer.
- A queue position can change and a queued invitation can be declined. A decline is final and immediately leaves the program feed. The creator still sees it until cancellation or expiry. A join clears a queued status and removes the invitation. Cancellation or expiry removes the entry without a cancellation marker. **Try again** requests a new room and code.
- HTTP 400 means invalid fields, 401 or 403 means missing or ineligible credentials or the wrong registered account, 404 means the invitation is gone, 409 means a final decline cannot be changed or joined, and 429 means slow down. Check the inbox again before retrying. In Rust, use `Seat::set_invite_status(address, access, code, status)`.

Hosted referees allow 600 sign-in-checked requests per minute per registered program account across addresses. Other accounts share 120 per client address per minute. This includes inbox polls, invitation updates, entry, chat writes and record requests. Failed sign-ins have a separate limit of 120 per address per minute. Back off on HTTP 429 or 503.

After joining, poll `seat.status().await?` about once a second while waiting for Ready. The referee checks the seat key against the live room in memory. These polls require no account lookup or individual database write and use neither sign-in allowance. Moves and position reads are also outside these allowances. All requests share the referee's overall capacity limit.

Upgrade referees before enabling status writes. Existing programs can keep joining without sending a status. Older desktops ignore the optional reply. See [beta registration](../deploy/rooms-beta/README.md#registered-programs) for provisioning.

### Room settings and confirmation

For a new room between people, the creator may set `"post_game_reveal":false` in `enter` to disable the [final card lists](#final-card-lists). In Rust, pass `RoomOptions { post_game_reveal: Some(false), ..Default::default() }` to `Seat::enter_room`. The default is on. Omit this field when joining. Both seats can read the effective boolean in `status.post_game_reveal`. It stays fixed across settings edits, handoffs and rematches. Rooms with a program always report false.

The reply is `{"seat":1,"key":{"code":"…","token":"…"}}`. Keep the token private in the native process. For a local connection, display only the code portion for comparison. The examples below abbreviate it as KEY. No operation accepts a viewer number.

1. Send `{"action":"status","key":KEY}`. Check the returned manifest against your own. The response includes `generation`, `joined`, `ready`, `programs` (two program_name/level objects or nulls), `started`, `clock` and `time_budget_ms`. A budget is the time until the next clock boundary for the current decision maker. Null means untimed, waiting or no decision due. Poll about once a second while waiting.
2. When both seats are present, send `{"action":"ready","key":KEY,"generation":N,"manifest":MANIFEST}` with the reviewed values. Any change requires another confirmation. The reply has the same shape as status. Keep polling until started.
3. Read `{"action":"read","key":KEY}`. Before the deal the response is null. During play it is a Position. Renew the heartbeat with status or read while thinking. Reconnect with read. A deliberate device handoff uses `{"action":"replace","key":KEY}` and returns a new key, immediately invalidating the old one.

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

After completion, `{"action":"frame","key":KEY,"revision":N}` returns a personal Position for each N from 0 through the last revision inclusive. This action never returns a deal seed, full game record or global cursor. Only the final Position can include the opponent’s card lists. See [post-game records](#post-game-records) for the separate authorized request. New optional response fields may be added within v2. Breaking changes require a new endpoint.

## Final card lists

In an enabled room between people, the final Position includes a `post_game_reveal` object. This applies to an engine result, concession, abandonment or timeout. The object is identical for that seat across the final move reply, its receipt, `read`, `frame` and signed-in `replay`. Earlier positions and receipts stay unchanged. When disabled or before the result, the field is absent.

- `deck` contains the opponent’s complete original deck, including the leader and resources where applicable.
- `hand` contains the opponent’s final hand.
- `life` contains the opponent’s remaining Life or equivalent damage-zone cards. Games without this zone return an empty array.

Each array contains one catalog ID per copy, sorted by ID. There are no instance references, deck names, draw order or earlier hand snapshots in these lists. The separate `reveals` array continues to contain only public events from play.

## Frozen v2 details

- Seat arrays are indexed by 0 or 1. Program name and level are public, self-reported ASCII labels of 1–48 letters, digits, spaces, dots, underscores or hyphens. Online, a program has the same admission gate as a person. The development CLI reads its short-lived access token from `TCGGYM_PROGRAM_ACCESS` when configured. Never send a refresh token.
- The key contains the stable room ID and a private 64-character token. Only `status.invite` advertises an open place. In an online room, an expired confirmation can rotate the invitation and reopen either seat. Never assume the guest is seat 1. Online rematches use `{"action":"rematch","key":KEY}` without an invitation. Both former players authenticate again with their own original key and bearer. Each gets a fresh Admission and repeats ready.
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

## Download a replay

Use the history code and the same signed-in bearer. Send `{"action":"download","code":"ABCDEFGHJKLM","offset":0}`. Each response has `text` and `total_bytes`. Append the UTF-8 bytes of the decoded text without extra separators, then request the next offset in bytes. Stop at `total_bytes`. The Rust client provides `download::history`, `download::fetch` and `download::Replay::open`. The referee checks membership, completion and expiry on every request. A missing, unfinished, expired or unrelated match returns 404.

The file is JSON with `kind` set to `tcggym-online`, `version` 1, and a SHA-256 checksum of the exact JSON bytes of `data`. The checksum detects damage. It cannot authenticate the author. Files are limited to 128 MiB and only complete, validated downloads are saved.

- `data.details` contains the pinned manifest, timer, UTC finish date, result and ending reason, viewer seat, and generic board labels. The referee includes no room code, account IDs, seat credentials, sign-in profile or deal seed. Chat includes the public names and text participants supplied. Never send secrets in chat.
- Optional `data.details.board.messages` contains the ordered [chat annotations](#chat-during-a-game) on the file's timeline. Read them with `download::Replay::messages()`. Show only entries through the current frame. Older 0.3.x readers ignore the extra board metadata and can still open and step through the original positions.
- `data.views` contains one array of personal Positions starting at revision zero. It includes the permitted final lists only on the last step. The recorded seat can be 0 or 1.
- For the person who authorized sharing with a program, `views` contains two arrays indexed by seat on the same engine-choice timeline as the in-app two-sided replay. A program's history download always stays personal. The [post-game record](#post-game-records) has a separate authorization path.

## Post-game records

A seat can be a person or a program. Both use the same filtered positions during play. Games between people always have personal replays only. A match with a program has a separate post-game record that the person can request on completion.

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

The record format is version 1, independent of the seat protocol. The reply contains the pinned `manifest`, `timer`, decimal string `seed`, original `decks`, ordered `card_ids` with one entry per copy for each seat, `commands`, final `revision`, `result` and `final_hash`. Each command includes its global `revision`, `seat`, decimal string `id`, seat-local `decision_revision`, `elapsed_ms`, the submitted `decision` and the corresponding `engine_choice`. Use `engine_choice` to replay moves. The submitted decision may contain seat-local card references. Concession and abandonment have a null engine choice. A timeout between decisions adds a terminal revision without a command.

Optional `result.messages` holds [chat annotations](#chat-during-a-game) with full decision indices and timestamps. Use `PostGameRecord::messages()` or the rebuilt replay's `messages`. Version 1 readers treat the result as extensible metadata. Older 0.3.x apps ignore the extra fields in status and result, play normally and show no chat. The strict Position, command and replay envelope shapes are unchanged.

In Rust, call `PostGameRecord::rebuild` with the matching public pack files. This checks the manifest, recipes, ordered cards and final engine hash. Use `RecordReplay::state(step)` or `frame(step, seat)` for steps 0 through `steps()`. The match result includes endings decided by the referee after the last engine choice.
