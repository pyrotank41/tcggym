# TCGgym

**A free, open-source practice table for trading card games.**

Test your deck before locals. Build a list, play it by the rules and step back through the turns that decided the game.

Read [how TCGgym, games and apps work together](docs/PLATFORM.md) to see what each game controls and what stays private.

Created by [Karan Kochar](https://karankochar.dev). Published by Solicia LLC.

> **Unofficial.** Not affiliated with, endorsed or sponsored by Bandai or the One Piece rights holders. One Piece Card Game is a trademark of its respective owners. TCGgym is not affiliated with, endorsed or sponsored by them.

## Get TCGgym

**Version 0.3.11 · December 2026**

Download the [latest release for Mac or Windows](https://github.com/pyrotank41/tcggym/releases/latest) from GitHub. It's free, with no ads, no paid version and nothing to unlock. We don't sell data.

- **Mac:** one download for Apple silicon and Intel, signed and notarized for macOS. Open the `.dmg`, drag TCGgym onto the Applications folder, then open it from there.
- **Windows x64:** the Windows version is new and still being tested. It isn't signed yet, so Windows SmartScreen may warn you the first time. Choose **More info**, then **Run anyway**. Please [report anything that breaks](https://github.com/pyrotank41/tcggym/issues).

TCGgym updates itself. To turn that off, or to check yourself, open **Settings → App updates**. Update checks don't send your games. Check [tcggym.org](https://tcggym.org/) for news.

## What you can do

- Play Gin Rummy offline right away; install One Piece once while online, then play it offline too. Offline games stay on your computer and need no account.
- Import a deck list from OPTCG Sim or a deck site (one card per line, like `4xOP01-016`), make a copy and try a few swaps. Your original stays as it was. **Copy deck** puts a list back on the clipboard in the same format.
- **Decks** keeps your lists and the ones that come with a game together. Click any deck to see all of it on one screen, then choose **Edit**, or **Edit a copy** for a deck that came with the game.
- Play against the built-in program or pass the computer to a friend.
- Check legal plays as you go. During play, each player sees only the cards their seat is allowed to see.
- Save a match, resume an interrupted game or step through a replay from your seat. Stop before an attack and see what you were holding.
- Sign in to play people online and to add One Piece card pictures.

## Games

### One Piece Card Game

Install the full rules from the signed One Piece release inside the app. After installation, play offline and pick a format from the Format menu:

- **Standard Regulation** with the current ban list and block rotation
- **Upcoming** rotation, to try a change before it starts
- **Previous ban list**, for an earlier event
- **Extra Regulation**, with all blocks and the same bans

The deck screen shows where each deck is legal. A game and its replay keep the rules version and format they started with. Rule and ban-list updates arrive inside the app, without a new app version.

The [One Piece rules](https://github.com/pyrotank41/tcggym-onepiece) are unofficial. We wrote them in our own words and checked them against the official comprehensive rules, version 1.2.1.

### Gin Rummy

The classic, with a standard 52-card deck. Play the computer or pass-and-play with a friend. The first player to 100 points wins. See the [Gin Rummy rules](packs/gin-rummy/RULES.md).

## One Piece cards

The full One Piece card list installs and updates by itself when you're online. No sign-in is needed. It comes from the [One Piece card list repository](https://github.com/pyrotank41/tcggym-onepiece-cards), as signed releases. A new installation appears on Home once both the rules and a compatible card list have been verified. You can then import or build a deck. A first launch without internet offers Gin Rummy; previously installed games stay available offline.

Card pictures are a separate free download (about 400 MB) for signed-in players. Open **One Piece → Game settings → Card pictures → Add a source**, then choose **Add pictures** under TCGgym. The first time, you'll confirm that TCGgym is unofficial and that the card pictures are for your personal practice only. There's a daily download limit. Installed pictures keep working offline and after you sign out.

**Card pictures** also accepts a .tcgart link, a file or a folder. Drag sources by their handles or use the up and down arrow keys. The first source with a picture for a card wins. **Open folder** shows the local copies. Removing a source leaves your originals and other sources alone. See [How to make your own pictures](docs/CARD_PICTURES.md) for filenames, image limits and package sharing.

In **Game settings → Rules & formats**, choose **Release notes** beside a rules or card list version to open that release in your browser. The link appears when the game supplies a verified release for its pinned repository.

Card text and pictures are never in this repository or on the website. See [One Piece cards](docs/CARD_DOWNLOAD.md) for details.

## Online play

Every game can use TCGgym’s features, including online rooms, chat, replays, records, apps and beta channels. Each game declares the capabilities it supports. Its maker is responsible for compatibility. To enable rooms, a two-player game sets `"online_rooms": true` in [its manifest](docs/GAME_AUTHORS.md#online-rooms). The referee must have the same release and format.

For [online play](docs/ONLINE_PLAY.md), sign in, open a private room with a friend and download your replays. At busy times there may be a short queue, and the app keeps trying for you.

Sign in with Discord for now. Email sign-in will come back later. There are no passwords. Online play is for players 13 and older, or older where local law requires. See [what we store and share](docs/GAME_STORAGE.md).

## Preview cards (beta)

Turn on **Beta rules (test formats)** in **One Piece → Game settings → Rules & formats** to try cards Bandai has officially revealed but not yet released. Once the download finishes, you can choose the beta formats without restarting TCGgym. If a match or room is open, the change waits until you finish. Preview cards are playable only in the **Preview** format, never in Standard or Extra Regulation. Their text and rules support may change. Each preview card has a link to report a card that plays wrong. Turn the setting off to return new games to the latest official rules.

## Coming next

Hosting your own games on a local network or your own server.

## Open data

**Coming soon.** Once enough people play, community statistics will be free to read without signing in, and we'll publish anonymous game summaries under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). Each chart figure needs at least 50 games from 10 different players. We won't publish names, emails, account IDs, moves or replays.

Only online games between two people who both share results will count. **Sharing starts on.** A game summary includes both deck lists, even from a private room, so someone may recognize an unusual list. To keep yours out, switch off **Include my games in community stats** at sign-up or in Settings. If you switch it off later or delete your account, your games leave the public data at the next update. We can't recall copies already downloaded.

## Build from source

Install Git, stable Rust with Cargo (2024 edition), Node.js 22.x (22.12 or later) with npm and the [Tauri 2 prerequisites for your system](https://v2.tauri.app/start/prerequisites/). The first build needs an internet connection to fetch dependencies. Desktop builds do not fetch or embed One Piece rules and need no game-related environment variables. Rust tests use a separate fixture dependency. See [game builds](docs/GAMES.md).

```sh
git clone https://github.com/pyrotank41/tcggym.git
cd tcggym
npm ci
npm run dev
```

This builds and opens the desktop app in development mode. Pick a game on Home, choose your decks and start a match. You don't need a server or account for local play. Local development builds are unsigned.

To check your build, run these commands from the repository root.

```sh
cargo test --locked -j 2
npm run typecheck
npm test
npm run build:ui
```

The database integration tests run separately. See [Online play](docs/ONLINE_PLAY.md) to try a local room with a temporary database. Developers can also explore the [online server](crates/tcggym-server/) and [account code](crates/tcggym-accounts/).

- [Find your way around the app](docs/APP_SHELL.md)
- [Make a new game](docs/QUICKSTART_NEW_GAME.md) or look up the [pack format](docs/FORMAT_V0.md)
- [Connect a program](docs/PROGRAM_EXAMPLE.md)

## License

The desktop app, rules engine and online server are open source under the [GNU Affero General Public License, version 3 or later](LICENSE) (`AGPL-3.0-or-later`). See [Sources and third-party notices](PROVENANCE.md) for the rules references, fonts and libraries.

## Report a problem

- For app bugs, choose **Report a problem** in Settings or the Match menu. Review the draft before posting on [GitHub](https://github.com/pyrotank41/tcggym/issues). Reports are public.
- **One Piece rulings:** [open an issue on the One Piece rules](https://github.com/pyrotank41/tcggym-onepiece/issues), with the cards involved, whose turn it was and what happened.

Please include the app and game versions, what you did and what happened. Issues are public, so leave out personal details, private deck lists, saves and replays.

## Contributing

You can read, build, change and share TCGgym under the AGPL. We aren't accepting outside code yet. Before the first outside contribution, we'll publish a short contributor agreement that lets us license contributions under the AGPL and, if needed, other terms. See [Contributing](CONTRIBUTING.md).

## Contact

For questions or private reports, write to [hello@tcggym.org](mailto:hello@tcggym.org). For legal or privacy questions, write to [contact@tcggym.org](mailto:contact@tcggym.org).
