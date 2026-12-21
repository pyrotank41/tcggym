// Check the actual release executable and every extra file before signing/packaging.
// Publisher metadata is expected in code; rule payloads and game archives are not.
import assert from 'node:assert/strict'
import { readFileSync, readdirSync, lstatSync } from 'node:fs'
import { join, basename } from 'node:path'
import { fileURLToPath } from 'node:url'

export function checkDesktopPackage(root) {
  const problems = []
  function walk(file) {
    const info = lstatSync(file)
    if (info.isSymbolicLink()) {
      problems.push(`${file}: unexpected package symlink`)
      return
    }
    if (info.isDirectory()) {
      for (const name of readdirSync(file)) walk(join(file, name))
      return
    }
    if (/\.(?:tar|tcgpack|tcgcards|wasm)$/i.test(file) ||
        /^(?:manifest|ruleset|__files)\.json$/i.test(basename(file))) {
      problems.push(`${file}: game payload in desktop package`)
    }
    const bytes = readFileSync(file)
    const text = bytes.toString('latin1').replaceAll('\\"', '"')
    if (/"id"\s*:\s*"onepiece-core"/.test(text)) problems.push(`${file}: embedded One Piece rules object`)
    // Stable payload markers, distinct from the publisher ID/feed/digest metadata.
    for (const marker of ['Written from the publisher\'s comprehensive rules, version 1.2.1']) {
      if (bytes.includes(Buffer.from(marker))) problems.push(`${file}: embedded rules marker ${marker}`)
    }
  }
  walk(root)
  return problems
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  assert.ok(process.argv[2], 'Usage: node scripts/check-desktop-package.mjs app-or-executable')
  const problems = checkDesktopPackage(process.argv[2])
  assert.deepEqual(problems, [], problems.join('\n'))
  console.log('Desktop package checked: no game payload or embedded rules markers')
}
