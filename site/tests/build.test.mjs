import { readFileSync, existsSync, readdirSync } from 'node:fs'
import test from 'node:test'
import assert from 'node:assert/strict'
import catalog from '../../packages/games.json' with { type: 'json' }
import { bugReport, generalEmail, mailingAddress, policyEmail, showGameNames, source, trademark } from '../config.mjs'

const routes = ['/', '/games/', '/download/', '/statistics/', '/community/', '/contributors/', '/open-data/', '/support/', '/about/', '/faq/', '/privacy-summary/', '/privacy/', '/terms/']
const read = path => readFileSync('dist' + path,'utf8')
const html = routes.map(route => read(route + 'index.html'))

test('all pages build with titles, main headings and shared navigation', () => {
  for (const page of html) {
    assert.match(page, /<title>.+<\/title>/)
    assert.equal(page.match(/<h1>/g)?.length, 1)
    assert.match(page, /<nav /)
    assert.match(page, /<meta name="description" content="[^"]+"/)
    assert.doesNotMatch(page, /\*\[|\{[A-Z_ ]+\}|\$\{|undefined/)
    assert.match(page, /Not affiliated with any card game publisher\./)
  }
  for (const page of [read('/index.html'), read('/download/index.html'), read('/faq/index.html')]) {
    assert.equal(/One Piece/i.test(page), showGameNames)
    assert.equal(/Gin Rummy/i.test(page), showGameNames)
  }
})

test('all local links, fragments, assets, module imports and dataset requests resolve', () => {
  const origin = 'https://tcggym.org'
  function check(base, link) {
    const url = new URL(link, origin + base)
    if (url.protocol === 'mailto:') {
      assert.ok([generalEmail, policyEmail].includes(url.pathname), link)
      return
    }
    assert.equal(url.protocol,'https:')
    if (url.origin !== origin) return
    const path = url.pathname.endsWith('/') ? url.pathname + 'index.html' : url.pathname
    assert.ok(existsSync('dist' + path), base + ' links to missing ' + link)
    if (url.hash) assert.ok(read(path).includes('id="' + url.hash.slice(1) + '"'),link)
  }
  html.forEach((page,i) => {
    for (const [,link] of page.matchAll(/(?:href|src)="([^"]+)"/g)) check(routes[i],link)
  })
  // 404.html is served at any missing path, so its links must work from a deep one.
  for (const [,link] of read('/404.html').matchAll(/(?:href|src)="([^"]+)"/g)) {
    if (link === '#main') continue
    assert.ok(/^(?:\/|https:|mailto:)/.test(link), '404 links must be absolute: ' + link)
    check('/missing/deep/path', link)
  }
  for (const [,link] of read('/style.css').matchAll(/url\(([^)]+)\)/g)) check('/style.css',link)
  for (const script of readdirSync('dist').filter(name => name.endsWith('.js'))) {
    for (const [,link] of read('/' + script).matchAll(/(?:fetch\(|from )'([^']+)'/g)) {
      // Pages Functions answer /api/ requests; they are not files in dist.
      if (link.startsWith('/api/')) assert.ok(existsSync('functions' + link + '.js'), script + ' requests missing ' + link)
      else check('/' + script,link)
    }
  }
  assert.ok(existsSync('dist/share.png'))
})

test('legal pages use the policy inbox and all other pages use the general inbox', () => {
  const mail = address => `href="mailto:${address}">${address}</a>`
  for (const [i, page] of html.entries()) {
    const [body, footer] = page.split('<footer>')
    const route = routes[i]
    const policy = ['/privacy/', '/privacy-summary/', '/terms/'].includes(route)
    assert.ok(footer.includes(mail(policy ? policyEmail : generalEmail)), route)
    assert.ok(footer.includes(`href="${bugReport}"`), route)
    assert.ok(!page.includes(policy ? generalEmail : policyEmail), route)
    if (policy || ['/about/', '/faq/', '/support/', '/open-data/'].includes(route)) {
      assert.ok(body.includes(mail(policy ? policyEmail : generalEmail)), route)
    }
  }
})

test('home, FAQ and about describe online play, rules and installation accurately', () => {
  for (const route of ['/', '/faq/', '/about/']) {
    const body = read(route + 'index.html').split('</main>')[0]
    assert.doesNotMatch(body, /\blobby\b|rules are unofficial|download the app and play offline/i, route)
    assert.match(body, /Play a friend in a private room\. Public matchmaking is coming soon\./, route)
    assert.ok(body.includes(`href="${bugReport}"`), route)
  }
  for (const route of ['/faq/', '/about/']) {
    assert.match(read(route + 'index.html'), /independent implementation that follows the official rules/)
  }
  for (const route of ['/', '/faq/']) {
    assert.match(read(route + 'index.html'), /Other games need an internet connection to install\./)
  }
})

test('the FAQ explains public bug reports and private feedback', () => {
  assert.equal(bugReport, source + '/issues/new?template=bug.yml')
  assert.ok(existsSync('../.github/ISSUE_TEMPLATE/bug.yml'))
  const answer = read('/faq/index.html').match(/<details id="report">([\s\S]*?)<\/details>/)[1]
  for (const text of ['<strong>Settings</strong>', '<strong>Match menu</strong>', '<strong>Report a problem</strong>',
    'GitHub reports are public', 'room codes', `href="${bugReport}"`, `href="mailto:${generalEmail}"`]) {
    assert.ok(answer.includes(text), text)
  }
})

test('sample downloads omit player fields, identifiers and card lists', () => {
  const records = JSON.parse(read('/tcggym-sample-games.json'))
  assert.equal(records.length,JSON.parse(read('/dashboard-sample.json')).length)
  const csv = read('/tcggym-sample-games.csv').trim().split('\r\n')
  assert.equal(csv.length,records.length + 1)
  assert.equal(csv[0],Object.keys(records[0]).join(','))
  for (const row of records) {
    assert.match(row.leader0,/^Sample Leader /)
    assert.match(row.deck0,/^Sample Deck /)
    assert.doesNotMatch(Object.keys(row).join(','),/player|match_id|decks|account|moves|replay/)
  }
})

test('built pages, scripts, assets and downloads contain no banned words', () => {
  const banned = /\b(?:ai|bots?|coach(?:es|ing|ed)?|train(?:s|ing|ed|er)?|models?|brains?|inference|machine[\s-]+learning)\b/i
  for (const file of readdirSync('dist', {recursive:true, withFileTypes:true})) {
    if (!file.isFile() || /\.(png|woff2)$/.test(file.name)) continue
    const path = file.parentPath + '/' + file.name
    const content = readFileSync(path,'utf8')
    const match = content.match(banned)
    assert.ok(!match, path + ' contains ' + match?.[0])
  }
})

test('the dashboard starts empty and keeps the sample controls explicit', () => {
  const page = read('/statistics/index.html')
  assert.match(page, /<h2>No live results yet<\/h2>/)
  assert.match(page, /id="dashboard" hidden/)
  assert.match(page, /Show sample data/)
  assert.match(page, /Hide sample data/)
  assert.match(page, /These games are made up/)
  assert.doesNotMatch(page, /Sample Leader|1,200/)
  assert.match(read('/index.html'), /SAMPLE · made-up games/)
})

test('personal statistics belong in the app and the website has no login', () => {
  for (const slug of ['statistics', 'faq', 'open-data']) {
    assert.ok(read('/' + slug + '/index.html').includes('Your own stats are in the app when you sign in.'))
  }
  for (const page of html) {
    assert.doesNotMatch(page, /type="password"|(?:href|action)="[^"]*\/(?:login|sign-in|signin|signup|sign-up)\b/i)
  }
})

test('both policies are complete, dated and linked from every footer and the summary', () => {
  const policy = read('/privacy/index.html')
  const terms = read('/terms/index.html')
  const summary = read('/privacy-summary/index.html').split('</main>')[0]
  for (const link of ['href="/privacy/"', 'href="/terms/"']) {
    for (const page of html) assert.ok(page.split('<footer>')[1].includes(link))
    assert.ok(summary.includes(link))
  }
  for (const page of [policy, terms]) {
    assert.match(page, /Effective December 17, 2026/)
    assert.match(page, /Solicia LLC, a Florida limited liability company/)
    assert.ok(page.includes(mailingAddress || 'Mailing address available on request at'))
    assert.match(page, /50 games from at least 10 distinct players/)
  }
  assert.equal(policy.match(/<th scope="row">/g)?.length, 11)
  assert.match(policy, /Your choices and rights/)
  assert.match(terms, /The laws of <strong>Florida<\/strong> govern/)
  assert.match(terms, /Copyright and takedowns/)
  // Public API guides are intentional. Continue to reject other Markdown references.
  const published = html.join('').replaceAll(source + '/blob/main/docs/SEAT_API.md"', '"')
    .replaceAll(source + '/blob/main/docs/PROGRAM_EXAMPLE.md"', '"')
  assert.doesNotMatch(published, /\[CHECK\]|private (?:draft|review|checks)|planned service|\.md["<]|<PRIVATE_|\[object Object\]/i)
})

test('the 404 page is built at the root in the site style and links home', () => {
  const page = read('/404.html')
  assert.match(page, /<title>Page not found · TCGgym<\/title>/)
  assert.equal(page.match(/<h1>/g)?.length, 1)
  assert.match(page, /<meta name="robots" content="noindex">/)
  assert.match(page, /href="\/style\.css"/)
  assert.match(page, /<a class="button" href="\/">/)
  assert.match(page, /<footer>/)
  assert.ok(page.split('<footer>')[1].includes(`href="mailto:${generalEmail}"`))
  assert.doesNotMatch(page, /\$\{|undefined/)
  assert.ok(!existsSync('dist/404/index.html'))
})

test('the Games directory lists the shared catalog and explains installation', () => {
  const page = read('/games/index.html')
  const cards = [...page.matchAll(/<section class="panel">([\s\S]*?)<\/section>/g)]
  assert.equal(cards.length, catalog.length)
  assert.match(page, /href="\/games\/" aria-current="page">Games/)
  assert.match(page, /href="\/download\/">Download TCGgym/)
  assert.match(page, /Home → Add a game/)
  assert.doesNotMatch(page, /unofficial rules/i)
  assert.equal(page.match(/independent of game publishers/g)?.length, 1)
  if (showGameNames) assert.match(page, /official ONE PIECE CARD GAME rules/)
  assert.match(page, /Verification doesn’t imply endorsement/)
  for (const [i, game] of catalog.entries()) {
    const card = cards[i][1]
    if (showGameNames) assert.ok(card.includes(game.title))
    assert.ok(card.includes(game.publisher))
    assert.ok(card.includes(`class="icon ${game.icon}"`))
    assert.equal(card.includes('Built in'), game.builtin)
    assert.equal(card.includes('Install from <strong>Home → Add a game</strong>'), !game.builtin)
    assert.equal(card.includes('Verified by TCGgym</summary>'), game.verified)
  }
  for (const route of ['/', '/download/', '/faq/']) {
    const body = read(route + 'index.html').split('</main>')[0]
    assert.match(body, /Home → Add a game/)
    assert.doesNotMatch(body, /both games come|comes with two games|full rules are built in|pre-installed/i)
  }
})

test('sign-in is Discord only, cards are open to every signed-in player and the trademark line is shown', () => {
  const pages = [...html, read('/404.html')]
  for (const page of pages) {
    assert.doesNotMatch(page, /Discord or (?:a )?(?:one-time )?(?:email )?code|code sent to your email, or/i)
    assert.doesNotMatch(page, /see what's available to you|may require an invitation|approved players|invited players/i)
    if (trademark) assert.ok(page.split('<footer>')[1].includes(trademark))
  }
  for (const route of ['/download/', '/faq/', '/privacy-summary/']) {
    assert.match(read(route + 'index.html'), /with Discord\./)
  }
  const policy = read('/privacy/index.html')
  assert.match(policy, /sign in with Discord\. When email sign-in is available, you can also sign in with a one-time code/)
  assert.match(policy, /When email sign-in is available, Resend uses your sign-in address/)
  const terms = read('/terms/index.html')
  assert.match(terms, /Sign in with Discord\. When email sign-in is available/)
  if (trademark) assert.ok(terms.split('<footer>')[0].includes(`<p>${trademark}</p>`))
  for (const page of pages) assert.match(page, /Not affiliated with any card game publisher\./)
})

test('the security policy allows only the cookie-free Cloudflare Web Analytics beacon and the policy says so', () => {
  const csp = read('/_headers').match(/Content-Security-Policy: (.+)/)[1].split('; ')
  assert.ok(csp.includes("default-src 'self'"))
  assert.ok(csp.includes("script-src 'self' https://static.cloudflareinsights.com"))
  assert.ok(csp.includes("connect-src 'self' https://cloudflareinsights.com"))
  assert.equal(csp.filter(rule => rule.includes('https:')).length, 2)
  assert.match(read('/privacy/index.html'), /We count website visits with Cloudflare Web Analytics, which sets no cookies and does not track you across sites\./)
})

test('the build embeds no app version, and only /api/ runs a function', () => {
  const { version } = JSON.parse(readFileSync('../package.json', 'utf8'))
  for (const file of readdirSync('dist', {recursive:true, withFileTypes:true})) {
    if (!file.isFile() || /\.(png|woff2)$/.test(file.name)) continue
    const content = readFileSync(file.parentPath + '/' + file.name, 'utf8')
    assert.ok(!content.includes(version), file.name + ' contains the app version')
    assert.doesNotMatch(content, /(?:Version|TCGgym) \d+\.\d+\.\d+/)
  }
  assert.deepEqual(JSON.parse(read('/_routes.json')), { version: 1, include: ['/api/*'], exclude: [] })
})
