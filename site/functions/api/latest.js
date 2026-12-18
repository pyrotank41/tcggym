// GET /api/latest: the current public desktop release, read live from GitHub.
// GitHub's "latest" release never includes drafts or pre-releases, so a new
// version appears here only once it is published.
//
// Two sources are asked at the same time, because each is sometimes refused
// from Cloudflare's shared outgoing addresses:
// - the GitHub API (version, publish date, asset names), limited to 60 calls
//   an hour per address without a token, so some addresses are always over it;
// - the signed updater manifest of the latest release (version only), a plain
//   download with its own, looser limit, which redirects to GitHub's file host.
// The API's answer wins when it arrives. Every good answer is also kept for a
// week as a "last known good" copy at this edge, in this isolate's memory and in
// the edge cache, and is served when both sources fail. An edge that has never
// had a good answer tries both sources once more, then replies 503.
const repo = 'pyrotank41/tcggym'
const maxAge = 300
// After a failed refresh the last known good answer is reused for a minute, so
// GitHub is asked again soon but not on every visit.
const staleAge = 60
const keepAge = 7 * 24 * 3600
const timeout = 5000
const api = `https://api.github.com/repos/${repo}/releases/latest`
const manifest = `https://github.com/${repo}/releases/latest/download/latest.json`
const versionPattern = /^\d+\.\d+\.\d+$/
const headers = {
  'content-type': 'application/json; charset=utf-8',
  'x-content-type-options': 'nosniff',
  'content-security-policy': "default-src 'none'; frame-ancestors 'none'",
  'referrer-policy': 'strict-origin-when-cross-origin',
  'strict-transport-security': 'max-age=31536000',
}
const userAgent = 'tcggym.org-site'
const apiHeaders = { 'user-agent': userAgent, accept: 'application/vnd.github+json', 'x-github-api-version': '2022-11-28' }
// The last good answer seen by this isolate; the edge cache copy outlives it.
const isolateMemory = {}

function reply(status, body, cache) {
  return new Response(JSON.stringify(body), { status, headers: { ...headers, 'cache-control': cache } })
}

async function fromApi(request) {
  const response = await request(api, { headers: apiHeaders, redirect: 'follow', signal: AbortSignal.timeout(timeout) })
  if (!response.ok) throw new Error('GitHub API ' + response.status + ' (remaining ' + response.headers.get('x-ratelimit-remaining') + ')')
  const release = await response.json()
  if (release.draft || release.prerelease) throw new Error('GitHub API: not a published release')
  const version = String(release.tag_name ?? '').replace(/^v/, '')
  if (!versionPattern.test(version)) throw new Error('GitHub API: unexpected version')
  return {
    version,
    publishedAt: typeof release.published_at === 'string' ? release.published_at : null,
    assets: (release.assets ?? []).map(asset => asset?.name).filter(name => typeof name === 'string'),
  }
}

async function fromManifest(request) {
  // github.com answers 302 to the file host; the redirect must be followed.
  const response = await request(manifest, { headers: { 'user-agent': userAgent }, redirect: 'follow', signal: AbortSignal.timeout(timeout) })
  if (!response.ok) throw new Error('Manifest ' + response.status)
  const { version } = await response.json()
  if (typeof version !== 'string' || !versionPattern.test(version)) throw new Error('Manifest: unexpected version')
  return { version, publishedAt: null, assets: null }
}

function valid(release) {
  return typeof release?.version === 'string' && versionPattern.test(release.version)
}

// Both sources at once. The manifest names only the version; if the last known
// good answer is for the same version, its date and asset names are kept.
async function latest(request, known) {
  const [fullAnswer, versionOnly] = await Promise.allSettled([fromApi(request), fromManifest(request)])
  if (fullAnswer.status === 'fulfilled') return fullAnswer.value
  console.warn('/api/latest:', fullAnswer.reason?.message ?? fullAnswer.reason)
  if (versionOnly.status === 'fulfilled') {
    const { version } = versionOnly.value
    return known?.version === version ? { version, publishedAt: known.publishedAt, assets: known.assets } : versionOnly.value
  }
  console.warn('/api/latest:', versionOnly.reason?.message ?? versionOnly.reason)
  return null
}

async function readKept(cache, key, memory) {
  if (valid(memory.release)) return memory.release
  try {
    const kept = await (await cache?.match(key))?.json()
    if (valid(kept)) return (memory.release = kept)
  } catch {}
  return null
}

// Tests pass their own fetch, cache and memory. Only onRequest is exported for Pages.
export async function onRequest(context, fetcher = fetch, cache = globalThis.caches?.default, memory = isolateMemory) {
  const { request } = context
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return new Response(null, { status: 405, headers: { ...headers, allow: 'GET, HEAD' } })
  }
  // One cache entry per edge location, whatever the query string.
  const key = new Request(new URL('/api/latest', request.url).href)
  const keptKey = new Request(new URL('/api/latest/last-known-good', request.url).href)
  const hit = await cache?.match(key)
  if (hit) return hit

  const known = await readKept(cache, keptKey, memory)
  let fresh = await latest(fetcher, known)
  // With nothing to fall back on, try once more: GitHub's refusals depend on
  // which shared address a request leaves from, so a second try often succeeds.
  if (!fresh && !known) fresh = await latest(fetcher, known)
  const saves = []
  let response
  if (fresh) {
    memory.release = fresh
    response = reply(200, fresh, `public, max-age=${maxAge}`)
    saves.push(cache?.put(keptKey, reply(200, fresh, `public, max-age=${keepAge}`)))
  } else if (known) {
    response = reply(200, known, `public, max-age=${staleAge}`)
  } else {
    // Never stored anywhere, so the next visit asks GitHub again.
    return reply(503, { version: null }, 'no-store')
  }
  saves.push(cache?.put(key, response.clone()))
  const saved = Promise.all(saves).catch(error => console.warn('/api/latest: cache', error?.message ?? error))
  context.waitUntil ? context.waitUntil(saved) : await saved
  return response
}
