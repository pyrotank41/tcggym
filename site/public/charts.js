import { insufficient } from './statistics.js'

const escape = text => String(text).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;')
const figure = value => value === null ? `<span class="small">${insufficient}</span>` : value + '%'

function bars(title, groups, note = '', layout = '') {
  return `<section class="panel chart ${layout}" aria-label="Sample chart from made-up games. ${title} (sample)"><h2>${title} (sample)</h2>${note ? `<p>${note}</p>` : ''}
    <div class="bars">${groups.map(({label,value}) => `<div class="bar">
      <div>${escape(label)}<b>${figure(value)}</b></div>
      ${value === null ? '' : `<meter aria-hidden="true" min="0" max="100" value="${value}"></meter>`}
    </div>`).join('') || insufficient}</div>
  </section>`
}

function matchups({leaders, grid}) {
  const header = (name, scope) => {
    const initial = escape(name.replace('Sample Leader ', ''))
    return `<th scope="${scope}"><span class="long">Sample Leader </span>${initial}</th>`
  }
  const missing = grid.some(row => row.includes(null))
  const cell = value => value === null
    ? `<span class="long small">${insufficient}</span><span class="compact" aria-hidden="true">—</span>`
    : figure(value)
  return `<section class="panel chart full" aria-label="Sample chart from made-up games. Matchup win rates (sample)">
    <h2>Matchup win rates (sample)</h2>
    <p>Read across a row to see how often that leader wins against each opponent. Draws count as games.</p>
    <div class="table" role="region" aria-label="Leader matchups" tabindex="0">
      <table aria-label="Sample chart from made-up games. Win rates by leader and opponent (sample)"><thead>
        <tr><th scope="col">Leader</th>${leaders.map(({label}) => header(label, 'col')).join('')}</tr>
      </thead><tbody>
      ${grid.map((row,i) => `<tr>${header(leaders[i].label, 'row')}${row.map(value =>
        `<td class="${value === null ? '' : value > 50 ? 'high' : value < 50 ? 'low' : 'even'}">${cell(value)}</td>`).join('')}</tr>`).join('')}
      </tbody></table>
    </div>
    ${missing ? `<p class="compact">— ${insufficient}</p>` : ''}
  </section>`
}

export function display(stats) {
  const metrics = [['Games',stats.games.toLocaleString('en-US')], ['Average length',stats.minutes + ' min'], ['Average turns',stats.turns]]
  return `<dl class="metrics full">${metrics.map(([label,value]) =>
    `<div><dt>${label}</dt><dd>${value} <span class="sample">sample</span></dd></div>`).join('')}</dl>
    ${bars('Leader popularity',stats.leaders,'Share of player seats by leader.')}
    ${bars('Deck popularity',stats.decks,'Share of player seats by deck.','decks')}
    ${matchups(stats)}
    ${bars('How games end',stats.endings)}${bars('Timer use',stats.timers)}`
}
