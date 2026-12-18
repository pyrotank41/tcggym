import { cardsRepo, leaderGame, onlineStatus, rulesRepo, rulingIssues, source } from '../config.mjs'
import { icon } from './icons.mjs'
import { openEngine, supported } from './games.mjs'
import { latestVersion } from './release.mjs'

// public/downloads.js swaps the download icon for the Apple or Windows logo.
function installer(platform, name, file) {
  const label = `${icon('download')} Download for ${name}`
  const url = new URL(file.url).href.replaceAll('&', '&amp;')
  return `<a class="button" href="${url}" data-installer="${platform}">${label}</a>`
}

// public/downloads.js puts the visitor's card first and shows this tag.
const match = '<span class="version" data-match hidden>Your computer</span>'

export const download = release => `
  <h1>Download TCGgym</h1>
  <p class="lead">${latestVersion('.')}<br>Free and open source.</p>
  <div class="platforms">
    <section class="panel" data-platform="mac">
      <h2>Mac ${match}</h2>
      <p>One download for Apple Silicon and Intel.</p>
      ${release.mac.signedAndNotarized ? '<p class="fine">Signed and notarized for macOS.</p>' : ''}
      ${installer('mac', 'Mac', release.mac)}
    </section>
    <section class="panel" data-platform="windows">
      <h2>Windows x64 ${match}</h2>
      <p>The Windows version is new and still being tested. <a href="${source}/issues">Report a problem</a> if something breaks.</p>
      ${installer('windows', 'Windows', release.windows)}
    </section>
  </div>
  <div class="links"><a href="${release.latest}">All downloads and release notes on GitHub ${icon('external')}</a></div>
  <h2>Play online</h2>
  <p>${onlineStatus} Sign in to the app with Discord.</p>
  <h2>What you'll need</h2>
  <ul>
    <li>A Mac with Apple Silicon or an Intel chip, or a Windows x64 PC.</li>
    <li>A screen with room for a window 1100 × 720 pixels.</li>
    <li>No account or internet connection for offline play.</li>
    <li>An internet connection and a TCGgym account for online play.</li>
  </ul>
  <p>TCGgym is a desktop app. There's no version to play in a web browser.</p>
  <h2>Updates</h2>
  <p>TCGgym checks for new versions on its own. To turn that off, or to check yourself, open <strong>Settings → App updates</strong>. Update checks don't send your games.</p>
  <h2 id="games">Games</h2>
  <p>Both games come with the app and work offline.</p>
  ${supported.map(([name, lines], i) => `<section class="panel">
    <h3>${name} <span class="version">${i === 0 ? 'Pre-installed' : 'Built in'}</span></h3>
    ${lines.map(line => `<p>${line}</p>`).join('')}
    ${i === 0 ? `<p>Pick Standard, Upcoming, Previous or Extra Regulation from the Format menu.</p>
    <p class="fine">Unofficial rules, written in our own words and checked by Karan Kochar (<a href="https://karankochar.dev">karankochar.dev</a>) against the official comprehensive rules, version 1.2.1. The app updates the rules and ban list without a new app version.${rulesRepo ? ` <a href="${rulesRepo}">View the ${leaderGame} rules on GitHub ${icon('external')}</a>` : ''}${cardsRepo ? ` <a href="${cardsRepo}">View the card list on GitHub ${icon('external')}</a>` : ''} If a ruling looks wrong, <a href="${rulingIssues}">report it on GitHub</a>.</p>` : ''}
  </section>`).join('')}
  <p>${openEngine}</p>`
