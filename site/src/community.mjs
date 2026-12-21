import { bugReport, emailLink, source, showGameNames } from '../config.mjs'

import { icon } from './icons.mjs'
import { gameTitles } from './games.mjs'

export const community = `
  <h1>Community</h1>
  <p class="lead">Discover more ways to play. TCGgym reviews each listing. The people who run each service manage access and invitations.</p>
  <p>In TCGgym, open <strong>Play → More ways to play</strong> and choose <strong>Add to Play</strong> to save a shortcut.</p>
  <section aria-label="Reviewed listings" id="directory" data-game-titles="${gameTitles}" aria-live="polite">
    <p>Open the desktop app to browse the directory.</p>
  </section>
  <script type="module" src="/community.js"></script>
  <h2>Bring your community to TCGgym</h2>
  <p>Building a practice partner or hosting matches for your club? Start with the <a href="${source}/blob/main/docs/SEAT_API.md">Seat API guide</a> and <a href="${source}/blob/main/docs/PROGRAM_EXAMPLE.md">working example</a>.</p>
  <p><strong>Developer dashboard · Coming soon</strong></p>
  <p>For a listing review, email ${emailLink} with your project name, website and the games you support.</p>
  <div class="links"><a href="/contributors/">Contributors</a></div>`

// Only add public names after the contributor approves their credit.
export const contributors = `
  <h1>Contributors</h1>
  <p>Thank you to the people and communities who help improve TCGgym.</p>
  <article class="panel contributor">
    <div class="listing-heading">
      <img src="/finnatcg.webp" alt="" width="76" height="76">
      <div>
        <h2>FinnaTCG</h2>
        <ul class="listing-meta" aria-label="Contributions">
          <li>Playtesting</li><li>Player feedback</li><li>Community support</li>
        </ul>
      </div>
    </div>
    <p>FinnaTCG organizes ${showGameNames ? 'One Piece ' : ''}playtests and gathers feedback from players. Her work helped us simplify friend invitations, make card choices clearer and keep the board visible while players resolve effects.</p>
    <a href="https://finnatcg.com/">Visit FinnaTCG ${icon('external')}</a>
  </article>
  <h2>Get involved</h2>
  <p><a href="${bugReport}">Report a problem</a> or tell us what you found at ${emailLink}. We only list contributors who agree to be named. You can ask us to change or remove your credit at any time.</p>`
