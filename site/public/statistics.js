import { clocks } from './clocks.js'

export const insufficient = 'Not enough games or players.'

export function eligible(rows) {
  const seen = new Set()
  return rows.filter(row => {
    if (row.has_program_seat !== false || !row.player0 || !row.player1 || row.player0 === row.player1 ||
        !row.match_id || seen.has(row.match_id)) return false
    seen.add(row.match_id)
    return true
  })
}

export function filterGames(rows, {rules, format, from, through}) {
  return rows.filter(({manifest, finished_at}) => {
    const date = finished_at.slice(0,10)
    return (!rules || rules === (manifest.pack_version ?? manifest.rules_version)) && (!format || format === manifest.format) &&
      (!from || date >= from) && (!through || date <= through)
  })
}

function enough(games, players = games.flatMap(g => [g.player0, g.player1])) {
  return games.length >= 50 && new Set(players).size >= 10
}

const percent = (n, total) => Math.round(1000 * n / total) / 10
const sorted = values => Array.from(new Set(values.filter(Boolean))).sort()

function popularity(games, field) {
  return sorted(games.flatMap(game => game[field])).map(label => {
    const players = []
    const matches = games.filter(game => {
      game[field].forEach((name, i) => {
        if (name === label) players.push(game['player' + i])
      })
      return game[field].includes(label)
    })
    return {label, value: enough(matches, players) ? percent(players.length, 2 * games.length) : null}
  }).sort(byShare)
}

function matchup(games, leader, opponent) {
  const pair = games.filter(g => (g.leaders[0] === leader && g.leaders[1] === opponent)
    || (g.leaders[1] === leader && g.leaders[0] === opponent))
  if (!enough(pair)) return null
  const wins = pair.filter(g => g.leaders[g.result.winner] === leader).length
  // Mirror games provide two seats but still count only once toward the threshold.
  return percent(wins, pair.length * (leader === opponent ? 2 : 1))
}

const byShare = (a,b) => (b.value ?? -1) - (a.value ?? -1)

function shares(games, key) {
  const buckets = Map.groupBy(games, key)
  return Array.from(buckets, ([label, rows]) => ({
    label, value: enough(rows) ? percent(rows.length, games.length) : null,
  })).sort(byShare)
}

const reasons = {'damage-out':'Final hit', 'deck-out':'Deck exhausted', conceded:'Concession',
  'time ran out':'Time expired', 'turn-limit':'Turn limit', abandoned:'Abandoned'}
const timers = {off:'No timer', store:'Store · ' + clocks.store, championship:'Championship · ' + clocks.championship}

export function summarize(games) {
  if (!enough(games)) return null
  const leaders = popularity(games, 'leaders')
  return {
    games: games.length,
    minutes: Math.round(games.reduce((sum,g) => sum + g.elapsed_ms, 0) / games.length / 60000),
    turns: Math.round(games.reduce((sum,g) => sum + g.turn_count, 0) / games.length * 10) / 10,
    leaders, decks: popularity(games, 'deck_labels'),
    grid: leaders.map(a => leaders.map(b => matchup(games, a.label, b.label))),
    endings: shares(games, ({result}) => {
      const key = result.reason.kind ?? result.reason
      return reasons[key] ?? key
    }),
    timers: shares(games, ({timer}) => timers[timer.preset] ?? 'Custom · ' + timer.minutes + ' min'),
  }
}
