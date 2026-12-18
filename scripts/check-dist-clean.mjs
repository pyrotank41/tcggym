// Build check: the web build must never contain the dev harness or any private pack data.
// Run automatically after `npm run build:ui`; exits 1 and names the problem otherwise.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
// With `--web-local`, the engine .wasm, its loader name and the
// pack-loading URL are expected there; everything else (private names, card numbers, pack files) stays forbidden.
const webLocal = process.argv.includes("--web-local");
const argDir = process.argv.slice(2).find((a) => !a.startsWith("--"));
const dist = argDir ? path.resolve(argDir) : path.join(here, "..", "apps", "desktop", "dist");
const packRoot = process.env.TCGGYM_PRIVATE_PACKS || path.join(os.homedir(), "Library", "Application Support", "org.tcggym.desktop", "private-packs");

/** Text that must never appear in a build: the harness's own URLs, and anything that identifies a private pack. */
export function forbiddenNeedles(root, local = false) {
  const needles = local ? ["__dev_wasm", "webdev"] : ["__dev_packs", "__dev_wasm", "tcggym_wasm", "webdev"];
  try {
    for (const pack of fs.readdirSync(root, { withFileTypes: true })) {
      if (!pack.isDirectory()) continue;
      needles.push(pack.name);
      const cards = path.join(root, pack.name, "cards");
      const walk = (d) => {
        for (const e of fs.readdirSync(d, { withFileTypes: true })) {
          const p = path.join(d, e.name);
          if (e.isDirectory()) walk(p);
          else if (e.name.endsWith(".json")) needles.push(path.basename(e.name, ".json"));
        }
      };
      if (fs.existsSync(cards)) walk(cards);
    }
  } catch {
    /* no private packs on this machine: only the fixed needles apply */
  }
  return needles.filter((n) => n.length >= 6);
}

/** Card art and art addresses never belong in a build: tcggym hosts no art and ships no art source for any real game. */
const ART_TEMPLATE = /https?:\/\/[^\s"'`]*\{id\}/;
const ART_WORDS = ["art_source.json", "url_template"];
const IMAGE_URL = /https?:\/\/([a-z0-9.-]+)(?::\d+)?\/[^\s"'`<>)]*\.(?:png|jpe?g|webp)\b/gi;
/** Hosts that may appear next to an image name (our own fixtures and local servers). */
const FIXTURE_HOSTS = /(^|\.)(example\.invalid|localhost|127\.0\.0\.1)$/;

const PACK_FILES = new Set(["manifest.json", "ruleset.json", "__files.json", "NEEDS_BLOCK.txt"]);

export function scanDist(dir, needles, local = false) {
  const problems = [];
  const walk = (d) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) {
        if (e.name.toLowerCase() === "art" || e.name.toLowerCase() === "card-art") problems.push(`${path.relative(dir, p)}: an art folder is in the build`);
        walk(p);
      } else {
        if (PACK_FILES.has(e.name) || p.includes(`${path.sep}private-packs${path.sep}`)) problems.push(`${path.relative(dir, p)}: looks like pack data`);
        if (e.name.endsWith(".wasm") && !local) problems.push(`${path.relative(dir, p)}: a WebAssembly file is in the build`);
        const text = fs.readFileSync(p, "latin1");
        for (const n of needles) if (text.includes(n)) problems.push(`${path.relative(dir, p)}: contains "${n}"`);
        const rel = path.relative(dir, p);
        if (ART_TEMPLATE.test(text)) problems.push(`${rel}: contains a card art address (an address with {id})`);
        // The engine .wasm names the art file's fields in its own error messages; that is code, not data.
        if (!e.name.endsWith(".wasm")) for (const w of ART_WORDS) if (text.includes(w)) problems.push(`${rel}: mentions "${w}" (art sources belong to packs, not the build)`);
        for (const m of text.matchAll(IMAGE_URL)) if (!FIXTURE_HOSTS.test(m[1].toLowerCase())) problems.push(`${rel}: contains an image address on a real host (${m[1]})`);
      }
    }
  };
  walk(dir);
  return problems;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (!fs.existsSync(dist)) {
    console.error(`check-dist-clean: ${dist} does not exist (build first)`);
    process.exit(1);
  }
  const problems = scanDist(dist, forbiddenNeedles(packRoot, webLocal), webLocal);
  if (problems.length) {
    console.error("check-dist-clean: the build holds dev-harness or private-pack data:\n" + problems.join("\n"));
    process.exit(1);
  }
  console.log("check-dist-clean: OK, no private pack data in the build");
}
