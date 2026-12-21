// Run with `node --test scripts/check-dist-clean.test.mjs` (part of `npm test`).
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { scanDist } from "./check-dist-clean.mjs";

function build(files) {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "dist-guard-"));
  for (const [name, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(d, name)), { recursive: true });
    fs.writeFileSync(path.join(d, name), text);
  }
  return d;
}

test("a plain build is clean", () => {
  const d = build({ "index.html": "<html>hi https://example.invalid/cards/{id}.png is not here</html>".replace("{id}", "x"), "assets/app.js": "console.log(1)" });
  assert.deepEqual(scanDist(d, []), []);
});

test("an art folder or card-art folder fails the build", () => {
  assert.ok(scanDist(build({ "art/FIX-001.png": "x" }), []).some((p) => p.includes("art folder")));
  assert.ok(scanDist(build({ "assets/card-art/a.webp": "x" }), []).some((p) => p.includes("art folder")));
});

test("an art address with {id} fails the build, on any host", () => {
  const p = scanDist(build({ "assets/app.js": 'const u="https://img.real-host.test/cards/{id}.png"' }), []);
  assert.ok(p.some((x) => x.includes("art address")), p.join("\n"));
});

test("an image address on a real host fails; fixture hosts are allowed", () => {
  assert.ok(scanDist(build({ "assets/app.js": 'x="https://cdn.real-host.test/a/b/c.jpg"' }), []).some((x) => x.includes("real host")));
  assert.deepEqual(scanDist(build({ "assets/app.js": 'x="https://img.example.invalid/a.png"; y="http://127.0.0.1:8080/a.webp"' }), []), []);
});

test("an art source file name fails the build", () => {
  assert.ok(scanDist(build({ "assets/app.js": 'read("ruleset/art_source.json")' }), []).length > 0);
});

test("desktop packages reject game resources and embedded rules but allow publisher metadata", async () => {
  const { checkDesktopPackage } = await import('./check-desktop-package.mjs');
  assert.deepEqual(checkDesktopPackage(build({ 'Contents/MacOS/app': 'onepiece-ruleset onepiece.json bundled_sha256 ruleset/ruleset.json ruleset/card_face.json' })), []);
  for (const files of [
    { 'Contents/Resources/game.tar': 'archive' },
    { 'Contents/Resources/game/manifest.json': '{}' },
    { 'Contents/MacOS/app': 'binary\0{"id": "onepiece-core"}\0embedded' },
  ]) assert.ok(checkDesktopPackage(build(files)).length > 0);
});
