import assert from 'node:assert/strict'
import test from 'node:test'
import { bugReport, rulesRepo, rummyGame, source, release as launch } from '../config.mjs'
import { renderPages } from '../src/pages.mjs'
import { latestVersion, validateRelease, verifyRelease } from '../src/release.mjs'

const release = {
  latest: 'https://example.invalid/latest',
  mac: { url: 'https://example.invalid/mac.zip' },
  windows: { url: 'https://example.invalid/windows.exe' },
}
const installer = () => new Response(null, { headers: { 'content-type': 'application/octet-stream' } })
const plain = html => html.replaceAll('<br>', ' ').replaceAll(/<[^>]+>/g, '').replaceAll(/\s+/g, ' ')

test('a release needs both installer URLs and no version number', async () => {
  for (const config of [null, {...release, mac:{url:null}}, {...release, windows:{url:null}}]) {
    await assert.rejects(verifyRelease(config, () => assert.fail('Unexpected network request')), /both installer URLs/)
  }
  assert.throws(() => validateRelease({...release, version:'1.2.3'}), /reads the version from GitHub/)
  assert.ok(!('version' in launch))
})

test('home and download name no version and read naturally until the latest one arrives', () => {
  const pages = renderPages(null, launch)
  assert.ok(pages[''].includes(`<p class="release"><strong>${latestVersion('')}</strong><br>Online play is open to anyone who signs in.`))
  assert.ok(pages.download.includes(`<p class="lead">${latestVersion('.')}<br>Free and open source.</p>`))
  assert.match(latestVersion(''), /^<span class="latest" data-latest><span>The latest version for Mac and Windows<\/span><span>Version <span data-version><\/span> for Mac and Windows<\/span><\/span>$/)
  for (const slug of ['', 'download']) assert.match(pages[slug], /<script defer src="\/latest\.js"><\/script>/)
  for (const slug of ['statistics', 'faq', 'about', 'privacy', '404']) assert.doesNotMatch(pages[slug], /latest\.js|data-latest/)
  assert.doesNotMatch(Object.values(pages).join(''), /(?:Version|TCGgym) \d+\.\d+\.\d+/)
})

test('launch pages distinguish available downloads, limited online play, sample results and future donations', () => {
  const pages = renderPages(null, launch)
  assert.ok(plain(pages['']).includes(`for Mac and Windows Online play is open to anyone who signs in. Play a friend in a private room. Public matchmaking is coming soon. Community statistics appear once there are enough games.`))
  assert.equal(launch.latest, source + '/releases/latest')
  assert.ok(pages.download.includes(`href="${launch.latest}"`))
  for (const file of [launch.mac, launch.windows]) {
    assert.ok(file.url.startsWith(launch.latest + '/download/'))
    assert.ok(pages.download.includes(`href="${file.url}"`))
  }
  for (const text of ['Signed and notarized', 'Apple Silicon and Intel', 'Windows x64', 'Sign in to the app']) {
    assert.ok(pages.download.includes(text), text)
  }
  for (const text of ['Standard', 'Extra Regulation', 'Previous', 'Upcoming', 'block rotation', 'current ban list']) {
    assert.ok(pages.games.includes(text), text)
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
  assert.match(pages[''], /href="\/download\/" data-download>.*<span data-download-label>Download<span data-download-for><\/span><\/span>/)
  assert.match(pages.download, /unknown publisher warning/)
  assert.match(pages.faq, /Download TCGgym for Mac or Windows/)
  assert.match(pages.download, /<title>Download TCGgym for Mac and Windows<\/title>/)
  assert.ok(pages.download.includes(`href="${bugReport}">Report a problem</a>`))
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

test('the Games directory and install guidance are independent of release assets', () => {
  for (const state of [launch, release]) {
    const pages = renderPages(null, state)
    assert.ok(pages[''].includes(`alt="${rummyGame} in TCGgym.`))
    assert.ok(pages[''].includes(`<figcaption>${rummyGame} in TCGgym.`))

    assert.match(pages.games, /rules engine is open<\/a>, and more games can be added/)
    for (const page of [pages[''], pages.download, pages.faq]) {
      assert.match(page, /href="\/games\/"/)
      assert.match(page, /Home → Add a game/)
    }
    assert.doesNotMatch(Object.values(pages).join(''), /\bdemos?\b|in one click|downloads once|\[CHECK\]/i)
  }
})

test('only the Games directory links to the rules repository, and ruling reports go to its issues', () => {
  const after = renderPages(null, release)
  if (rulesRepo) {
    assert.ok(after.games.includes(`href="${rulesRepo}"`))
    assert.equal(Object.values(after).filter(page => page.includes(`href="${rulesRepo}"`)).length, 1)
    for (const page of [after.games, after.faq, after.support]) {
      assert.ok(page.includes(`href="${rulesRepo}/issues"`))
    }
    // App bugs stay on TCGgym.
    assert.ok(after.support.includes(`href="${bugReport}"`))
  } else {
    assert.doesNotMatch(Object.values(after).join(''), /View the .* rules on GitHub/)
  }
})

test('the installer URLs name the release assets', () => {
  for (const file of [launch.mac, launch.windows]) assert.equal(file.url, launch.latest + '/download/' + file.asset)
})
