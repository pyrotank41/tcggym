// The version is filled in the browser from /api/latest. Without it, the text still reads naturally.
export const latestVersion = end => `<span class="latest" data-latest><span>The latest version for Mac and Windows${end}</span><span>Version <span data-version></span> for Mac and Windows${end}</span></span>`

// Validate configuration offline so the site can be built alongside the installers.
export function validateRelease(release) {
  if (!release?.mac?.url || !release.windows?.url) throw new Error('Set both installer URLs')
  if ('version' in release) throw new Error('The site reads the version from GitHub; remove it from the configuration')
  const { mac, windows } = release
  if (mac.url === windows.url) throw new Error('Mac and Windows need separate installers')
  for (const file of [mac, windows]) {
    const url = new URL(file.url)
    if (url.protocol !== 'https:' || url.username || url.password || url.pathname === '/') {
      throw new Error('Use a public HTTPS installer URL')
    }
  }
  return release
}

export async function verifyRelease(release, request = fetch) {
  const { mac, windows } = validateRelease(release)
  for (const file of [mac, windows]) {
    const url = new URL(file.url)
    const response = await request(url, { method: 'HEAD', signal: AbortSignal.timeout(15000) })
    if (response.status !== 200 || response.headers.get('content-length') === '0' ||
        /text\/html/i.test(response.headers.get('content-type'))) {
      throw new Error('Installer unavailable: ' + url.pathname)
    }
  }
  return release
}
