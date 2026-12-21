import { bugReport, emailLink, policyEmailLink, locale, positioning, source, trademark } from '../config.mjs'
import { community, contributors } from './community.mjs'
import { icon } from './icons.mjs'
import { getApp, home } from './home.mjs'
import { gamesPage } from './games.mjs'
import { download } from './download.mjs'
import { about, faq, support, privacySummary, openData } from './info.mjs'
import { privacy, terms } from './legal.mjs'
import { statistics } from './statistics.mjs'
import { pageMetadata } from './metadata.mjs'

// Cloudflare Pages serves dist/404.html for any missing path, so every link here is absolute.
const notFound = `
  <h1>Page not found</h1>
  <p class="lead">We couldn't find that page. It may have moved, or the link may be mistyped.</p>
  <div class="actions"><a class="button" href="/">Back to the home page</a><a href="/download/">Download TCGgym</a></div>`

const brand = `<a href="/" class="brand" aria-label="TCGgym home"><img src="/tcggym.svg" alt="" width="44" height="44">TCG<span>gym</span></a>`

export function renderPages(report, release) {
  const metadata = pageMetadata()
  const pages = {
    '': home(report), download: download(release), games: gamesPage, statistics, 'open-data': openData,
    community, contributors, support, about, faq, 'privacy-summary': privacySummary, privacy, terms, '404': notFound,
  }
  for (const [slug, body] of Object.entries(pages)) {
    pages[slug] = render(slug, body, metadata)
  }
  return pages
}

function render(slug, body, metadata) {
  const [, title, description] = metadata[slug]
  const nav = keys => keys.map(key => `<a href="/${key}/"${key === slug ? ' aria-current="page"' : ''}>${metadata[key][0]}</a>`).join('')
  const legal = ['privacy', 'privacy-summary', 'terms'].includes(slug)
  const layout = slug === 'statistics' ? 'stats wrap' : 'prose'
  return `<!doctype html>
<html lang="${locale}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <title>${title}</title>
  <meta name="description" content="${description}">${slug === '404' ? '\n  <meta name="robots" content="noindex">' : ''}
  <meta property="og:title" content="${title}">
  <meta property="og:description" content="${description}">
  <meta property="og:type" content="website">
  <meta property="og:image" content="https://tcggym.org/share.png">
  <meta property="og:image:alt" content="TCGgym. ${positioning} The desktop app during a game.">
  <link rel="icon" href="/tcggym.svg">
  <link rel="preload" href="/barlow-condensed.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="stylesheet" href="/style.css">
  <script defer src="/ui.js"></script>
  <script type="module" src="/downloads.js"></script>${body.includes('data-latest') ? '\n  <script defer src="/latest.js"></script>' : ''}
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
<header><div class="wrap">
  ${brand}
  <button id="menu" aria-controls="nav" aria-expanded="false" aria-label="Open menu">${icon('menu')}${icon('close')}</button>
  <nav id="nav" aria-label="Main">
    ${nav(['games', 'statistics', 'community', 'about', 'faq', 'support'])}
    <a href="${source}">GitHub ${icon('external')}</a>
  </nav>
  <button id="theme" aria-label="Change theme">${icon('moon')}${icon('sun')}</button>
  ${getApp}
</div></header>
<main id="main">
  ${slug ? `<div class="${layout}">${body}</div>` : body}
</main>
<footer><div class="wrap">
  <div>${brand}<p>${positioning}</p>
    <p>Created by <a href="https://karankochar.dev">Karan Kochar</a> with help from <a href="/contributors/">contributors</a>. Published by Solicia LLC.</p>
    <p>${legal ? policyEmailLink : emailLink} · <a href="${bugReport}">Report a bug on GitHub</a></p>
  </div>
  <nav aria-label="Footer">
    ${nav(['download', 'games'])}<a href="${source}">Source on GitHub</a>
    ${nav(['statistics','open-data','community','contributors','about','faq','support','privacy-summary','privacy','terms'])}
  </nav>
  <div class="legal"><span>Unofficial practice tool. Not affiliated with any card game publisher.${trademark ? ` ${trademark}` : ''}</span><span>© 2026 Solicia LLC · AGPL-3.0-or-later</span></div>
</div></footer>
</body></html>`
}
