import test from 'node:test'
import assert from 'node:assert/strict'
import { generate } from '../data/sample.mjs'
import { display } from '../public/charts.js'
import { eligible, filterGames, summarize } from '../public/statistics.js'

const samples = generate()

function fixtures(count, players = 10) {
  return samples.slice(0,count).map((row,i) => ({
    ...row,
    player0: 'p' + (i % players),
    player1: 'p' + ((i + 1) % players),
    leaders: ['A','B'],
    deck_labels: ['Alpha','Beta'],
    timer: {preset:'off'},
    result: {winner:0, reason:'conceded'},
  }))
}

test('no dashboard figures below either minimum, including an empty dataset', () => {
  assert.equal(summarize([]), null)
  assert.equal(summarize(fixtures(49)), null)
  assert.equal(summarize(fixtures(70,9)), null)
  const report = summarize(fixtures(50))
  assert.equal(report.games, 50)
  assert.equal(report.leaders[0].value, 50)
  assert.equal(report.decks[0].value, 50)
  assert.equal(report.grid[0][1], 100)
  assert.equal(report.grid[1][0], 0)
  assert.equal(report.timers[0].value, 100)
  assert.equal(report.endings[0].value, 100)
})

test('program seats, missing players and repeated matches cannot supply the 50th game', () => {
  const rows = fixtures(50)
  assert.equal(eligible(rows).length, 50)
  const last = rows.pop()
  const missingFlag = {...last}
  delete missingFlag.has_program_seat
  for (const row of [{...last,has_program_seat:true}, {...last,has_program_seat:null}, missingFlag,
    {...last,player1:null}, {...last,player0:last.player1}, rows[0]]) {
    assert.equal(summarize(eligible([...rows,row])), null)
  }
})

test('subgroups independently need 50 distinct games and 10 players', () => {
  for (const small of [fixtures(49), fixtures(60,9)]) {
    const large = fixtures(80).map(row => ({
      ...row, match_id: 'extra-' + row.match_id, leaders:['C','D'], deck_labels:['Gamma','Delta'],
      result:{winner:1,reason:{kind:'deck-out'}},timer:{preset:'store'},
    }))
    const report = summarize([...small,...large])
    const a = report.leaders.findIndex(item => item.label === 'A')
    const b = report.leaders.findIndex(item => item.label === 'B')
    assert.equal(report.leaders[a].value,null)
    assert.equal(report.grid[a][b],null)
    for (const group of [report.decks,report.timers,report.endings]) {
      assert.equal(group.at(-1).value,null)
      assert.ok(group[0].value > 0)
    }
  }
})

test('mirrors count only once per game and draws stay in the denominator', () => {
  const rows = fixtures(50)
  rows[0].result.winner = null
  assert.equal(summarize(rows).grid[0][1],98)
  rows.forEach(row => { row.leaders = ['A','A'] })
  assert.equal(summarize(rows).grid[0][0],49)
  rows[0].leaders = ['B','A']
  assert.equal(summarize(rows).grid[0][0],null)
})

test('the date range includes both endpoints and combines with version and format', () => {
  const filters = {rules:'0.1.0', format:'Open', from:'2026-09-01', through:'2026-09-30'}
  const games = filterGames(samples,filters)
  assert.ok(games.every(g => g.manifest.format === 'Open' && g.manifest.rules_version === '0.1.0'))
  assert.ok(games.some(g => g.finished_at.startsWith(filters.from)))
  assert.ok(games.some(g => g.finished_at.startsWith(filters.through)))
  assert.equal(summarize(filterGames(samples,{...filters, through:filters.from})), null)
})

test('the sample dashboard labels every chart and metric and renders suppressed cells without a percentage', () => {
  const html = display(summarize(eligible(samples)))
  assert.equal(html.match(/<h2>[^<]*\(sample\)<\/h2>/g).length,5)
  assert.equal(html.match(/<section class="panel chart [^"]*" aria-label="Sample chart from made-up games\./g).length,5)
  assert.equal(html.match(/class="sample">sample<\/span>/g).length,3)
  const limited = display(summarize(fixtures(50)))
  assert.equal(limited.match(/<td class=""><span class="long small">Not enough games or players\./g).length,2)
  assert.match(limited, /<td class="low">0%<\/td>/)
})
