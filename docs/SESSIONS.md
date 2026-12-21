# Sessions v1

Integration contract for the session, rewind and history branches. Pending release.

* Sessions core owns `host::Meta.rewind: bool` (read it as `room.meta.rewind`), persisted at the **top level of matches.setup** beside `manifest`. Missing means false. Sessions core also supplies `RoomStatus.rewind: bool` with a false default, and `SessionSetup { manifest, timer, rewind, rewind_limit, post_game_reveal }`. The strict v2 Manifest stays unchanged. Rewind owns capability checks, move handling, practice exclusion, amended records and any practice column. Never infer permission from session membership. Both players share the accepted rewinds per game. The shared limit is 2 (default), 5, or Unlimited (explicit JSON null). Disabled games use 0. First-deal consent and subsequent offers check the same limit.
* Sessions core owns migration `20261219000000_sessions.sql`. Both `game` and `game_beta` get nullable `matches.session_id text` and `summaries.session_id text`. One shared private `session_hub.sessions` row has `id text`, `created_at timestamptz`, nullable `closed_at timestamptz`, `player0, player1 text` (verified play IDs), nullable `name0, name1 text` (public names), `score0, score1 integer` (wins). Seat order is stable across games. Both referees can read these fields. History should filter by the authenticated participant and join their own channel's summaries by session_id. Combine channels by session ID, never sum the same session score twice. Old and single games have a null link. Session IDs are opaque, never credentials.
* Use later migration timestamps for dependent history or rewind changes. No migration has been deployed.

## Setup and admission

The Play entry fixes the opponent. Play a friend opens the invitation and setup page. A registered listing under More ways to play opens the same page for that program. The directory supplies the public name. The selected referee supplies the app’s [recommended decks](SEAT_API.md#publishing-recommended-decks) for the exact manifest. A program controls access through its invitation reply. There is no opponent switch in a session.

Use `session_catalog` to find exact manifests, then `session_enter` to create or join with an authenticated account and optional chat name. The host can use `edit_session` with its seat proof and the current generation until a guest joins. Edits on the same referee keep the invite. A switch of referee before the first deal issues a replacement invite and invalidates the old lobby. The guest reviews the actual setup and chooses Accept or changes deck. Generation checks reject stale approvals.

After a result, `session_read` on main returns presence, score, the latest 20 games and up to 40 chat messages. A matching content version omits unchanged lists. `session_act` supports offer, accept, cancel, message, stay and leave. Contact the proposed referee during acceptance. Only that writer stores the proposed decks. It consumes the exact offer and commits a new match atomically. A player uses `session_claim` with their old seat proof and verified account to move to that game. The directory only stores key digests. A unique account claim covers both channels. A registered program may serve multiple people.

Human offers last up to 90 seconds. Program invitations can wait until the ten-minute break expires. The directory bounds a break at one hour. The last game retains its result and replay on its own referee. A disconnect does not free a seat. An explicit leave after a game closes the session. A guest may leave before the first game and reopen the original seat.

## Program invitations

For a program, `session_enter` includes `requested_program`. Both the first submission and subsequent `offer` changes can carry **`program_deck`**, either a registered deck ID or an object of the form `{"cards":[["id",2]]}`. Omit it to let the program choose. This field only specifies the program’s own deck. The human’s private list stays on the referee. A registered app publishes its own menu using `set_program_decks`. Users choose a full list from that menu, let the app choose or submit an experimental saved or pasted list.

Playing a listed app requires sharing each finished game with that app. On first use, **Agree and play** accepts the maker’s terms. Declining sends no invitation. The desktop remembers the agreement for that account, app and terms URL. There is no per-game switch. Neither seat can see hidden information during play beyond what the rules allow.

For game one the desktop sends authenticated Ready with the matching `chosen_program`. The referee rejects an unsigned human Ready. Each rematch or changed setup includes `share_record: true` on the authenticated offer. Missing or false blocks the offer and the referee checks again at acceptance. A worker must check `chosen_by` after admission. Only the matching app can request its full record after the result. Friend offers cannot include a sharing grant.

A registered worker polls `program_invites` on each supported referee. Session invitations include `session_id`, `timer`, the exact manifest, rewind settings and any requested `program_deck`. Answer the invitation code with `set_invite_status` or join with `enter` and a matching deck and settings. For a later proposal, only the registered recipient can use the invitation code with `room_preview` or `room_manifest` before a room exists. The first game still uses Ready. For later games, joining accepts the proposal and returns an already dealt seat. Read status before sending Ready. Only the registered recipient can respond. A decline is final for that offer. The player can dismiss it and propose another setup. The app displays queue positions, declines, update requirements and approved program links inline.

## Rollout

The database writer requires the sessions, rewind and `20261219040000_program_decks.sql` migrations before starting this build. Leave `TCGGYM_SESSIONS` unset until both writers support the schema and existing games drain, then enable it with `1` on both. Without durable records the feature stays off. An older peer can play an ordinary single game. A practice setup cannot silently lose rewind consent. Verify the ignored two-referee and program tests against disposable databases before rollout.

## Between games

**Edit next game** opens the session settings. **Play again** requests another game against the same app and may enter its queue. **Offer rematch** asks the other player. **Change deck** only selects a deck. The return shortcut disappears when the game finishes.

The history pairs the two leaders using the completed public board or the signed-in player’s Stats summary matched by game code and channel. Results and replay controls work without Stats. No replay is downloaded to populate these rows.

## Rewind mode

The timeline holds the previous preview while loading another frame. A proposal can only refer to a fully loaded target. Motion is suppressed for the rewind board and resumes according to the saved preference. The referee’s match log supplies the outcome, even when a program answers between polls.

Accepting a rewind continues the same game. It creates no new session game, summary or score. See [program memory and events](SEAT_API.md#after-an-approved-rewind). A new game inherits only the agreed setup. It has its own timeline, shared allowance, cooldown and mute state. The initial deal and every later offer use identical consent rules. `rewind: false` is the default. A missing limit on an enabled entry means two. Explicit `null` means unlimited. A player can propose any earlier visible position on the current branch after the opening choices. See the [seat API](SEAT_API.md#agreed-rewind-in-practice-games) for program support.

The referee uses a seat’s existing observation stream to preview the board. It coalesces repeated visible revisions. Private decision counts, the other cursor, the generator and the game seed stay on the referee. While browsing, play continues. A sent proposal holds the shared clock, both seat clocks and disconnect grace for up to 30 seconds of referee uptime. Only acceptance changes the position or uses a rewind. Ending the game or replacing a seat cancels the proposal.

Both players may have seen cards. Exact restoration reproduces the same draws and any deliberately arranged order. Shuffling only unseen cards would still leave remembered draws known and would require a knowledge model for every cartridge plus replay data for the new randomness. The current zone interpreter exposes its setup boundary. An independent rules interpreter needs an equivalent boundary and a deterministic restore test before enabling this feature.

The live index stores seat revisions, the active history length, phase, turn and the tie-break state. It stores no second copy of the board. Acceptance replays a prefix from the original deal, checks the target, restores the tie-break and issues fresh references. Replay cost grows with the length of the selected prefix. The private version 3 journal in `matches.setup` interleaves outcomes with the durable commands. Previously committed commands and receipts remain immutable. Readers verify the before and after state hashes on acceptance. Practice replay downloads and authorized program records use version 2. Ordinary records remain version 1.

The migration `20261219020000_rewind.sql` adds `rewind_enabled` and `rewound` on both summary schemas. The count is the number accepted. Practice is excluded from public results even when the count is zero. The migration and database regression tests are files only, pending application and verification.
