// Deterministic fictional game.summaries rows. Never supply account or play IDs.
export function generate() {
  let state = 107
  function draw(limit) {
    state = state * 16807 % 2147483647
    return Math.floor(state * limit / 2147483647)
  }
  const leader = index => 'Sample Leader ' + 'ABCD'[index]
  const deck = index => 'Sample Deck ' + 'ABCD'[index] + (draw(4) ? '1' : '2')
  return Array.from({length: 1200}, (_, i) => {
    const a = draw(4)
    const b = draw(4)
    const winner = draw(100) < 50 + (a-b)*5 ? 0 : 1
    const timer = {preset: ['off','store','championship','store','off'][draw(5)]}
    const reason = draw(10)
    const player = draw(64)
    const date = new Date(Date.UTC(2026, 8, 1 + draw(91)))
    const minutes = 6 + draw(12) + draw(13)
    return {
      match_id: 'sample-' + i,
      player0: 'fictional-' + player,
      player1: 'fictional-' + ((player + 1 + draw(63)) % 64),
      has_program_seat: false,
      decks: [{}, {}],
      deck_labels: [deck(a), deck(b)],
      leaders: [leader(a), leader(b)],
      result: {winner, reason: reason < 6 ? {kind:'damage-out'} : reason < 9 ? 'conceded' : {kind:'deck-out'}},
      turn_count: Math.ceil(minutes / 2) + draw(5),
      elapsed_ms: minutes * 60000 + draw(60000),
      timer,
      manifest: {protocol: 2, engine: '0.1.0', pack: 'sample', catalog: 'sample', ruleset: 'sample',
        pack_version: date.getUTCMonth() < 9 ? '0.1.0' : '0.2.0', rules_version: '0.1.0',
        format: draw(3) ? 'Standard' : 'Open'},
      finished_at: date.toISOString(),
    }
  })
}

// Public files contain only display data, even in the fictional example.
export function publicSummary(row) {
  return {
    date: row.finished_at.slice(0,10), rules_version: row.manifest.pack_version ?? row.manifest.rules_version,
    format: row.manifest.format, leader0: row.leaders[0], leader1: row.leaders[1],
    deck0: row.deck_labels[0], deck1: row.deck_labels[1],
    winner: row.result.winner, reason: row.result.reason.kind ?? row.result.reason,
    turn_count: row.turn_count, elapsed_ms: row.elapsed_ms, timer: row.timer.preset,
  }
}

export function toCsv(rows) {
  if (!rows.length) return ''
  const quote = value => '"' + String(value ?? '').replaceAll('"','""') + '"'
  return [Object.keys(rows[0]).join(','), ...rows.map(row => Object.values(row).map(quote).join(','))].join('\r\n') + '\r\n'
}
