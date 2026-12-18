import { leaderCards, leaderGameFull, rummyGame, source } from '../config.mjs'

// Plain text only. Game names say what TCGgym supports and are never TCGgym branding.
export const supported = [
  [leaderGameFull, [
    'The full rules are built in. Play Standard with the current ban list and block rotation, try the upcoming rotation or play Extra Regulation.',
    `${leaderCards[0].toUpperCase() + leaderCards.slice(1)} installs and updates by itself when you're online, with no sign-in. Sign in to add the card pictures for free (about 400 MB). Before the card list arrives, you can play two practice decks of invented cards.`,
    'Unofficial. TCGgym is not affiliated with, endorsed or sponsored by Bandai or the One Piece rights holders.',
  ], true],
  [rummyGame, ['The classic. Play the computer, or pass-and-play with a friend.']],
]

export const openEngine = `The <a href="${source}">rules engine is open</a>, and more games can be added.`

export const gamesSection = `<section class="wrap split games" id="games">
    <div>
      <h2>Games</h2>
      <p>Both games come with the app and work offline. Rule updates arrive inside the app.</p>
      <p>${openEngine}</p>
    </div>
    <div class="game-list">
      ${supported.map(([name, lines, unofficial]) => `<section class="panel">
        <h3>${name}${unofficial ? ' <span class="tag">Unofficial</span>' : ''}</h3>
        ${lines.map(line => `<p>${line}</p>`).join('\n        ')}
      </section>`).join('\n      ')}
    </div>
  </section>`
