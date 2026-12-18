import assert from 'node:assert/strict'
import test from 'node:test'
import { readFileSync } from 'node:fs'
import vm from 'node:vm'
import { onRequest } from '../functions/api/latest.js'

const api = 'https://api.github.com/repos/pyrotank41/tcggym/releases/latest'
const manifest = 'https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json'
const github = {
  tag_name: 'v0.2.2', draft: false, prerelease: false, published_at: '2026-12-18T15:52:26Z',
  assets: [{ name: 'TCGgym-mac-universal.zip', size: 1 }, { name: 'TCGgym-windows-x64-setup.exe', size: 1 }, { name: 'latest.json' }],
  body: 'notes that must not be passed on',
}
const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })
const get = (path = '/api/latest', method = 'GET') => ({ request: new Request('https://tcggym.org' + path, { method }) })

function memoryCache() {
  const entries = new Map()
  return {
    entries,
    match: async request => entries.get(request.url)?.clone(),
    put: async (request, response) => { entries.set(request.url, response) },
  }
}

function upstream(routes) {
  const calls = []
  const fetcher = async (url, options) => {
    calls.push({ url, options })
    const route = routes[url]
    if (route instanceof Error) throw route
    return route ? route() : new Response('missing', { status: 404 })
  }
  return { calls, fetcher }
}

const keptUrl = 'https://tcggym.org/api/latest/last-known-good'
const full = {
  version: '0.2.2', publishedAt: '2026-12-18T15:52:26Z',
  assets: ['TCGgym-mac-universal.zip', 'TCGgym-windows-x64-setup.exe', 'latest.json'],
}
const updater = () => json({ version: '0.2.2', notes: '', platforms: {} })
const quietly = async run => {
  const warn = console.warn
  console.warn = () => {}
  try { return await run() } finally { console.warn = warn }
}
const ask = (path, fetcher, cache, memory = {}) => quietly(() => onRequest(get(path), fetcher, cache, memory))

test('the function returns the latest release version, date and asset names, cached for five minutes', async () => {
  const cache = memoryCache()
  const { calls, fetcher } = upstream({ [api]: () => json(github), [manifest]: updater })
  const response = await ask('/api/latest', fetcher, cache)
  assert.equal(response.status, 200)
  assert.equal(response.headers.get('cache-control'), 'public, max-age=300')
  assert.match(response.headers.get('content-type'), /^application\/json/)
  assert.equal(response.headers.get('x-content-type-options'), 'nosniff')
  assert.equal(response.headers.get('content-security-policy'), "default-src 'none'; frame-ancestors 'none'")
  assert.equal(response.headers.get('strict-transport-security'), 'max-age=31536000')
  assert.deepEqual(await response.json(), full)
  // Both sources are asked at once; redirects are followed.
  assert.deepEqual(calls.map(call => call.url).sort(), [api, manifest].sort())
  for (const call of calls) {
    assert.ok(call.options.headers['user-agent'])
    assert.equal(call.options.redirect, 'follow')
  }

  // A second visit, with any query string, is answered from the edge cache.
  const again = await ask('/api/latest?x=1', fetcher, cache)
  assert.equal((await again.json()).version, '0.2.2')
  assert.equal(calls.length, 2)
  // The good answer is also kept for a week as the last known good copy.
  assert.deepEqual([...cache.entries.keys()].sort(), ['https://tcggym.org/api/latest', keptUrl])
  const kept = cache.entries.get(keptUrl)
  assert.equal(kept.headers.get('cache-control'), 'public, max-age=604800')
  assert.deepEqual(await kept.clone().json(), full)
})

test('when the GitHub API refuses, the signed updater manifest of the latest release supplies the version', async () => {
  const cache = memoryCache()
  const { calls, fetcher } = upstream({ [api]: () => json({ message: 'API rate limit exceeded' }, 403), [manifest]: updater })
  const response = await ask('/api/latest', fetcher, cache)
  assert.equal(response.status, 200)
  assert.equal(response.headers.get('cache-control'), 'public, max-age=300')
  assert.deepEqual(await response.json(), { version: '0.2.2', publishedAt: null, assets: null })
  assert.deepEqual(calls.map(call => call.url).sort(), [api, manifest].sort())
  assert.deepEqual(await cache.entries.get(keptUrl).clone().json(), { version: '0.2.2', publishedAt: null, assets: null })
})

test('a manifest-only answer keeps the date and asset names of a kept copy of the same version', async () => {
  const memory = { release: full }
  const { fetcher } = upstream({ [api]: new Error('offline'), [manifest]: updater })
  assert.deepEqual(await (await ask('/api/latest', fetcher, memoryCache(), memory)).json(), full)

  const newer = upstream({ [api]: new Error('offline'), [manifest]: () => json({ version: '0.3.0' }) })
  const response = await ask('/api/latest', newer.fetcher, memoryCache(), { release: full })
  assert.deepEqual(await response.json(), { version: '0.3.0', publishedAt: null, assets: null })
})

test('a draft or pre-release from the API never appears; the published version from the manifest does', async () => {
  for (const body of [{ ...github, tag_name: 'v0.3.0', draft: true }, { ...github, tag_name: 'v0.3.0-beta.1', prerelease: true }]) {
    const { fetcher } = upstream({ [api]: () => json(body), [manifest]: updater })
    const answer = await (await ask('/api/latest', fetcher, memoryCache())).json()
    assert.equal(answer.version, '0.2.2', JSON.stringify(body))
  }
})

test('with both sources failing and no good answer ever seen, the reply is a 503 that nothing caches', async () => {
  const bad = [
    { ...github, draft: true }, { ...github, prerelease: true }, { ...github, tag_name: 'v0.3.0-beta.1' },
    { ...github, tag_name: '<b>1</b>' }, {},
  ]
  const outages = [
    ...bad.map(body => ({ [api]: () => json(body), [manifest]: new Error('offline') })),
    { [api]: () => json({ message: 'API rate limit exceeded' }, 403), [manifest]: () => new Response('Too many requests', { status: 429 }) },
    { [api]: new Error('offline'), [manifest]: () => json({ version: 'latest' }) },
    { [api]: new Error('offline'), [manifest]: () => new Response('<html>', { status: 200 }) },
  ]
  for (const routes of outages) {
    const cache = memoryCache()
    const { fetcher } = upstream(routes)
    const response = await ask('/api/latest', fetcher, cache)
    assert.equal(response.status, 503)
    assert.equal(response.headers.get('cache-control'), 'no-store')
    assert.equal(response.headers.get('x-content-type-options'), 'nosniff')
    assert.deepEqual(await response.json(), { version: null })
    assert.equal(cache.entries.size, 0)
  }
})

test('with nothing kept, one failed round is retried once before giving up', async () => {
  let apiCalls = 0
  const { calls, fetcher } = upstream({
    [api]: () => ++apiCalls === 1 ? json({ message: 'API rate limit exceeded' }, 403) : json(github),
    [manifest]: () => new Response('', { status: 429 }),
  })
  const response = await ask('/api/latest', fetcher, memoryCache())
  assert.equal(response.status, 200)
  assert.deepEqual(await response.json(), full)
  assert.equal(calls.length, 4)

  // With a kept copy there is no second round: the copy is served at once.
  const down = upstream({ [api]: new Error('offline'), [manifest]: new Error('offline') })
  assert.equal((await ask('/api/latest', down.fetcher, memoryCache(), { release: full })).status, 200)
  assert.equal(down.calls.length, 2)
})

test('with both sources failing, the last known good copy is served and rechecked after a minute', async () => {
  // A good answer earlier at this edge leaves the week-long copy.
  const cache = memoryCache()
  await ask('/api/latest', upstream({ [api]: () => json(github), [manifest]: updater }).fetcher, cache)
  cache.entries.delete('https://tcggym.org/api/latest') // five minutes later

  // GitHub refuses both; a fresh isolate (empty memory) still finds the edge copy.
  const down = upstream({ [api]: () => json({ message: 'API rate limit exceeded' }, 403), [manifest]: () => new Response('', { status: 429 }) })
  const response = await ask('/api/latest', down.fetcher, cache)
  assert.equal(response.status, 200)
  assert.equal(response.headers.get('cache-control'), 'public, max-age=60')
  assert.equal(response.headers.get('x-content-type-options'), 'nosniff')
  assert.deepEqual(await response.json(), full)
  assert.equal(cache.entries.get('https://tcggym.org/api/latest').headers.get('cache-control'), 'public, max-age=60')
  // The kept copy is not replaced by the stale reply.
  assert.equal(cache.entries.get(keptUrl).headers.get('cache-control'), 'public, max-age=604800')

  // The isolate's memory alone is enough if the edge cache lost its copy.
  const alone = await ask('/api/latest', down.fetcher, memoryCache(), { release: full })
  assert.equal(alone.status, 200)
  assert.deepEqual(await alone.json(), full)

  // When GitHub answers again, the new version replaces both copies.
  cache.entries.delete('https://tcggym.org/api/latest')
  const back = upstream({ [api]: () => json({ ...github, tag_name: 'v0.2.3' }), [manifest]: () => json({ version: '0.2.3' }) })
  const recovered = await ask('/api/latest', back.fetcher, cache)
  assert.equal((await recovered.json()).version, '0.2.3')
  assert.equal(recovered.headers.get('cache-control'), 'public, max-age=300')
  assert.equal((await cache.entries.get(keptUrl).clone().json()).version, '0.2.3')
})

test('only GET and HEAD are answered', async () => {
  const { calls, fetcher } = upstream({})
  const response = await onRequest(get('/api/latest', 'POST'), fetcher, memoryCache(), {})
  assert.equal(response.status, 405)
  assert.equal(response.headers.get('allow'), 'GET, HEAD')
  assert.equal(calls.length, 0)
})

// Runs public/latest.js against a small stand-in for the page.
async function runPageScript(answer) {
  const slots = [0, 1].map(() => {
    const number = { textContent: '' }
    const classes = new Set()
    return { number, classes, querySelector: () => number, classList: { add: name => classes.add(name) } }
  })
  const requests = []
  const context = vm.createContext({
    document: { querySelectorAll: selector => selector === '[data-latest]' ? slots : [] },
    fetch: async (url, options) => { requests.push(url); return answer() },
  })
  vm.runInContext(readFileSync(new URL('../public/latest.js', import.meta.url), 'utf8'), context)
  await new Promise(resolve => setTimeout(resolve, 20))
  return { slots, requests }
}

test('the page script fills every version slot from /api/latest', async () => {
  const { slots, requests } = await runPageScript(() => json({ version: '0.2.2', publishedAt: null, assets: null }))
  assert.deepEqual(requests, ['/api/latest'])
  for (const slot of slots) {
    assert.equal(slot.number.textContent, '0.2.2')
    assert.ok(slot.classes.has('known'))
  }
})

test('if the call fails or returns something odd, the page keeps its wording without a number', async () => {
  const answers = [
    () => { throw new TypeError('Failed to fetch') }, () => json({ version: null }, 503),
    () => new Response('<html>', { status: 200 }), () => json({ version: '<img src=x>' }), () => json({}),
  ]
  for (const answer of answers) {
    const { slots } = await runPageScript(answer)
    for (const slot of slots) {
      assert.equal(slot.number.textContent, '')
      assert.equal(slot.classes.size, 0)
    }
  }
})
