// The desktop downloads, in one place for the site build (config.mjs),
// npm run check:release and the browser. Keep the file names the same as the
// release workflow's (.github/workflows/release.yml).
export const latestRelease = 'https://github.com/pyrotank41/tcggym/releases/latest'
export const installers = {
  // One universal download for Apple silicon and Intel. The disk image shows the app next to
  // an Applications shortcut; the zip on GitHub holds only the bare app.
  mac: { name: 'Mac', asset: 'TCGgym-mac-universal.dmg', next: 'Open the file, then drag TCGgym onto the Applications folder.' },
  // x64 also runs on Windows on ARM.
  windows: { name: 'Windows', asset: 'TCGgym-windows-x64-setup.exe', next: 'Open the file to install.' },
}
export const installerUrl = platform => latestRelease + '/download/' + installers[platform].asset
export const desktopOnly = 'TCGgym is a desktop app for Mac and Windows.'
export const started = platform => 'Thanks! Your download should start. ' + installers[platform].next

// Plain one-colour logos, drawn like the site's icons (src/icons.mjs). They are
// decoration: the button text already names the computer.
export const logos = {
  mac: 'M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701',
  windows: 'M3 3h8.4v8.4H3zm9.6 0H21v8.4h-8.4zM3 12.6h8.4V21H3zm9.6 0H21V21h-8.4z',
}
export const logo = platform =>
  `<svg class="icon logo-${platform}" width="22" height="22" viewBox="-1 -1 26 26" fill="currentColor" aria-hidden="true"><path d="${logos[platform]}"/></svg>`
const showLogo = (link, platform) => {
  const icon = link.querySelector('.icon')
  if (icon && logos[platform]) icon.outerHTML = logo(platform)
}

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
// this turns them into direct downloads with that computer's logo and puts its
// card first on /download/. The Mac and Windows buttons there get their logos
// on any computer.
export function upgradeDownloads(page, browser) {
  const platform = detectPlatform(browser)
  for (const link of page.querySelectorAll('[data-installer]')) showLogo(link, link.getAttribute('data-installer'))
  const note = page.querySelector('[data-download-note]')
  if (platform === 'mobile' && note) note.textContent = desktopOnly
  if (platform !== 'mac' && platform !== 'windows') return platform
  for (const link of page.querySelectorAll('[data-download]')) {
    link.href = installerUrl(platform)
    link.querySelector('[data-download-for]').textContent = ' for ' + installers[platform].name
    link.classList.add('direct')
    showLogo(link, platform)
    if (note) link.addEventListener('click', () => { note.textContent = started(platform) })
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
