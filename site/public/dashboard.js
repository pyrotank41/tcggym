import { display } from './charts.js'
import { eligible, filterGames, summarize } from './statistics.js'

const form = document.querySelector('#filters')
const status = document.querySelector('#status')
const results = document.querySelector('#results')

function init(rows) {
  const games = eligible(rows)
  if (!games.length) {
    status.textContent = tooFew
    return
  }
  function options(name, values) {
    for (const value of [...new Set(values)].sort()) form.elements[name].add(new Option(value,value))
  }
  options('rules', games.map(g => g.manifest.pack_version ?? g.manifest.rules_version))
  options('format', games.map(g => g.manifest.format))
  const dates = games.map(g => g.finished_at.slice(0,10)).sort()
  form.elements.from.defaultValue = dates[0]
  form.elements.through.defaultValue = dates.at(-1)
  form.hidden = false
  document.querySelector('#timezone').hidden = false

  function update() {
    const filters = Object.fromEntries(new FormData(form))
    const stats = summarize(filterGames(games, filters))
    results.innerHTML = stats ? display(stats) : ''
    status.className = stats ? 'sr-only' : 'panel'
    if (filters.through && filters.from > filters.through) {
      status.textContent = 'Pick a start date on or before the end date.'
    } else {
      status.textContent = stats ? 'Showing results for ' + stats.games + ' sample games.'
        : tooFew
    }
  }
  form.onchange = update
  form.onsubmit = event => { event.preventDefault(); update() }
  form.onreset = () => queueMicrotask(update)
  update()
}

const tooFew = 'Not enough games or players to show this. Try a wider date range or reset the filters.'
const show = document.querySelector('#show')
const hide = document.querySelector('#hide')
const empty = document.querySelector('#empty')
const banner = document.querySelector('#sample-banner')
const dashboard = document.querySelector('#dashboard')
let requested = false

function toggleSamples(enabled) {
  empty.hidden = enabled
  banner.hidden = dashboard.hidden = !enabled
  const target = enabled ? hide : show
  target.focus({preventScroll:true})
  if (target.getBoundingClientRect().top < 0) target.scrollIntoView({block:'center'})
}

document.querySelector('#offer').hidden = false
hide.onclick = () => toggleSamples(false)
show.onclick = async () => {
  toggleSamples(true)
  if (requested) return
  requested = true
  status.textContent = 'Loading games…'
  try {
    const response = await fetch('/dashboard-sample.json')
    if (!response.ok) throw new Error('Missing sample games')
    init(await response.json())
  } catch {
    status.innerHTML = `We couldn't load the games. Reload the page, or download the files from <a href="/open-data/">Open data</a>.`
    requested = false
  }
}
