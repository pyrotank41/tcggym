// GET /api/latest: the current public desktop release, read live from GitHub.
// GitHub's "latest" release never includes drafts or pre-releases, so a new
// version appears here only once it is published.
const repo = 'pyrotank41/tcggym'
const maxAge = 300
const api = `https://api.github.com/repos/${repo}/releases/latest`
// Backup when the GitHub API refuses (for example its hourly limit): the signed
// updater manifest of the same latest release names the version.
const manifest = `https://github.com/${repo}/releases/latest/download/latest.json`
const versionPattern = /^\d+\.\d+\.\d+$/
const headers = {
  'content-type': 'application/json; charset=utf-8',
  'x-content-type-options': 'nosniff',
  'content-security-policy': "default-src 'none'; frame-ancestors 'none'",
  'referrer-policy': 'strict-origin-when-cross-origin',
  'strict-transport-security': 'max-age=31536000',
}
const upstream = { 'user-agent': 'tcggym.org-site', accept: 'application/vnd.github+json', 'x-github-api-version': '2022-11-28' }

function reply(status, body, cache) {
  return new Response(JSON.stringify(body), { status, headers: { ...headers, 'cache-control': cache } })
}

async function fromApi(request) {
  const response = await request(api, { headers: upstream, signal: AbortSignal.timeout(8000) })
  if (!response.ok) throw new Error('GitHub API ' + response.status)
  const release = await response.json()
  if (release.draft || release.prerelease) throw new Error('Not a published release')
  const version = String(release.tag_name ?? '').replace(/^v/, '')
  if (!versionPattern.test(version)) throw new Error('Unexpected version')
  return {
    version,
    publishedAt: typeof release.published_at === 'string' ? release.published_at : null,
    assets: (release.assets ?? []).map(asset => asset?.name).filter(name => typeof name === 'string'),
  }
}

async function fromManifest(request) {
  const response = await request(manifest, { headers: { 'user-agent': upstream['user-agent'] }, signal: AbortSignal.timeout(8000) })
  if (!response.ok) throw new Error('Manifest ' + response.status)
  const { version } = await response.json()
  if (!versionPattern.test(String(version))) throw new Error('Unexpected version')
  return { version, publishedAt: null, assets: null }
}

async function latest(request) {
  try {
    return await fromApi(request)
  } catch {
    return await fromManifest(request)
  }
}

// Tests pass their own fetch and cache. Only onRequest is exported for Pages.
export async function onRequest(context, fetcher = fetch, cache = globalThis.caches?.default) {
  const { request } = context
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return new Response(null, { status: 405, headers: { ...headers, allow: 'GET, HEAD' } })
  }
  // One cache entry per edge location, whatever the query string.
  const key = new Request(new URL('/api/latest', request.url).href)
  const hit = await cache?.match(key)
  if (hit) return hit
  let response
  try {
    response = reply(200, await latest(fetcher), `public, max-age=${maxAge}`)
  } catch {
    // Short cache so a GitHub outage does not turn into a request for every visit.
    return reply(503, { version: null }, 'public, max-age=60')
  }
  const saved = cache?.put(key, response.clone())
  if (saved) context.waitUntil ? context.waitUntil(saved) : await saved
  return response
}
