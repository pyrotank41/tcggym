import assert from 'node:assert/strict'
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import { mkdtempSync, readFileSync, writeFileSync, rmSync, mkdirSync, copyFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { spawnSync } from 'node:child_process'
import test from 'node:test'

test('assemble a signed universal feed and reject stale versions, changed bytes and wrong keys', t => {
  const dir = mkdtempSync(join(tmpdir(), 'release-test-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const files = join(dir, 'downloads')
  mkdirSync(files)
  const conf = 'apps/desktop/src-tauri/tauri.conf.json'
  for (const path of ['apps/desktop/src-tauri', 'crates/tcggym-app']) mkdirSync(join(dir, path), { recursive: true })
  for (const path of ['package.json', 'apps/desktop/package.json', 'Cargo.toml', 'RELEASE_NOTES.md', 'crates/tcggym-app/onepiece.json']) {
    copyFileSync(path, join(dir, path))
  }
  const config = JSON.parse(readFileSync(conf))
  const { version } = config
  const { publicKey, privateKey } = generateKeyPairSync('ed25519')
  const b64 = data => Buffer.from(data).toString('base64')
  const id = Buffer.from('12345678')
  const publicBytes = publicKey.export({ type: 'spki', format: 'der' }).subarray(-32)
  config.plugins.updater.pubkey = b64('untrusted comment: test\n' + b64(Buffer.concat([Buffer.from('Ed'), id, publicBytes])))
  writeFileSync(join(dir, conf), JSON.stringify(config))
  function seal(name, v = version, key = privateKey) {
    const file = join(files, name)
    const digest = createHash('blake2b512').update(readFileSync(file)).digest()
    const signature = sign(null, digest, key)
    const comment = 'version:' + v
    const global = sign(null, Buffer.concat([signature, Buffer.from(comment)]), key)
    writeFileSync(file + '.sig', b64(['untrusted comment: test', b64(Buffer.concat([Buffer.from('ED'), id, signature])),
      'trusted comment: ' + comment, b64(global)].join('\n')))
  }
  const run = (cmd, tag = 'v' + version) => spawnSync(process.execPath,
    [resolve('scripts/release.mjs'), cmd, files, tag], { cwd: dir, encoding: 'utf8' })
  const mac = 'TCGgym.app.tar.gz'
  const win = 'TCGgym-windows-x64-setup.exe'
  for (const name of [mac, win, 'TCGgym-mac-universal.zip']) writeFileSync(join(files, name), name)
  // Without the disk image the release is incomplete.
  seal(mac)
  seal(win)
  assert.notEqual(run('assemble').status, 0)
  writeFileSync(join(files, 'TCGgym-mac-universal.dmg'), 'dmg')
  seal(mac)
  seal(win, '0.0.1')
  assert.notEqual(run('assemble').status, 0)
  seal(win)
  assert.notEqual(run('assemble', 'v0.0.1').status, 0)
  assert.equal(run('assemble').status, 0)
  seal('latest.json')
  const platforms = JSON.parse(readFileSync(join(files, 'latest.json'))).platforms
  assert.deepEqual(platforms['darwin-aarch64'], platforms['darwin-x86_64'])
  assert.ok(platforms['windows-x86_64'].url.endsWith('/' + win))
  assert.equal(run('verify').status, 0)
  seal('latest.json', version, generateKeyPairSync('ed25519').privateKey)
  assert.notEqual(run('verify').status, 0)
  seal('latest.json')
  writeFileSync(join(files, mac), 'damaged')
  assert.notEqual(run('verify').status, 0)
  // The app keeps its TCGgym name and the identifier its saved data lives under.
  assert.equal(run('check').status, 0)
  for (const change of [{ productName: 'tcggym' }, { identifier: 'org.tcggym.app' }, { mainBinaryName: 'TCGgym' },
    { bundle: { ...config.bundle, resources: ['onepiece.tar'] } },
    { bundle: { ...config.bundle, externalBin: ['game-loader'] } }]) {
    writeFileSync(join(dir, conf), JSON.stringify({ ...config, ...change }))
    assert.notEqual(run('check').status, 0, JSON.stringify(change))
  }
})

// Tauri takes every drag for itself unless a window says no, and the page then never sees a card being dropped.
// scripts/window-drag.mjs checks the same thing with a real mouse in the built app.
test('every window lets the page handle dragged cards', () => {
  const { app } = JSON.parse(readFileSync('apps/desktop/src-tauri/tauri.conf.json'))
  assert.ok(app.windows.length)
  for (const window of app.windows) assert.equal(window.dragDropEnabled, false, `window "${window.label}"`)
})
