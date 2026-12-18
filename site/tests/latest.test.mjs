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

test('the function returns the latest release version, date and asset names, cached for five minutes', async () => {
  const cache = memoryCache()
  const { calls, fetcher } = upstream({ [api]: () => json(github) })
  const response = await onRequest(get(), fetcher, cache)
  assert.equal(response.status, 200)
  assert.equal(response.headers.get('cache-control'), 'public, max-age=300')
  assert.match(response.headers.get('content-type'), /^application\/json/)
  assert.equal(response.headers.get('x-content-type-options'), 'nosniff')
  assert.deepEqual(await response.json(), {
    version: '0.2.2', publishedAt: '2026-12-18T15:52:26Z',
    assets: ['TCGgym-mac-universal.zip', 'TCGgym-windows-x64-setup.exe', 'latest.json'],
  })
  assert.equal(calls.length, 1)
  assert.equal(calls[0].url, api)
  assert.ok(calls[0].options.headers['user-agent'])

  // A second visit, with any query string, is answered from the edge cache.
  const again = await onRequest(get('/api/latest?x=1'), fetcher, cache)
  assert.equal((await again.json()).version, '0.2.2')
  assert.equal(calls.length, 1)
  assert.deepEqual([...cache.entries.keys()], ['https://tcggym.org/api/latest'])
})

test('when the GitHub API refuses, the signed updater manifest of the latest release supplies the version', async () => {
  const { calls, fetcher } = upstream({
    [api]: () => json({ message: 'API rate limit exceeded' }, 403),
    [manifest]: () => json({ version: '0.2.2', notes: '', platforms: {} }),
  })
  const response = await onRequest(get(), fetcher, memoryCache())
  assert.equal(response.status, 200)
  assert.deepEqual(await response.json(), { version: '0.2.2', publishedAt: null, assets: null })
  assert.deepEqual(calls.map(call => call.url), [api, manifest])
})

test('drafts, pre-releases, odd versions and outages give a short-lived 503 and nothing is cached', async () => {
  const bad = [
    { ...github, draft: true }, { ...github, prerelease: true }, { ...github, tag_name: 'v0.3.0-beta.1' },
    { ...github, tag_name: '<b>1</b>' }, {},
  ]
  for (const body of bad) {
    const cache = memoryCache()
    const { fetcher } = upstream({ [api]: () => json(body), [manifest]: new Error('offline') })
    const response = await onRequest(get(), fetcher, cache)
    assert.equal(response.status, 503, JSON.stringify(body))
    assert.equal(response.headers.get('cache-control'), 'public, max-age=60')
    assert.deepEqual(await response.json(), { version: null })
    assert.equal(cache.entries.size, 0)
  }
  const { fetcher } = upstream({ [api]: new Error('offline'), [manifest]: () => json({ version: 'latest' }) })
  assert.equal((await onRequest(get(), fetcher, memoryCache())).status, 503)
})

test('only GET and HEAD are answered', async () => {
  const { calls, fetcher } = upstream({})
  const response = await onRequest(get('/api/latest', 'POST'), fetcher, memoryCache())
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
