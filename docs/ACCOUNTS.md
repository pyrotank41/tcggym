# Accounts and sign-in

**Online play and the One Piece card pictures download are open to anyone who signs in** and accepts the current agreement. You can play offline, import decks, save games and open local replays without signing in.

Sign in with Discord (email sign-in when available). There's no password. Online play is for players 13 and older, or older where local law requires. Sharing starts on. You can switch off **Include my games against people in anonymous community statistics** at sign-up or in Settings. [What gets shared](GAME_STORAGE.md#statistics) explains when both deck lists can appear.

## Testing sign-in

In a desktop build configured for accounts and [One Piece cards](CARD_DOWNLOAD.md), open **Settings**. Older development builds keep account controls under **Advanced**. The first sign-in creates an account. The acceptance text in this preview is a draft.

After you accept the agreement, Settings shows “Online access enabled.” A blocked account sees “This account can't play online.” Use **Refresh account** to check again. The same account can add the [One Piece card pictures](CARD_DOWNLOAD.md) without an invitation. The card list itself needs no account. Hiding the controls leaves you signed in. Choose **Sign out** to end the session on this device.

Discord opens in your default browser and returns to the app through a temporary local listener. The desktop keeps the access token in memory and stores the refresh token in macOS Keychain or Windows Credential Manager. Signing out removes the local credential. If the network is down, the app can't confirm remote revocation.

## How the server checks access

The desktop reads `TCGGYM_SUPABASE_PROJECT_REF` and `TCGGYM_SUPABASE_PUBLISHABLE_KEY` at build time. The referee reads the same public settings at startup. Database credentials stay on the server. For a room without hosted accounts, use the [local room test](ONLINE_PLAY.md#try-a-local-room).

The [account library](../crates/tcggym-accounts/) verifies the token and checks current eligibility with the player's own session. The referee checks admission, rematches and signed-in history requests. A reconnect uses the existing seat key. Players are identified by play IDs, separate from their sign-in details. The desktop shows the signed-in player their own Discord username and email on Profile. It reads them from the sign-in answer, keeps them in memory, and never sends them to the referee or other players. Keep email addresses, tokens and room keys out of logs and issue reports.

The [migrations](../supabase/migrations/) define the account tables, access checks and policy versions. Online access and the One Piece card pictures download both mean an accepted current agreement and no block. A card pictures download link also needs the current [card notice](CARD_DOWNLOAD.md#card-notice), recorded with its version and time. Invitations now gate only program allowlists. Their rows and the 50-slot queue are kept.

## Block an account

Ban the user in the Supabase dashboard (**Authentication → Users → Ban user**) or add a row as the database owner: `insert into tcggym_private.blocked_accounts(user_id) values ('<auth user id>');`. Delete the row to lift the block. Either takes effect at the account's next admission check. Running games are not interrupted. Deleting an invitation no longer blocks online play. The desktop and database must agree on the versions a player accepted. The [email template](../supabase/templates/code.html) supplies the sign-in code.

## Check the account schema locally

From the repository root, run the tests in a temporary in-memory database. These commands install PGlite outside the checkout and use only test identities.

```sh
tmp=$(mktemp -d)
npm install --prefix "$tmp" --ignore-scripts --no-audit --no-fund @electric-sql/pglite@0.6.3
cp supabase/tests/check.mjs "$tmp/check.mjs"
node "$tmp/check.mjs" supabase/migrations/*.sql supabase/seed.sql supabase/tests/{accounts,head-to-head}.sql
```

Keep the seed and fixtures out of hosted databases. For questions about privacy, write to [contact@tcggym.org](mailto:contact@tcggym.org).
