# How TCGgym, games and apps work together

TCGgym is the platform, like a console. Each game is a cartridge. No game gets special access to TCGgym features.

## What belongs to a game

The game supplies its rules, cards, formats, artwork and table layout. You see its name and content on its tile, inside the game and in its Game settings. You can also [load a game separately from a folder](QUICKSTART_NEW_GAME.md).

Game makers declare which features their game supports and are responsible for compatibility. For example, a two-player game opts into rooms with `"online_rooms": true` in `manifest.json`. The same [safety checks](GAME_AUTHORS.md#online-rooms) apply to every game. The referee must have the matching release and format before anyone can join. An [older pack’s declaration](GAMES.md#legacy-room-declarations) can be recorded separately so the signed files stay intact.

## Where to change a setting

- **Home → Settings** applies across the app. Change your theme, account, app updates, chat, chat name, advanced options or the pace of program moves here.
- **Game settings** is a tab inside each game. It shows the options that game uses, such as card faces, prints, pictures, card lists, table layout, turn phases, animations and beta formats. Switching games keeps each game’s preferences separate. The pages are General, Rules & formats, Card look, Board and Card pictures. Pages appear when the game has options for them.
- **Release notes** open the rules, beta or card list release in the browser. The desktop verifies the signed feed and extracts the tag from the release asset URL in the pinned repository. Descriptions supply text only.

## What every game can use

- [Online rooms](ONLINE_PLAY.md) let players meet and chat in the game log. The referee checks each move.
- [Replays and records](GAME_STORAGE.md) let players review a game. A replay shows what the selected seat could see at each step.
- **Statistics** come from online rooms. The public statistics service is designed to report results per game and per player without publishing account identities. [Community statistics](../README.md#open-data) are not public yet. Only eligible games between people who both share results count. Your personal statistics stay private.
- **Player connections** let a separate app or a private tournament connect players through the [seat API](SEAT_API.md).
- **Beta channels** let games offer test formats. Beta rooms and records stay separate from standard rooms and records. Game settings shows the signed beta feed’s `notes` as the channel description. Game makers should describe the test formats in one line of up to 160 characters. Offline, TCGgym uses the latest applicable signed notes on this computer or a neutral explanation if none are available.
- **Report a problem** in Settings or the match menu opens a GitHub draft. Review the app version, operating system, game, pack version and format, then describe what happened. Nothing is submitted until you choose to file the issue.

## A seat is a seat

An app is a separate product. When it plays, the referee gives it the same view and legal moves as a person in that seat. The app decides who can use it, manages its own waitlist and limits, and chooses which games, formats, card lists and channels it supports.

For a version mismatch, the app must decline with `update_required` and identify the part to update when known (`app`, `card_list` or `rules`). TCGgym offers the update. Play cannot continue on mismatched versions.

## What stays private

During play, the referee never sends either seat hidden information beyond what the rules let that seat see. This applies to people and apps alike. A final reveal, if the game and room allow it, leaves earlier replay steps unchanged.

**Friend rooms are never shared with apps.** In a game against an app, only the app that played can request the complete record, and only after the game ends. Before your first invitation, TCGgym asks you to agree to the maker’s terms. It asks again if the terms link changes. For a manual connection by code, you choose whether to share the finished record for each game. See [what is stored and shared](GAME_STORAGE.md#games-against-a-program).
