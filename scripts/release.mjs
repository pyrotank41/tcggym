// Release checks use only Node's standard library. Run from the repository root.
import assert from 'node:assert/strict'
import { createHash, createPublicKey, verify } from 'node:crypto'
import { readFileSync, writeFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { release as site } from '../site/config.mjs'

const [command, dir, tag] = process.argv.slice(2)
const json = path => JSON.parse(readFileSync(path, 'utf8'))
const { version } = json('package.json')
const config = json('apps/desktop/src-tauri/tauri.conf.json')
const updater = config.plugins.updater
const pin = json('crates/tcggym-app/onepiece.json')
const root = 'https://github.com/pyrotank41/tcggym/releases'
const game = 'https://github.com/pyrotank41/tcggym-onepiece'
const notes = readFileSync('RELEASE_NOTES.md', 'utf8').trim()
const hash = (algorithm, data) => createHash(algorithm).update(data).digest()
const decode = text => Buffer.from(text, 'base64')
const lines = text => decode(text).toString('utf8').trim().split(/\r?\n/)
const publicBytes = decode(lines(updater.pubkey)[1])
assert.equal(publicBytes.length, 42)
const key = createPublicKey({
  key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), publicBytes.subarray(10)]),
  format: 'der', type: 'spki',
})

// Verify both Minisign signatures and the version in the authenticated comment.
// A matching public key alone does not bind the payload to this release.
function verifySigned(data, encoded, expected) {
  const [, file, trusted, global] = lines(encoded)
  const bytes = decode(file)
  assert.equal(bytes.length, 74)
  assert.equal(bytes.subarray(0, 2).toString(), 'ED')
  assert.ok(bytes.subarray(2, 10).equals(publicBytes.subarray(2, 10)), 'Wrong signing key')
  assert.ok(trusted.startsWith('trusted comment: '))
  const comment = trusted.slice('trusted comment: '.length)
  assert.deepEqual(comment.split(/\s+/).filter(s => s.startsWith('version:')), ['version:' + expected])
  const signature = bytes.subarray(10)
  assert.ok(verify(null, Buffer.concat([signature, Buffer.from(comment)]), key, decode(global)), 'Invalid signed comment')
  assert.ok(verify(null, hash('blake2b512', data), key, signature), 'Invalid file signature')
}
function signedFile(name, expected) {
  const path = join(dir, name)
  const signature = readFileSync(path + '.sig', 'utf8').trim()
  verifySigned(readFileSync(path), signature, expected)
  return signature
}

assert.match(version, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/)
assert.equal(tag, 'v' + version, 'Tag must match package.json')
assert.equal(config.version, version)
// The app is TCGgym.app with the TCGgym name. Saved data, web storage and the sign-in keychain entry
// follow the identifier, and the Mac and Windows executable is tcggym-desktop: keep both.
assert.equal(config.productName, 'TCGgym')
assert.equal(config.identifier, 'org.tcggym.desktop')
assert.equal(config.mainBinaryName ?? 'tcggym-desktop', 'tcggym-desktop')
assert.ok(!('version' in site), 'The website reads the version from GitHub')
assert.equal(site.latest, root + '/latest')
assert.equal(site.mac.signedAndNotarized, true)
assert.equal(site.mac.asset, 'TCGgym-mac-universal.dmg')
assert.equal(site.windows.asset, 'TCGgym-windows-x64-setup.exe')
assert.equal(site.mac.url, site.latest + '/download/' + site.mac.asset)
assert.equal(site.windows.url, site.latest + '/download/' + site.windows.asset)
assert.equal(json('apps/desktop/package.json').version, version)
assert.equal(readFileSync('Cargo.toml', 'utf8').match(/^version = "([^"]+)"/m)?.[1], version)
assert.equal(updater.requireSignedVersion, true)
assert.equal(updater.dangerousInsecureTransportProtocol, false)
assert.equal(config.bundle.createUpdaterArtifacts, true)
// Desktop games install as signed releases; no extra files or sidecars may bypass that path.
assert.deepEqual(config.bundle.resources ?? [], [], 'Desktop must not bundle game resources')
assert.deepEqual(config.bundle.externalBin ?? [], [], 'Unexpected desktop sidecar')
assert.deepEqual(updater.endpoints, [root + '/latest/download/latest.json'])
assert.ok(notes.startsWith('# TCGgym ' + version + '\n'))
const tar = 'tcggym-onepiece-v' + pin.version + '.tar'
assert.equal(pin.repo, game)
assert.equal(pin.url, game + '/releases/download/v' + pin.version + '/' + tar)
assert.equal(pin.feed, game + '/releases/latest/download/onepiece.json')
assert.equal(pin.beta_feed, game + '/releases/download/beta/onepiece-beta.json')

if (command === 'rules') {
  signedFile(tar, pin.version)
  const { payload, signature } = json(join(dir, 'onepiece.json'))
  verifySigned(Buffer.from(payload), signature, pin.version)
  const release = JSON.parse(payload)
  assert.equal(release.version, pin.version)
  assert.equal(release.id, pin.id)
  assert.equal(release.url, pin.url)
  assert.equal(release.sha256, pin.sha256)
  assert.equal(hash('sha256', readFileSync(join(dir, tar))).toString('hex'), pin.sha256)
  assert.equal(readFileSync(join(dir, tar + '.sha256'), 'utf8').trim(), pin.sha256 + '  ' + tar)
  console.log('Verified One Piece ' + pin.version + ' archive, checksum and signed feed')
} else if (command === 'assemble' || command === 'verify') {
  const mac = 'TCGgym.app.tar.gz'
  const win = 'TCGgym-windows-x64-setup.exe'
  // The Mac disk image (drag to Applications) and zip are downloads only; the updater uses mac.
  const assets = ['TCGgym-mac-universal.dmg', 'TCGgym-mac-universal.zip', mac, mac + '.sig', win, win + '.sig']
  if (command === 'verify') assets.push('latest.json', 'latest.json.sig')
  assert.deepEqual(readdirSync(dir).sort(), assets.sort(), 'Unexpected release files')
  const entry = name => ({
    signature: signedFile(name, version),
    url: root + '/download/' + tag + '/' + name,
  })
  const universal = entry(mac)
  const platforms = { 'darwin-aarch64': universal, 'darwin-x86_64': universal, 'windows-x86_64': entry(win) }
  const path = join(dir, 'latest.json')
  const body = { version, notes, platforms }
  if (command === 'assemble') {
    writeFileSync(path, JSON.stringify(body, null, 2) + '\n', { flag: 'wx' })
  } else {
    signedFile('latest.json', version)
    assert.deepEqual(json(path), body)
    console.log('Verified version-bound platform signatures and latest.json')
  }
} else {
  assert.equal(command, 'check')
  console.log('Release configuration verified for ' + tag)
}
