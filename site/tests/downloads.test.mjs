import assert from 'node:assert/strict'
import test from 'node:test'
import { readFileSync, readdirSync } from 'node:fs'
import { release, source } from '../config.mjs'
import { desktopOnly, detectPlatform, installerUrl, installers, latestRelease, logo, logos, started, upgradeDownloads } from '../public/downloads.js'

const agents = {
  mac: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15',
  windows: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
  iphone: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1',
  android: 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36',
  linux: 'Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0',
  chromebook: 'Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
}

test('the computer is recognized from userAgentData.platform, else from the user agent', () => {
  const cases = [
    [{ userAgent: agents.mac, maxTouchPoints: 0 }, 'mac'],
    [{ userAgent: agents.windows }, 'windows'],
    [{ userAgent: agents.iphone, maxTouchPoints: 5 }, 'mobile'],
    [{ userAgent: agents.android }, 'mobile'],
    [{ userAgent: agents.linux }, null],
    [{ userAgent: agents.chromebook }, null],
    [{ userAgent: '' }, null],
    [{ userAgent: 'curl/8.7.1' }, null],
    [{}, null],
    [undefined, null],
    // An iPad asking for the desktop site says "Macintosh" but has a touch screen.
    [{ userAgent: agents.mac, maxTouchPoints: 5 }, 'mobile'],
    // Client hints win over the user agent string.
    [{ userAgentData: { platform: 'macOS', mobile: false }, userAgent: agents.windows }, 'mac'],
    [{ userAgentData: { platform: 'Windows', mobile: false }, userAgent: agents.mac }, 'windows'],
    [{ userAgentData: { platform: 'Android', mobile: true }, userAgent: agents.android }, 'mobile'],
    [{ userAgentData: { platform: 'Android', mobile: false }, userAgent: agents.linux }, 'mobile'],
    [{ userAgentData: { platform: 'Linux', mobile: false }, userAgent: agents.windows }, null],
    [{ userAgentData: { platform: 'Chrome OS', mobile: false }, userAgent: agents.chromebook }, null],
    // An empty or unknown hint falls back to the user agent.
    [{ userAgentData: { platform: '', mobile: false }, userAgent: agents.windows }, 'windows'],
    [{ userAgentData: { platform: 'Unknown', mobile: false }, userAgent: agents.mac }, 'mac'],
  ]
  for (const [browser, expected] of cases) assert.equal(detectPlatform(browser), expected, JSON.stringify(browser))
})

test('the site build, check:release and the buttons use one list of download files, matching the release workflow', () => {
  assert.equal(latestRelease, source + '/releases/latest')
  assert.equal(release.latest, latestRelease)
  for (const platform of ['mac', 'windows']) {
    assert.equal(release[platform].asset, installers[platform].asset)
    assert.equal(release[platform].url, installerUrl(platform))
    assert.equal(installerUrl(platform), latestRelease + '/download/' + installers[platform].asset)
  }
  assert.equal(installers.mac.asset, 'TCGgym-mac-universal.dmg')
  assert.equal(installers.windows.asset, 'TCGgym-windows-x64-setup.exe')
  const workflow = readFileSync('../.github/workflows/release.yml', 'utf8')
  for (const { asset } of Object.values(installers)) assert.ok(workflow.includes('downloads/' + asset), asset)
})

// A small stand-in for the parts of a page the script touches.
function element(attributes = {}, children = []) {
  const node = {
    attributes: { ...attributes }, children, parentElement: null, textContent: '', href: attributes.href,
    classes: new Set(), clicks: [],
    classList: { add: name => node.classes.add(name) },
    getAttribute: name => node.attributes[name] ?? null,
    removeAttribute: name => { delete node.attributes[name] },
    addEventListener: (type, listener) => { if (type === 'click') node.clicks.push(listener) },
    prepend: child => { node.children.splice(node.children.indexOf(child), 1); node.children.unshift(child) },
    querySelectorAll: selector => descendants(node).filter(child => matches(child, selector)),
    querySelector: selector => node.querySelectorAll(selector)[0] ?? null,
    // Replacing an icon leaves its markup in place of the old one.
    set outerHTML(markup) {
      const siblings = node.parentElement.children
      siblings[siblings.indexOf(node)] = element({ class: markup.match(/class="([^"]+)"/)[1], markup })
    },
  }
  for (const child of children) child.parentElement = node
  return node
}
const descendants = node => node.children.flatMap(child => [child, ...descendants(child)])
function matches(node, selector) {
  if (selector.startsWith('.')) return (node.attributes.class ?? '').split(' ').includes(selector.slice(1))
  const [, name, value] = selector.match(/^\[([\w-]+)(?:="([^"]*)")?\]$/)
  return name in node.attributes && (value === undefined || node.attributes[name] === value)
}
const downloadIcon = () => element({ class: 'icon download' })
const iconOf = link => link.querySelector('.icon')
function page() {
  const button = () => element({ href: '/download/', 'data-download': '' }, [downloadIcon(), element({ 'data-download-label': '' }, [element({ 'data-download-for': '' })])])
  const installer = platform => element({ href: installerUrl(platform), 'data-installer': platform }, [downloadIcon()])
  const card = platform => element({ 'data-platform': platform }, [element({ 'data-match': '', hidden: '' }), installer(platform)])
  const header = button(), hero = button(), note = element({ 'data-download-note': '' })
  const platforms = element({}, [card('mac'), card('windows')])
  return { root: element({}, [header, hero, note, platforms]), header, hero, note, platforms }
}

test('the logos are plain one-colour icons the size of the others, hidden from screen readers', () => {
  for (const platform of ['mac', 'windows']) {
    const svg = logo(platform)
    assert.match(svg, new RegExp(`^<svg class="icon logo-${platform}" width="22" height="22" viewBox="[^"]+" fill="currentColor" aria-hidden="true"><path d="${logos[platform]}"/></svg>$`))
    assert.doesNotMatch(svg, /style|<script|on\w+=/)
  }
})

test('on a Mac or Windows PC every Download button links to its file, and its card comes first', () => {
  for (const [platform, userAgent, label] of [['mac', agents.mac, ' for Mac'], ['windows', agents.windows, ' for Windows']]) {
    const { root, header, hero, note, platforms } = page()
    assert.equal(upgradeDownloads(root, { userAgent, maxTouchPoints: 0 }), platform)
    for (const link of [header, hero]) {
      assert.equal(link.href, installerUrl(platform))
      assert.equal(link.querySelector('[data-download-for]').textContent, label)
      assert.ok(link.classes.has('direct'))
      assert.equal(iconOf(link).attributes.markup, logo(platform))
      assert.equal(link.querySelectorAll('.icon').length, 1)
    }
    assert.equal(platforms.children[0].attributes['data-platform'], platform)
    assert.equal(platforms.children.length, 2)
    assert.ok(platforms.children[0].classes.has('match'))
    assert.ok(!('hidden' in platforms.children[0].children[0].attributes))
    assert.equal(platforms.children[1].classes.size, 0)
    assert.ok('hidden' in platforms.children[1].children[0].attributes)
    for (const card of platforms.children) assert.equal(iconOf(card).attributes.markup, logo(card.attributes['data-platform']))
    assert.equal(note.textContent, '')
    hero.clicks[0]()
    assert.equal(note.textContent, started(platform))
  }
})

test('phones, Linux and unknown computers keep the plain Download button and icon; phones get a short note', () => {
  for (const [userAgent, note] of [[agents.iphone, desktopOnly], [agents.android, desktopOnly], [agents.linux, ''], ['', '']]) {
    const view = page()
    upgradeDownloads(view.root, { userAgent, maxTouchPoints: 5 })
    for (const link of [view.header, view.hero]) {
      assert.equal(link.href, '/download/')
      assert.equal(link.querySelector('[data-download-for]').textContent, '')
      assert.equal(link.classes.size, 0)
      assert.equal(link.clicks.length, 0)
      assert.equal(iconOf(link).attributes.class, 'icon download')
    }
    assert.deepEqual(view.platforms.children.map(card => card.attributes['data-platform']), ['mac', 'windows'])
    // The Mac and Windows buttons on /download/ still get their logos.
    for (const card of view.platforms.children) assert.equal(iconOf(card).attributes.markup, logo(card.attributes['data-platform']))
    assert.equal(view.note.textContent, note)
  }
})

test('without JavaScript every Download button opens /download/, which links both files', () => {
  const read = path => readFileSync('dist' + path, 'utf8')
  const pages = readdirSync('dist', { recursive: true }).filter(name => name.endsWith('.html')).map(name => read('/' + name))
  for (const html of pages) {
    assert.match(html, /<script type="module" src="\/downloads\.js"><\/script>/)
    const buttons = [...html.matchAll(/<a class="button" href="([^"]+)" data-download>(<svg class="icon (\w+)".*?<\/svg>)<span data-download-label>([^<]+)<span data-download-for><\/span><\/span><\/a>/g)]
    assert.ok(buttons.length >= 1)
    for (const [, href, svg, icon, label] of buttons) {
      assert.deepEqual([href, icon, label], ['/download/', 'download', 'Download'])
      assert.match(svg, /aria-hidden="true"/)
    }
    assert.ok(!html.includes('class="icon arrow"'))
  }
  const home = read('/index.html')
  assert.equal(home.match(/data-download>/g).length, 3) // header, hero and closing
  assert.match(home, /<p class="download-note" data-download-note aria-live="polite"><\/p>\s*<p class="more-downloads"><a href="\/download\/">Other downloads and release notes<\/a><\/p>/)
  for (const { asset } of Object.values(installers)) assert.ok(!home.includes(asset))
  const download = read('/download/index.html')
  const cards = [...download.matchAll(/<section class="panel" data-platform="(\w+)">[\s\S]*?<\/section>/g)]
  assert.deepEqual(cards.map(([, platform]) => platform), ['mac', 'windows'])
  for (const [card, platform] of cards) {
    assert.ok(card.includes(`href="${installerUrl(platform)}" data-installer="${platform}"><svg class="icon download"`))
    assert.match(card, /<span class="version" data-match hidden>Your computer<\/span>/)
  }
})
