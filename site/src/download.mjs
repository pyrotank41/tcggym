import { onlineStatus, rummyGame, bugReport } from '../config.mjs'
import { icon } from './icons.mjs'
import { installGame } from './games.mjs'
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
      <ol class="steps">
        <li>Open the downloaded file.</li>
        <li>Drag <strong>TCGgym</strong> onto the <strong>Applications</strong> folder.</li>
        <li>Open TCGgym from Applications.</li>
      </ol>
      ${release.mac.signedAndNotarized ? '<p class="fine">Signed and notarized for macOS.</p>' : ''}
      ${installer('mac', 'Mac', release.mac)}
    </section>
    <section class="panel" data-platform="windows">
      <h2>Windows x64 ${match}</h2>
      <p>The Windows installer is still in testing. It’s unsigned, so Windows may show an unknown publisher warning. <a href="${bugReport}">Report a problem</a> if something breaks.</p>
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
  <p>${rummyGame} comes with TCGgym. ${installGame} <a href="/games/">Browse games</a>.</p>`
