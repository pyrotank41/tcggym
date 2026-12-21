import { emailLink, source } from '../config.mjs'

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
  <p class="lead">Thank you to everyone who plays early builds, reports bugs and helps make TCGgym easier to use.</p>
  <h2>Playtesting and feedback</h2>
  <p>In early matches, playtesters showed us where they got stuck joining friends and choosing cards. Their feedback helped us simplify invitations and keep the board in view during card selection.</p>
  <h2>Get involved</h2>
  <p><a href="${source}/issues">Report a problem</a> or tell us what you found at ${emailLink}. We only list contributors who agree to be named. You can ask us to change or remove your credit at any time.</p>`
