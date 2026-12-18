// Check the shipped sources, including JSX text, accessibility labels, native
// errors, pack data and wire names. No dependency on Git in source archives.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const forbidden = /(?:^|[^a-z0-9])(?:ai|bots?|coach(?:es|ing|ed)?|trained|training|models?|inference|brains?|machine[\s_-]+learning)(?=$|[^a-z0-9])/i;
function containsTerm(text) {
  const words = text.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/([A-Z])([A-Z][a-z])/g, "$1 $2");
  return forbidden.test(words);
}

test("match whole words and identifier components without matching ordinary words", () => {
  for (const example of ["Play vs AI", "botMove", "is_ai", "hasBotSeat", "random_bot.rs", "AiLevel", "training.ts", "machineLearning"]) {
    assert.ok(containsTerm(example), example);
  }
  for (const example of ["both", "bottom", "email", "chair", "constraint", "program", "Bandai"]) {
    assert.ok(!containsTerm(example), example);
  }
});

function* sources(dir = "") {
  for (const item of readdirSync(join(root, dir), { withFileTypes: true })) {
    if ([".git", "node_modules", "target", "dist", ".vite", "coverage", ".tools",
      "private-packs", "tcggym-private", "update-feed", ".idea", ".vscode"].includes(item.name)) continue;
    const path = dir ? dir + "/" + item.name : item.name;
    if (path === "apps/desktop/src-tauri/gen") continue;
    if (item.isDirectory()) yield* sources(path);
    else if (item.isFile()) yield path;
  }
}

// These exact fragments are input data for local disk migration, never labels.
function withoutOldKeys(path, line) {
  if (path === "apps/desktop/src/lib/localStorageUpgrade.ts") {
    return line.replace('["training", "allowUndo"]', "").replace('["botDelayMs", "programDelayMs"]', "")
      .replace('mode === "ai"', "").replace('pack, version, "ai"', "");
  }
  if (path === "apps/desktop/src-tauri/src/hub_disk.rs") {
    return line.replace('mode == "ai"', "").replace('["mode"] = json!("ai")', "");
  }
  if (path === "apps/desktop/src/stores/stores.test.ts") {
    return line.replace("training: true, botDelayMs: 720", "").replace(/not\.toHaveProperty\("(training|botDelayMs)"\)/, "");
  }
  return line;
}

test("public source filenames and application text use person and program terminology", () => {
  const problems = [];
  for (const path of sources()) {
    // The release check also covers documentation filenames.
    if (path.endsWith(".md") && process.env.npm_lifecycle_event !== "check:public") continue;
    if (containsTerm(path)) problems.push(path);
    if (!/\.(?:[cm]?[jt]sx?|rs|html|css|svg|toml|txt|json|sql|py|sh|ya?ml)$/.test(path) ||
        path.endsWith("-LICENSE.txt") || path.endsWith("package-lock.json") || path === "scripts/public-language.test.mjs") continue;
    const lines = readFileSync(join(root, path), "utf8").split("\n");
    lines.forEach((line, index) => {
      // The website guard must spell out the words it rejects in built pages.
      if (path === "site/tests/build.test.mjs" && /^\s*const banned = \/.*\/i$/.test(line)) return;
      if (containsTerm(withoutOldKeys(path, line))) problems.push(path + ":" + (index + 1));
    });
  }
  assert.deepEqual(problems, []);
});
