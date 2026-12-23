// Drags a card-like button onto a target with the real mouse, inside the built Windows app.
// Usage: node scripts/window-drag.mjs path/to/tcggym-desktop.exe [screenshot.png]
//
// The operating system runs a drag through the app window, which can keep it from the page (Tauri does by default).
// Events made up by a page test never take that route, so they pass even when no card can be dropped.
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const [exe, picture] = process.argv.slice(2)
assert.ok(exe && process.platform === 'win32', 'usage on Windows: window-drag.mjs APP.exe [screenshot.png]')
const port = 9333
const sleep = ms => new Promise(done => setTimeout(done, ms))

// A made-up card and a place to drop it, on top of whatever the app shows, open dialogs included.
const probe = `(() => {
  const box = document.createElement('dialog')
  box.style.cssText = 'position:fixed;inset:0;width:100vw;height:100vh;max-width:none;max-height:none;margin:0;border:0;background:#222;display:flex;gap:120px;padding:120px 60px'
  box.innerHTML = '<button draggable="true" style="width:120px;height:160px">card</button><div style="width:160px;height:160px;background:#4a8">drop here</div>'
  document.body.append(box)
  box.showModal()
  // Anything the app opens from now on would cover the card.
  HTMLDialogElement.prototype.showModal = () => {}
  const [card, target] = box.children, seen = window.dragSeen = {}
  for (const name of ['pointerdown', 'dragstart', 'dragover', 'drop', 'dragend']) document.addEventListener(name, event => {
    seen[name] ??= event.target === card ? 'card' : event.target === target ? 'target' : 'elsewhere'
    if (event.target === target) { seen[name] = 'target'; event.preventDefault() }
    if (name === 'dragstart') event.dataTransfer.setData('text/plain', 'card')
    if (name === 'drop') seen.data = event.dataTransfer.getData('text/plain')
  }, true)
  const middle = element => {
    const r = element.getBoundingClientRect()
    return [screenX + r.x + r.width / 2, screenY + outerHeight - innerHeight + r.y + r.height / 2].map(n => Math.round(n * devicePixelRatio))
  }
  return [...middle(card), ...middle(target)]
})()`

const mouse = `param([int]$id, [int]$x1, [int]$y1, [int]$x2, [int]$y2, [string]$picture)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Runtime.InteropServices;
public class Win {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint flags);
}
'@
[void][Win]::SetProcessDPIAware()
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
# On top of any console, without moving or resizing it.
[void][Win]::SetWindowPos((Get-Process -Id $id).MainWindowHandle, [IntPtr](-1), 0, 0, 0, 0, 3)
$screen = [System.Windows.Forms.SystemInformation]::PrimaryMonitorSize
function Glide($x, $y) {
  [Win]::mouse_event(0x8001, [int]($x * 65535 / ($screen.Width - 1)), [int]($y * 65535 / ($screen.Height - 1)), 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 30
}
Glide $x1 $y1; Start-Sleep -Milliseconds 300
[Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 150
foreach ($i in 1..25) { Glide ([int]($x1 + ($x2 - $x1) * $i / 25)) ([int]($y1 + ($y2 - $y1) * $i / 25)) }
Start-Sleep -Milliseconds 300
if ($picture) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $image = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($image).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $image.Save($picture)
}
[Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 500
`

const app = spawn(resolve(exe), { stdio: 'ignore', env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` } })
let page
try {
  for (let i = 0; !page && i < 60; i++) {
    await sleep(1000)
    assert.equal(app.exitCode, null, 'The app closed by itself')
    page = await fetch(`http://127.0.0.1:${port}/json`).then(r => r.json(), () => []).then(all => all.find(t => t.type === 'page' && t.url.includes('tauri')))
  }
  assert.ok(page, 'The app window did not answer')
  const socket = new WebSocket(page.webSocketDebuggerUrl)
  await new Promise((done, fail) => { socket.onopen = done; socket.onerror = fail })
  let id = 0
  const evaluate = expression => new Promise((done, fail) => {
    const n = ++id
    socket.addEventListener('message', function answer({ data }) {
      const { id: from, result } = JSON.parse(data)
      if (from !== n) return
      socket.removeEventListener('message', answer)
      result?.exceptionDetails ? fail(new Error(JSON.stringify(result.exceptionDetails))) : done(result.result.value)
    })
    socket.send(JSON.stringify({ id: n, method: 'Runtime.evaluate', params: { expression, returnByValue: true } }))
  })
  for (let i = 0; i < 30 && !await evaluate(`!!document.querySelector('#root > *')`); i++) await sleep(1000)
  await sleep(1000)

  const points = await evaluate(probe)
  const script = join(mkdtempSync(join(tmpdir(), 'drag-')), 'mouse.ps1')
  writeFileSync(script, mouse)
  const run = spawnSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, app.pid, ...points, ...(picture ? [resolve(picture)] : [])].map(String),
    { encoding: 'utf8', timeout: 60_000 })
  assert.equal(run.status, 0, run.stderr || String(run.error))
  const seen = await evaluate('window.dragSeen')
  console.log('The page saw:', seen)
  assert.equal(seen.pointerdown, 'card', 'The mouse missed the card, so this run says nothing about dragging')
  assert.equal(seen.dragstart, 'card', 'The drag did not start')
  assert.equal(seen.dragover, 'target', 'The app window kept the drag from the page: cards cannot be dragged')
  assert.equal(seen.drop, 'target', 'The app window kept the drop from the page: cards cannot be dropped')
  assert.equal(seen.data, 'card')
  console.log('A card can be dragged and dropped in the app window.')
  socket.close()
} finally {
  app.kill()
}
