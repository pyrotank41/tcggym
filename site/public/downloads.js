// The desktop downloads, in one place for the site build (config.mjs),
// npm run check:release and the browser. Keep the file names the same as the
// release workflow's (.github/workflows/release.yml).
export const latestRelease = 'https://github.com/pyrotank41/tcggym/releases/latest'
export const installers = {
  // One universal download for Apple silicon and Intel.
  mac: { name: 'Mac', asset: 'TCGgym-mac-universal.zip' },
  // x64 also runs on Windows on ARM.
  windows: { name: 'Windows', asset: 'TCGgym-windows-x64-setup.exe' },
}
export const installerUrl = platform => latestRelease + '/download/' + installers[platform].asset
export const desktopOnly = 'TCGgym is a desktop app for Mac and Windows.'
export const started = 'Thanks! Your download should start. Open the file to install.'

// Returns 'mac', 'windows', 'mobile' (phones and tablets) or null for anything
// else, such as Linux, Chrome OS or an unknown browser. Reads
// navigator.userAgentData.platform where the browser offers it, else the user agent.
export function detectPlatform({ userAgentData, userAgent, maxTouchPoints } = {}) {
  const hint = typeof userAgentData?.platform === 'string' ? userAgentData.platform.trim() : ''
  if (userAgentData?.mobile === true || /^(?:android|ios|ipados)$/i.test(hint)) return 'mobile'
  if (/^macos$/i.test(hint)) return 'mac'
  if (/^windows$/i.test(hint)) return 'windows'
  if (hint && !/^unknown$/i.test(hint)) return null
  const agent = typeof userAgent === 'string' ? userAgent : ''
  if (/iPhone|iPad|iPod|Android|Mobi/i.test(agent)) return 'mobile'
  if (/Windows NT|Win64|Win32/i.test(agent)) return 'windows'
  // iPads ask for the desktop site and say "Macintosh"; they have a touch screen.
  if (/Macintosh|Mac OS X/i.test(agent)) return maxTouchPoints > 1 ? 'mobile' : 'mac'
  return null
}

// The pages link every Download button to /download/. On a Mac or Windows PC
// this turns them into direct downloads and puts that card first on /download/.
export function upgradeDownloads(page, browser) {
  const platform = detectPlatform(browser)
  const note = page.querySelector('[data-download-note]')
  if (platform === 'mobile' && note) note.textContent = desktopOnly
  if (platform !== 'mac' && platform !== 'windows') return platform
  for (const link of page.querySelectorAll('[data-download]')) {
    link.href = installerUrl(platform)
    link.querySelector('[data-download-for]').textContent = ' for ' + installers[platform].name
    link.classList.add('direct')
    if (note) link.addEventListener('click', () => { note.textContent = started })
  }
  const card = page.querySelector('[data-platform="' + platform + '"]')
  if (card) {
    card.parentElement.prepend(card)
    card.classList.add('match')
    card.querySelector('[data-match]')?.removeAttribute('hidden')
  }
  return platform
}

if (typeof document === 'object' && typeof navigator === 'object') upgradeDownloads(document, navigator)
