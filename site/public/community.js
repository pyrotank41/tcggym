// Read the same separately published, reviewed directory as the desktop.
export function listings(data, gameTitles = {}) {
  if (data?.version !== 1 || !Array.isArray(data.apps)) throw Error('Invalid directory')
  const entries = []
  for (const app of data.apps) {
    if (![app?.id, app?.name, app?.maker, app?.description].every(s => typeof s === 'string' && s.trim())) continue
    let homepage, icon
    try {
      const url = new URL(app.homepage)
      if (url.protocol === 'https:' && !url.username && !url.password && !url.port &&
          Array.isArray(app.link_domains) && app.link_domains.some(domain =>
            typeof domain === 'string' && (url.hostname === domain || url.hostname.endsWith('.' + domain)))) homepage = url.href
    } catch { /* A listing can omit its website. */ }
    try {
      const url = new URL(app.icon_url)
      if (url.origin === 'https://tcggym.org' && !url.username && !url.password) icon = url.href
    } catch { /* The publisher name is always visible. */ }
    const ids = Array.isArray(app.games) ? new Set(app.games) : new Set()
    const games = ids.has('any') ? ['All games'] : [...ids]
      .filter(id => typeof id === 'string' && Object.hasOwn(gameTitles, id))
      .map(id => gameTitles[id])
    entries.push({games, name: app.name, maker: app.maker, description: app.description, homepage, icon})
  }
  return entries
}

function listingCard(entry) {
  const card = document.createElement('article')
  card.className = 'panel directory-card'
  function append(tag, text) {
    const node = document.createElement(tag)
    if (text) node.textContent = text
    card.append(node)
    return node
  }
  if (entry.icon) {
    const image = append('img')
    image.alt = ''
    image.addEventListener('error', () => image.remove())
    image.src = entry.icon
  }
  append('h2', entry.name)
  append('p', 'by ' + entry.maker)
  append('p', entry.description)
  if (entry.games.length) append('p', 'Supports ' + entry.games.join(', '))
  if (entry.homepage) append('a', 'Visit ' + entry.maker).href = entry.homepage
  return card
}

async function load(directory) {
  directory.textContent = 'Loading listings…'
  try {
    const response = await fetch(new URL('/apps.json', location.origin), {credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(10000)})
    if (!response.ok) throw Error('Unavailable')
    const entries = listings(await response.json(), JSON.parse(directory.dataset.gameTitles))
    if (entries.length) directory.replaceChildren(...entries.map(listingCard))
    else directory.textContent = 'No listings yet.'
  } catch {
    directory.textContent = 'The directory is unavailable right now. '
    const retry = document.createElement('button')
    retry.type = 'button'
    retry.textContent = 'Try again'
    retry.addEventListener('click', () => load(directory))
    directory.append(retry)
  }
}

if (typeof document !== 'undefined') load(document.getElementById('directory'))
