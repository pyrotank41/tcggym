import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { listings } from '../public/community.js'
import { source, generalEmail } from '../config.mjs'

const read = route => readFileSync('dist/' + route + '/index.html', 'utf8')
test('directory links to public documentation and manual intake only', () => {
  const page = read('community')
  assert.match(page, /Developer dashboard · Coming soon/)
  assert.doesNotMatch(page, /<form|href="[^"]*dashboard/)
  for (const path of ['PROGRAM_EXAMPLE.md','SEAT_API.md']) assert.ok(page.includes(source + '/blob/main/docs/' + path))
  assert.ok(page.includes('mailto:' + generalEmail))
  assert.ok(page.includes('href="/contributors/"'))
})
test('approved playtesting credits are specific and separate from authorship', () => {
  const page = read('contributors')
  for (const role of ['Playtesting', 'Player feedback', 'Community support']) assert.ok(page.includes(`<li>${role}</li>`))
  assert.match(page, /<h2>FinnaTCG<\/h2>/)
  assert.match(page, /simplify friend invitations/)
  assert.ok(page.includes('href="https://finnatcg.com/"'))
  assert.match(read('contributors'), /only list contributors who agree/)
  assert.match(read('about'), /Karan Kochar created TCGgym/)
  assert.match(read('faq'), /Karan Kochar created TCGgym/)
})
test('publisher links require approved domains and icons come only from TCGgym', () => {
  const entry = {id:'club',name:'Club',maker:'Publisher',description:'Practice',link_domains:['example.org']}
  const check = (homepage, icon_url) => listings({version:1,apps:[null,{}, {...entry, homepage, icon_url}]})[0]
  assert.equal(check('https://club.example.org').homepage, 'https://club.example.org/')
  assert.equal(check(null,'https://tcggym.org/icons/club.png').icon, 'https://tcggym.org/icons/club.png')
  for (const url of ['javascript:alert(1)','https://user@example.org','https://badexample.org','http://example.org','https://tcggym.org.example.net']) {
    assert.equal(check(url,url).homepage, undefined)
    assert.equal(check(url,url).icon, undefined)
  }
  assert.throws(() => listings({version:2,apps:[]}))
  assert.deepEqual(listings({version:1,apps:[]}), [])
})

test('listings show supported games using titles from the shared Games directory', () => {
  const titles = JSON.parse(read('community').match(/data-game-titles="([^"]+)"/)[1]
    .replaceAll('&quot;', '"').replaceAll('&amp;', '&'))
  const entry = {id: 'club', name: 'Club', maker: 'Publisher', description: 'Practice'}
  const results = listings({version: 1, apps: [
    {...entry, games: ['onepiece', 'unknown', 'gin-rummy', 'gin-rummy', 'constructor']},
    {...entry, games: ['any']},
    {...entry, games: 'gin-rummy'},
  ]}, titles)
  assert.deepEqual(results.map(entry => entry.games), [
    [titles['onepiece'], titles['gin-rummy']], ['All games'], [],
  ])
})
