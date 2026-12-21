# Online game storage

**Coming with online play.** Offline games stay on your computer. We'll record online games, including games in private rooms, so the referee can recover a match and give you a replay. A private room controls who can join.

## What you can see

During a game, each player sees only what their seat can see. In a game between people, the final position can show both players’ original deck lists, hands, remaining decks in draw order and remaining Life in order if the game has those zones. Check the room setting before you play. An organizer can turn off this reveal. It doesn't change what appears in earlier replay frames.

You'll have **30 days** after the game to watch or download a replay. You can open a downloaded copy later. After 30 days we'll delete the full record unless there's an open report. If the deadline passes during a report, we'll delete the record when the report closes.

When you send [chat](SEAT_API.md#chat-during-a-game), both seats can read it, including a program playing against you. The referee saves the text, any program action, sender seat, optional public chat name, registered program ID when applicable, time, turn and log position with the game for reports and replays. Messages follow the full record's retention rules. They stay out of statistics and the game's decisions and hash. Mute and the Chat setting only change what you see.

A short summary stays for your personal statistics until you delete your account. It includes the decks, public deck identities, result, ending, turn count, duration, timer, game version, format and date. Only you can see your personal stats in the app. Switching off community sharing leaves them available.

## Finding a past game

Sign in, open a game and choose **Stats → Opponents**. Pick a player or app to see your record, then open a session to watch or download a game. **Back to Stats** returns you to that session. After a replay expires, its result stays in your history.

Your record includes beta and practice games. We mark a game as practice whenever the room allows rewinds, even if nobody requests one. Neither beta nor practice games count toward community statistics. Win rate counts draws as games played and leaves out games with no result.

You can check the exact deck you played. Under **Their decks**, games are grouped by the identifying card the game showed to both players. Your opponent’s private list stays hidden. Older games without a saved session appear individually. If the public name is missing, the entry says **Player** or **App**.

## Statistics

**Sharing starts on.** Switch off **Include my games in community stats** at sign-up or in Settings to keep your games out of the public data. We don't sell data.

- Only online games between two people with sharing on for both accounts throughout the game and at publication qualify. Turning sharing back on includes only games that start after that change. Games with a program never count.
- Public summaries include **both deck lists**, even for a private room. Someone may recognize an unusual list from the cards and date. We won't publish names, emails, account IDs, individual moves or replays.
- Each chart figure needs at least **50 games from 10 different players** after filtering. A blank means there isn't enough data. This minimum applies to chart figures only. A single game summary can show both lists.
- Once enough people play, we'll update the [CC0 open data](../README.md#open-data) daily. If either player switches sharing off or deletes their account, the game leaves the public data at the next update. We can't recall copies already downloaded.

## Games against a program

A [desktop connection](PROGRAM_EXAMPLE.md) runs on your computer. Leaving closes the connection and removes the in-memory game record. A finished local game expires after one hour at most. The following rules cover signed-in games on the online server.

After a signed-in game against a program, the person can request the full game record. An app invited by name can always request the complete game after the result, including the seed, both decks, hidden cards, moves and chat. The desktop asks for agreement to the maker's terms before the first invitation and again if the terms URL changes. A manual connection by code still requires a separate choice at confirmation for each game. Games between people are never shared with a program.

The referee checks the finished game, replay deadline and recipient before releasing a record. A program also needs its current seat credentials. An open report can preserve the record without extending access. See the [Seat API](SEAT_API.md) for the request and response formats.

## How the referee recovers a game

The [database migrations](../supabase/migrations/) separate accounts and the private `game` schema. The referee stores the deal seed, original decks, version information, participants, seat key hashes, room settings and clock state. The reserved seat type determines `has_program_seat`. The referee commits each accepted command and its receipt together before replying.

After a restart, the referee replays the commands against the same engine and pack versions and checks the result. Active clocks checkpoint once a second, so a crash can lose time since the last checkpoint. Finished games are reconstructed on demand. A history entry can remain after its replay expires.

Use the [disposable database test](ONLINE_PLAY.md#try-a-local-room) to exercise recovery. Test databases and this source checkout don't run a public statistics service. The release service needs scheduled replay cleanup and a daily publication job that checks both current sharing preferences.
