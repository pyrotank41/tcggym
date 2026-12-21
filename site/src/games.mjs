import catalog from '../../packages/games.json' with { type: 'json' }
import { leaderGame, rulesRepo, rulingIssues, showGameNames, source } from '../config.mjs'
import { icon } from './icons.mjs'

export const games = catalog.map(game => showGameNames ? game : {
  ...game, title: game.id === 'onepiece-ruleset' ? 'Unofficial leader battles' : 'Two-player rummy',
})

const escape = text => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
export const gameTitles = escape(JSON.stringify(Object.fromEntries(games.map(({game, title}) => [game, title])))).replaceAll('"', '&quot;')
export const installGame = 'Open <strong>Home → Add a game</strong> in the desktop app and choose the game you want to install.'
export const openEngine = `The <a href="${source}">rules engine is open</a>, and more games can be added.`

export const gamesPage = `
  <h1>Games</h1>
  <p class="lead">Browse the games you can play in TCGgym.</p>
  <p>${installGame}</p>
  <p><a class="button" href="/download/">Download TCGgym</a></p>
  <div class="game-list">
    ${games.map(game => `<section class="panel">
      <h2 class="game-title">${['anchor', 'cards'].includes(game.icon) ? icon(game.icon) : ''}${escape(game.title)}</h2>
      <p>Published by ${escape(game.publisher)}</p>
      <p>${game.builtin ? 'Built in' : 'Install from Home'}${game.verified ? ' · ✓ Verified by TCGgym' : ''}</p>
      ${game.unofficial ? '<p>This game uses unofficial rules. TCGgym is independent of the original publisher.</p>' : ''}
      ${game.id === 'onepiece-ruleset' ? '<p>Choose Standard, Upcoming, Previous or Extra Regulation. Standard follows the current ban list and block rotation.</p>' : ''}
      ${game.id === 'gin-rummy' ? '<p>Play the computer or pass-and-play with a friend.</p>' : ''}
      ${game.id === 'onepiece-ruleset' && rulesRepo ? `<div class="links"><a href="${rulesRepo}">View the ${leaderGame} rules on GitHub</a> · <a href="${rulingIssues}">Report a rules issue</a></div>` : ''}
    </section>`).join('\n    ')}
  </div>
  <p>${openEngine}</p>`

export const gamesSection = `<section class="wrap split games" id="games">
    <div>
      <h2>Games</h2>
      <p>${games.filter(game => game.builtin).map(game => escape(game.title)).join(', ')} comes with TCGgym.</p>
      <p>${installGame}</p>
      <div class="links"><a href="/games/">Browse games</a></div>
    </div>
  </section>`
