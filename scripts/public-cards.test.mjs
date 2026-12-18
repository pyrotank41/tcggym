// Real One Piece card data lives in tcggym-onepiece-cards and the pictures in a private download.
// No shipped source may carry either. Set TCGGYM_CARD_REPO to a tcggym-onepiece-cards checkout to
// also check every card text line and every name + number pair from it.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, extname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
// Local build output and private folders that are never tracked, so never exported.
const skipped = [".git", "node_modules", "target", "dist", ".vite", "coverage", ".tools",
  "private-packs", "tcggym-private", "update-feed", ".idea", ".vscode"];
const real = String.raw`(?:(?:OP|ST|EB|PRB)\d{2}-\d{3}|P-\d{3})`;
const pictureFile = new RegExp(String.raw`^${real}(?:[_-][A-Za-z0-9]+)?\.(?:png|jpe?g|webp|gif|avif)$`, "i");
const cardObject = new RegExp(String.raw`["']?id["']?\s*:\s*["'](${real})["']`, "g");
const cardField = /["']?(?:text|effect|effects|effect_text|trigger_text)["']?\s*:/;
const MIN_LINE = 24;
// No exceptions: tests and comments use invented wording too, so any real card text line anywhere fails.

function* files(base, dir = "") {
  for (const item of readdirSync(join(base, dir), { withFileTypes: true })) {
    if (skipped.includes(item.name)) continue;
    const path = dir ? dir + "/" + item.name : item.name;
    if (path === "apps/desktop/src-tauri/gen") continue;
    if (item.isDirectory()) yield* files(base, path);
    else if (item.isFile()) yield path;
  }
}

function cardRepo(repo) {
  const cards = [];
  const walk = (dir) => {
    if (!existsSync(dir)) return;
    for (const item of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, item.name);
      if (item.isDirectory()) walk(path);
      else if (item.name.endsWith(".json")) cards.push(JSON.parse(readFileSync(path, "utf8")));
    }
  };
  walk(join(repo, "cards"));
  walk(join(repo, "beta", "cards"));
  // Index each text line of 24+ characters by its first 24 characters, as written and JSON-escaped.
  const lines = new Map();
  const names = new Map();
  for (const card of cards) {
    if (card.id === "DON") continue;
    names.set(card.id, card.name);
    for (const line of String(card.text ?? "").split("\n").map((s) => s.trim())) {
      for (const form of new Set([line, JSON.stringify(line).slice(1, -1)])) {
        if (form.length < MIN_LINE) continue;
        const key = form.slice(0, MIN_LINE);
        if (!lines.has(key)) lines.set(key, new Set());
        lines.get(key).add(form);
      }
    }
  }
  return { count: cards.length, lines, names };
}

export function scan(base, repo) {
  const problems = [];
  for (const path of files(base)) {
    if (path === "scripts/public-cards.test.mjs") continue;
    const name = basename(path);
    if (extname(name).toLowerCase() === ".tcgcards" || pictureFile.test(name) ||
      /^(?:cards\.tar|tcggym-onepiece-cards-v.*\.tar)$/.test(name)) {
      problems.push(path + ": card package or picture");
      continue;
    }
    if (statSync(join(base, path)).size > 16 * 1024 * 1024) continue;
    const text = readFileSync(join(base, path), "utf8");
    for (const match of text.matchAll(cardObject)) {
      const near = text.slice(Math.max(0, match.index - 1500), match.index + 1500);
      if (cardField.test(near)) problems.push(`${path}: card object ${match[1]}`);
    }
    if (!repo) continue;
    text.split("\n").forEach((line, index) => {
      for (let i = 0; i + MIN_LINE <= line.length; i++) {
        if (i > 0 && /[A-Za-z0-9]/.test(line[i - 1])) continue;
        const found = repo.lines.get(line.slice(i, i + MIN_LINE));
        if (!found || ![...found].some((cardLine) => line.startsWith(cardLine, i))) continue;
        problems.push(`${path}:${index + 1}: card text`);
        break;
      }
    });
    text.split("\n").forEach((line, index) => {
      for (const [number] of line.matchAll(new RegExp(real, "g"))) {
        const cardName = repo.names.get(number);
        if (cardName && line.includes(cardName)) problems.push(`${path}:${index + 1}: ${number} with its name`);
      }
    });
  }
  return problems;
}

test("the card check finds invented card data planted in a source tree", () => {
  const dir = mkdtempSync(join(process.env.TMPDIR || tmpdir(), "public-cards-"));
  try {
    const repo = join(dir, "repo");
    mkdirSync(join(repo, "cards", "OP99"), { recursive: true });
    mkdirSync(join(repo, "beta", "cards", "OP98"), { recursive: true });
    writeFileSync(join(repo, "cards", "OP99", "OP99-001.json"),
      JSON.stringify({ id: "OP99-001", name: "Invented Sailor", text: "[Invented] Shuffle a made-up pile twice.\nShort." }));
    writeFileSync(join(repo, "beta", "cards", "OP98", "OP98-002.json"),
      JSON.stringify({ id: "OP98-002", name: "Invented Cook", text: "Preview line long enough to \"count\" here.", status: "preview" }));
    const cards = cardRepo(repo);
    const tree = join(dir, "tree");
    mkdirSync(join(tree, "src"), { recursive: true });
    mkdirSync(join(tree, "node_modules"), { recursive: true });
    writeFileSync(join(tree, "src", "clean.ts"), 'const x = { id: "ZZ01-001", text: "Shuffle a made-up pile twice." };\nShort.\n');
    writeFileSync(join(tree, "node_modules", "ignored.json"), '{"id": "OP01-001", "text": "x"}');
    assert.deepEqual(scan(tree, cards), []);
    writeFileSync(join(tree, "src", "object.json"), '{\n  "effect": [],\n  "id": "OP01-001"\n}\n');
    writeFileSync(join(tree, "src", "literal.ts"), "export const c = { id: 'P-012', name: 'x', text: 'y' };\n");
    writeFileSync(join(tree, "src", "copy.rs"), 'let t = "[Invented] Shuffle a made-up pile twice.";\n');
    writeFileSync(join(tree, "src", "escaped.json"), '{"t": "Preview line long enough to \\"count\\" here."}\n');
    writeFileSync(join(tree, "src", "pair.md"), "OP99-001 Invented Sailor\nOP99-001 alone\n");
    writeFileSync(join(tree, "src", "onepiece.tcgcards"), "");
    writeFileSync(join(tree, "src", "EB01-001.webp"), "");
    assert.deepEqual(scan(tree, cards).sort(), [
      "src/EB01-001.webp: card package or picture",
      "src/copy.rs:1: card text",
      "src/escaped.json:1: card text",
      "src/literal.ts: card object P-012",
      "src/object.json: card object OP01-001",
      "src/onepiece.tcgcards: card package or picture",
      "src/pair.md:1: OP99-001 with its name",
    ]);
    assert.deepEqual(scan(tree, null).length, 4);
    // Rust tests and comments get no exception.
    mkdirSync(join(tree, "crates", "tcggym-op-import", "src"), { recursive: true });
    mkdirSync(join(tree, "crates", "tcggym-engine", "src"), { recursive: true });
    writeFileSync(join(tree, "crates", "tcggym-op-import", "src", "tests_x.rs"), 'let t = "[Invented] Shuffle a made-up pile twice.";\n');
    writeFileSync(join(tree, "crates", "tcggym-engine", "src", "tests_x.rs"), "// [Invented] Shuffle a made-up pile twice.\n");
    const found = scan(tree, cards).filter((p) => p.endsWith("card text")).sort();
    assert.deepEqual(found, ["crates/tcggym-engine/src/tests_x.rs:1: card text", "crates/tcggym-op-import/src/tests_x.rs:1: card text",
      "src/copy.rs:1: card text", "src/escaped.json:1: card text"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("folders the card check skips are never shipped", (t) => {
  if (!existsSync(join(root, ".git"))) return t.skip("not a Git checkout");
  let tracked;
  try {
    tracked = execFileSync("git", ["ls-files", "-z"], { cwd: root, encoding: "utf8", maxBuffer: 64 << 20 }).split("\0");
  } catch {
    return t.skip("Git unavailable");
  }
  const hidden = tracked.filter((path) => path.split("/").some((part) => skipped.includes(part)) ||
    path.startsWith("apps/desktop/src-tauri/gen/"));
  assert.deepEqual(hidden, []);
});

test("shipped sources carry no real card data or pictures", () => {
  const location = process.env.TCGGYM_CARD_REPO;
  const repo = location ? cardRepo(location) : null;
  if (repo) assert.ok(repo.count > 0, "TCGGYM_CARD_REPO has no cards/ folder");
  assert.deepEqual(scan(root, repo), []);
});
