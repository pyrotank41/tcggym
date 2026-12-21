import { cpSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { release } from './config.mjs'
import { validateRelease, verifyRelease } from './src/release.mjs'
import { renderPages } from './src/pages.mjs'
import { landscape } from './src/landscape.mjs'
import { generate, publicSummary, toCsv } from './data/sample.mjs'
import { eligible, summarize } from './public/statistics.js'

const available = process.argv.includes('--verify-downloads') ? await verifyRelease(release) : validateRelease(release)
rmSync('dist', {recursive:true, force:true})
cpSync('public','dist',{recursive:true})
writeFileSync('dist/landscape.svg', landscape())
const samples = eligible(generate())
const pages = renderPages(summarize(samples), available)
for (const [slug, page] of Object.entries(pages)) {
  if (slug === '404') { writeFileSync('dist/404.html', page); continue }
  mkdirSync('dist/' + slug,{recursive:true})
  writeFileSync(`dist/${slug}/index.html`, page)
}
const summaries = samples.map(publicSummary)
writeFileSync('dist/dashboard-sample.json', JSON.stringify(samples))
writeFileSync('dist/tcggym-sample-games.json', JSON.stringify(summaries))
writeFileSync('dist/tcggym-sample-games.csv', toCsv(summaries))
console.log(`Built ${Object.keys(pages).length} pages in dist/`)

// Opt in only after verifying the signed application identifier.
if (process.env.TCGGYM_APP_ID_PREFIX) {
  const { association } = await import('./src/association.mjs')
  mkdirSync('dist/.well-known', { recursive: true })
  writeFileSync('dist/.well-known/apple-app-site-association', JSON.stringify(association(process.env.TCGGYM_APP_ID_PREFIX)))
}
