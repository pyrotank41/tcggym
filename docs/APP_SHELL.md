# The desktop app

[Build and run TCGgym](../README.md#desktop-app), then choose a game on **Home**. One Piece includes two ready-made decks of invented cards. Choose **Format** before you play. Offline games stay on your computer and need no account.

## Start a match

1. Choose **One Piece** and **Play against a program**. Leave **Built-in program** and the ready-made decks selected for your first game.
2. Choose a program level and select **Start match**. Rookie picks at random, Regular prefers plays and attacks, and Challenger also compares visible battle power.
3. To see your options, turn on **Show all legal moves list** in **One Piece → Game settings**. Some decisions belong to the defender, even during the attacker's turn. [Board settings](UI_SETTINGS.md) also let you change the background and turn the opposing cards around.

For two players at one computer, choose **Play with a friend** and **Start pass and play**. Hand the computer over when the cover appears. The next player confirms before seeing their hand, log and choices. The cover also appears when a response changes who must decide.

**Ranked** tracks a local bounty for each game against the built-in program. It uses the current format. Wins, losses and draws change the bounty according to the opponent's level. A concession counts as a loss. Casual and friend games leave the bounty alone.

## Try a deck change

Open **Decks**. Your decks come first, then the ones that came with the game; the format switch marks any deck that is not allowed. Pick a deck to see all its cards. Choose **Edit** for your own deck or **Edit a copy** for an included one, which stays as it was. In a game with a leader, choose the leader first to filter by color. Search by name, number, trait or effect. Select a card to add it or a deck thumbnail to remove one copy. Check the cost curve and legality warnings before saving.

Import and export use one quantity and card ID per line, such as `2xPEB-006` in [Pebble Duel](QUICKSTART_NEW_GAME.md). The engine checks size, copy limits, colors and format restrictions before the match. You can save a draft while you work.

## Game updates

The desktop app checks for game rules, card lists and picture updates at launch, every hour, after waking from sleep and when the connection returns. Choose **Check for updates** in **Game settings** to check manually, even with automatic checks off. Games distributed with the app use the app update check. For installed picture packs, choose **Update now** or **Later** when prompted. You can turn on **Update pictures automatically** in **Game settings → Card pictures**. Switch off automatic checks in **Settings → App updates** to stop both app and game checks. New rules apply to new games. You can finish a match or open a replay under its original rules.

## Review a turn

Choose **Browse replays** on Home to see all games, or **Replays** in a game's hub to narrow the list. Select **Watch** and step back to the decision you want to check. **Open a replay file** lets you revisit a saved recording. Keep the matching pack version for local replays. Local files can contain both decks and private game state, so keep them off public issue reports.

For a finished local match, **Review final cards** opens the last position. Stepping back hides the final cards again. [Online games](ONLINE_PLAY.md) have separate rules for the final reveal and [replay access](GAME_STORAGE.md).

## How a move reaches the board

- The [React interface](../apps/desktop/src/) renders the current seat's view and sends a choice through the [engine client](../packages/engine-client/).
- The [Tauri shell](../apps/desktop/src-tauri/) handles native dialogs, files, updates and network connections. Local sessions use [tcggym-app](../crates/tcggym-app/).
- The [Rust engine](../crates/tcggym-engine/) validates the choice, resolves automatic actions and returns the next decision. The interface asks for a fresh view after each move.
- In a room, the [referee](../crates/tcggym-server/) owns the game and clock. A [connected program](PROGRAM_EXAMPLE.md) receives the same kind of seat-limited view as a person.
