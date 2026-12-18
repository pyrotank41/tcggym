import assert from 'node:assert/strict'
import test from 'node:test'
import { games, leaderGameFull, rulesRepo, rummyGame, source, release as launch } from '../config.mjs'
import { renderPages } from '../src/pages.mjs'
import { verifyRelease } from '../src/release.mjs'

const release = {
  version: '1.2.3',
  latest: 'https://example.invalid/latest',
  mac: { url: 'https://example.invalid/mac.zip' },
  windows: { url: 'https://example.invalid/windows.exe' },
}
const installer = () => new Response(null, { headers: { 'content-type': 'application/octet-stream' } })
const plain = html => html.replaceAll('<br>', ' ').replaceAll(/<[^>]+>/g, '').replaceAll(/\s+/g, ' ')

test('a release needs a version and both installer URLs', async () => {
  for (const config of [null, {...release, version:null}, {...release, mac:{url:null}}, {...release, windows:{url:null}}]) {
    await assert.rejects(verifyRelease(config, () => assert.fail('Unexpected network request')), /both installer URLs/)
  }
})

test('launch pages distinguish available downloads, limited online play, sample results and future donations', () => {
  const pages = renderPages(null, launch)
  assert.ok(plain(pages['']).includes(`Version ${launch.version} for Mac and Windows Online play is open to anyone who signs in. At busy times there may be a short queue. Community statistics appear once there are enough games.`))
  assert.equal(launch.latest, source + '/releases/latest')
  assert.ok(pages.download.includes(`href="${launch.latest}"`))
  for (const file of [launch.mac, launch.windows]) {
    assert.ok(file.url.startsWith(launch.latest + '/download/'))
    assert.ok(pages.download.includes(`href="${file.url}"`))
  }
  for (const text of ['Signed and notarized', 'Apple Silicon and Intel', 'Windows x64', 'Standard', 'Extra Regulation', 'Previous', 'Upcoming', 'block rotation', 'current ban list', 'Sign in to the app']) {
    assert.ok(pages.download.includes(text), text)
  }
  assert.match(pages.faq, /How do I play online\?/)
  assert.doesNotMatch(Object.values(pages).join(''), /first wave|50 invited|waiting list|join the queue/i)
  assert.match(pages.statistics, /50 games from 10 different players/)
  assert.match(pages.support, /disabled>Donations coming soon/)
  assert.doesNotMatch(Object.values(pages).join(''), /online play is coming|coming with (online play|accounts)|when accounts open|downloads.*coming with the first release|where we are,|will post them here/i)
})

test('both installers are checked before the release copy and links appear together', async () => {
  const checked = []
  const verified = await verifyRelease(release, (url, options) => {
    assert.equal(options.method, 'HEAD')
    checked.push(url.href)
    return installer()
  })
  assert.deepEqual(checked, [release.mac.url, release.windows.url])
  const pages = renderPages(null, verified)
  assert.ok(plain(pages['']).includes('Version 1.2.3 for Mac and Windows'))
  assert.match(pages[''], /href="\/download\/">Download/)
  assert.match(pages.faq, /Download TCGgym for Mac or Windows/)
  assert.match(pages.download, /<title>Download TCGgym for Mac and Windows<\/title>/)
  assert.ok(pages.download.includes(`href="${source}/issues">Report a problem</a>`))
  for (const file of [release.mac, release.windows]) {
    assert.ok(pages.download.includes(`href="${file.url}"`))
    assert.ok(!pages[''].includes(file.url))
  }
  assert.doesNotMatch(Object.values(pages).join(''), /first release|\[CHECK\]|Windows \d+|macOS \d+|undefined|null/)
})

test('an unavailable, empty or HTML response for either file stops a release build', async () => {
  for (const missing of [release.mac, release.windows]) {
    for (const bad of [new Response(null, {status:404}), new Response(null, {headers:{'content-length':'0'}}),
      new Response(null, {headers:{'content-type':'text/html'}})]) {
      await assert.rejects(verifyRelease(release, url => url.href === missing.url ? bad : installer()), /unavailable/)
    }
  }
})

test('a single shared file or a non-HTTPS installer cannot enable downloads', async () => {
  await assert.rejects(verifyRelease({...release, windows:release.mac}, installer), /separate installers/)
  await assert.rejects(verifyRelease({...release, mac:{url:'http://example.invalid/mac.zip'}}, installer), /HTTPS/)
})

test('both games ship with the app, with independent rule updates', () => {
  for (const state of [launch, release]) {
    const pages = renderPages(null, state)
    assert.deepEqual([...pages.download.matchAll(/<h3>([^<]+) <span class="version">([^<]+)<\/span><\/h3>/g)]
      .map(([,game,status]) => [game,status]), [[leaderGameFull, 'Pre-installed'], [rummyGame, 'Built in']])
    assert.ok(pages[''].includes(`TCGgym comes with ${games}.`))
    assert.ok(pages[''].includes(`alt="${rummyGame} in TCGgym.`))
    assert.ok(pages[''].includes(`<figcaption>${rummyGame} in TCGgym.`))
    assert.ok(pages.faq.includes(`TCGgym comes with two games, ${games}.`))
    assert.match(pages.download, /rules engine is open<\/a>, and more games can be added/)
    for (const page of [pages[''], pages.download, pages.faq]) {
      assert.match(page, /unofficial/i)
      assert.match(page, /ban list/)
      assert.match(page, /(?:without|don't need) a new app version/)
    }
    assert.doesNotMatch(Object.values(pages).join(''), /\bdemos?\b|rule[ -]?sets?\b|in one click|downloads once|\[CHECK\]/i)
  }
})

test('only the download page links to the rules repository, and ruling reports go to its issues', () => {
  const after = renderPages(null, release)
  if (rulesRepo) {
    assert.ok(after.download.includes(`href="${rulesRepo}"`))
    assert.equal(Object.values(after).filter(page => page.includes(`href="${rulesRepo}"`)).length, 1)
    for (const page of [after.download, after.faq, after.support]) {
      assert.ok(page.includes(`href="${rulesRepo}/issues"`))
    }
    // App bugs stay on TCGgym.
    assert.ok(after.support.includes(`href="${source}/issues"`))
  } else {
    assert.doesNotMatch(Object.values(after).join(''), /View the .* rules on GitHub/)
  }
})
