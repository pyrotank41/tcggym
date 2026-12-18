import { clocks } from '../public/clocks.js'
import { games, hero, leaderRules, rummyGame, positioning, source, onlineStatus, statsStatus } from '../config.mjs'
import { icon } from './icons.mjs'
import { gamesSection } from './games.mjs'
import { latestVersion } from './release.mjs'

// Without JavaScript every Download button opens /download/. public/downloads.js
// links it straight to the Mac or Windows file when it recognizes the computer.
export const getApp = `<a class="button" href="/download/" data-download>${icon('download')}<span data-download-label>Download<span data-download-for></span></span>${icon('arrow')}</a>`
const screenshot = `${rummyGame} in TCGgym. Three kings, two runs and two unmatched cards are grouped below the stock and discard piles.`
const tools = [
  [`Build and tweak decks`, `Import a list, make a copy and swap a few cards. Your original stays as it was for the rematch.`],
  [`Play offline, no account`, `Practice on your own computer. Offline games aren't sent to us.`],
  [`Go back to any turn`, `Step through a replay from your own seat. Stop just before the attack you're unsure of and look at what you were holding.`],
  [`Play people online`, `${onlineStatus} Play in the lobby or open a private room with a friend.`],
  [`Pick the clock`, `Choose the timer before the match: Off, Store (${clocks.store}), Championship (${clocks.championship}) or Custom. Off is good for talking through each turn or recording a video.`],
  [`Fair play built in`, `Quitting counts as a loss. Stalling loses on the clock. You can block or report a player, and the people who make TCGgym read every report.`],
  [`Free statistics`, `Each figure needs at least 50 games from 10 different players. Anyone can read the results without signing in.`],
]

function preview(leaders) {
  return `<figure class="panel preview chart" role="img" aria-label="Sample chart from made-up games. Leader popularity (sample). ${leaders.map(({label,value}) => label + ' ' + value + '%').join(', ')}">
    <figcaption><span class="sample">SAMPLE · made-up games</span><h3>Leader popularity (sample)</h3></figcaption>
    <div class="bars">${leaders.map(({label,value}) => `
      <div class="bar"><div>${label}<b>${value}%</b></div><meter min="0" max="100" value="${value}"></meter></div>`).join('')}
    </div>
  </figure>`
}

export function home(report) {
  return `<section class="hero">
    <div class="wrap">
      <p class="positioning">${positioning}</p>
      <h1>${hero.title}</h1>
      <p class="subline">${hero.text}</p>
      <div class="actions">
        ${getApp}
        <a href="${source}">${icon('code')} View the code</a>
      </div>
      <p class="download-note" data-download-note aria-live="polite"></p>
      <p class="more-downloads"><a href="/download/">Other downloads and release notes</a></p>
      <p class="release"><strong>${latestVersion('')}</strong><br>${onlineStatus}<br>${statsStatus}</p>
      <figure class="product">
        <a href="/game-table.png" aria-label="View full size. ${screenshot}">
          <img src="/game-table.png" alt="${screenshot}" fetchpriority="high" width="1600" height="1000">
        </a>
        <figcaption>${rummyGame} in TCGgym. Choose a discard or knock to end the hand.</figcaption>
      </figure>
    </div>
  </section>
  <section class="split wrap">
    <div>
      <h2>A practice table you can run at home</h2>
      <p>TCGgym is a free simulator for practicing trading card games on your computer. It plays by the rules, so you can focus on your decisions. Build a deck, try a change, play it out and go back to the turn you're still thinking about.</p>
      <p>TCGgym comes with ${games}. The ${leaderRules} are unofficial. We wrote them in our own words, checked them against the official rules and included the current ban list. Rule updates arrive inside the app. You don't need a new app version.</p>
    </div>
    <div class="features">
      <h2>What you can do</h2>
      ${tools.map(([title,text],i) => `<details ${i === 0 ? 'open' : ''}>
        <summary><span>${title}</span></summary><p>${text}</p>
      </details>`).join('')}
    </div>
  </section>
  ${gamesSection}
  <section class="wrap split promises">
    <div>
      <h2>Our promises</h2>
      <p>These are true today, and they're how we build TCGgym.</p>
      <div class="links"><a href="/privacy-summary/">Read the plain-words privacy summary</a> · <a href="/about/">Who makes TCGgym</a></div>
    </div>
    <ol>
      <li><strong>Free, with nothing to unlock. No ads.</strong> There's no paid version. Donations are voluntary and don't unlock anything. Everyone gets the same app and the same statistics.</li>
      <li><strong>Code anyone can read.</strong> The app and the online server are open source under the GNU AGPL, version 3 or later. You can check how they work, change them and share them.</li>
      <li><strong>Offline needs no account.</strong> Offline games stay on your computer. The app checks for updates on its own, and you can turn that off in Settings.</li>
      <li><strong>Hidden cards stay hidden.</strong> During a game, each player sees only what their seat is allowed to see. Your replays show your own view.</li>
      <li><strong>We don't sell data.</strong> The public data is free for everyone.</li>
      <li><strong>No names in public data.</strong> Names, emails, account IDs, moves and replays are never published.</li>
      <li><strong>Sharing is your switch.</strong> Community sharing is on by default. In the app, you can switch it off when you sign up or any time in Settings.</li>
      <li><strong>We tell you what's ready.</strong> We mark features that aren't available yet.</li>
    </ol>
  </section>
  <section class="wrap split teaser">
    <div>
      <h2>What's everyone playing?</h2>
      <p>Community statistics show which leaders people play, how each matchup goes and how long games take. Each figure appears once it covers at least 50 games from 10 different players.</p>
      <p>Until then, try the dashboard with made-up games.</p>
      <div class="links"><a href="/statistics/">Try the sample dashboard</a> · <a href="/open-data/">About the open data</a></div>
    </div>
    ${report && report.leaders.every(row => row.value !== null) ? preview(report.leaders) : ''}
  </section>
  <section class="wrap split open">
    <div>
      <h2>Open all the way down</h2>
      <p>The app and the online server share one repository and one license, the GNU AGPL, version 3 or later. Read the code, build it yourself, change it and share your version. Because the code is public, the offline app doesn't depend on us. Online rooms use our server.</p>
      <div class="links"><a href="${source}">View the code on GitHub</a> · <a href="${source}/issues">Report a problem</a></div>
    </div>
    <div class="terminal">
      <div><span>${icon('code')} AGPL-3.0-or-later</span><button id="copy" hidden aria-live="polite">Copy commands</button></div>
      <pre tabindex="0"><code>git clone ${source}
cd tcggym
npm ci
./scripts/build-app.sh</code></pre>
      <a href="${source}/fork">Fork on GitHub ${icon('external')}</a>
    </div>
  </section>
  <section class="closing">
    <div class="wrap">
      <h2>Ready when you are</h2>
      <p>TCGgym is free for Mac and Windows. Download the app and play offline right away.</p>
      <div class="actions">${getApp}<a href="/faq/">Read the FAQ</a></div>
    </div>
  </section>`
}
