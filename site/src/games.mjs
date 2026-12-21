import catalog from '../../packages/games.json' with { type: 'json' }
import { leaderGameFull, rulesRepo, rulingIssues, showGameNames, source } from '../config.mjs'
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
  <p>TCGgym is independent of game publishers. Unofficial games are community projects and carry no publisher endorsement.</p>
  <div class="game-list">
    ${games.map(game => `<section class="panel">
      <div class="listing-heading">
        ${['anchor', 'cards'].includes(game.icon) ? icon(game.icon) : ''}
        <div>
          <h2>${escape(game.title)}</h2>
          <div class="listing-meta">
            <span>Published by ${escape(game.publisher)}</span>
            ${game.builtin ? '<strong>Built in</strong>' : ''}
            ${game.verified ? `<details class="game-verification">
              <summary>${icon('verified')} Verified by TCGgym</summary>
              <p>TCGgym checks that the download matches the reviewed game package. Verification doesn’t imply endorsement or guarantee every ruling.</p>
            </details>` : ''}
          </div>
        </div>
      </div>
      ${game.id === 'onepiece-ruleset' ? `<p>This community simulator follows the official ${showGameNames ? leaderGameFull.toUpperCase() : 'card game'} rules.</p>` : ''}
      ${game.id === 'gin-rummy' ? '<p>Play the computer or pass-and-play with a friend.</p>' : ''}
      ${game.builtin ? '' : `<div class="game-install">
        <span>Install from <strong>Home → Add a game</strong></span>
        ${game.id === 'onepiece-ruleset' && rulesRepo ? `<a href="${rulingIssues}">Report a rules issue ${icon('external')}</a>` : ''}
      </div>`}
    </section>`).join('\n    ')}
  </div>
  <p><a class="button" href="/download/">Download TCGgym</a></p>
  ${rulesRepo ? `<details class="game-formats">
    <summary>One Piece formats and rules</summary>
    <p>Standard follows the current ban list and block rotation. Extra Regulation allows older cards. The rules repository also lists Previous and Upcoming versions of Standard.</p>
    <p><a href="${rulesRepo}">View the One Piece rules on GitHub</a></p>
  </details>` : ""}
  <p>${openEngine}</p>`

export const gamesSection = `<section class="wrap split games" id="games">
    <div>
      <h2>Games</h2>
      <p>${games.filter(game => game.builtin).map(game => escape(game.title)).join(', ')} comes with TCGgym.</p>
      <p>${installGame}</p>
      <div class="links"><a href="/games/">Browse games</a></div>
    </div>
  </section>`
