import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { version } from "../../package.json";
import { LINKS } from "./links.ts";

describe("links the app may open", () => {
  it("match the native allowlist exactly, so every listed page opens and nothing else is listed", () => {
    const rust = readFileSync(resolve(process.cwd(), "src-tauri/src/links.rs"), "utf8");
    const list = rust.slice(rust.indexOf("ALLOWED"), rust.indexOf("];"))
      .replace(/",\s*env!\("CARGO_PKG_VERSION"\),\s*"/g, version);
    const native = [...list.matchAll(/"(https:[^"]+)"/g)].map((m) => m[1]).sort();
    expect(Object.values(LINKS).sort()).toEqual(native);
  });
});
