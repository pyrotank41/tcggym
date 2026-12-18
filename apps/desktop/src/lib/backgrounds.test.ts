import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { PLATE_ALPHA, PRESETS, backgroundLayers, checkImage, contrast, parseColor, plateContrast, sniffImage, toDataUrl, worstBackdrops, MAX_IMAGE_BYTES } from "./backgrounds.ts";
import { TABLE_BACKGROUNDS } from "../stores/settings.ts";

const css = readFileSync(resolve(process.cwd(), "src/styles.css"), "utf8");
/** A custom property of the first block that starts with `selector {`. */
function vars(selector: string): Record<string, string> {
  const start = css.indexOf(`${selector} {`);
  const block = css.slice(start, css.indexOf("}", start));
  return Object.fromEntries([...block.matchAll(/--([\w-]+):\s*(#[0-9a-fA-F]{6})/g)].map((m) => [m[1]!, m[2]!]));
}
const THEMES = { light: vars(":root"), dark: vars(':root[data-theme="dark"]') } as const;

describe("background presets", () => {
  it("are original generated drawings: no external pictures, no green", () => {
    for (const p of PRESETS)
      for (const dark of [false, true]) {
        const layers = backgroundLayers(p.id, dark, 0, "") ?? "";
        expect(layers).not.toMatch(/https?:|\.png|\.jpe?g|\.webp/);
        for (const hex of [...p.light.stops, ...p.dark.stops]) {
          const [r, g, b] = parseColor(hex);
          expect(g > r + 25 && g > b + 25).toBe(false); // green-dominant
        }
      }
    expect(PRESETS.map((p) => p.id)).toEqual(["midnight", "lavender", "ocean", "sunset", "paper"]);
    expect(TABLE_BACKGROUNDS).toContain("custom");
  });
  it("Midnight draws nothing of its own (the theme colour shows); dimming only adds a shade", () => {
    expect(backgroundLayers("midnight", true, 0, "")).toBeNull();
    expect(backgroundLayers("midnight", true, 40, "")).toContain("rgba(0,0,0,0.4)");
    expect(backgroundLayers("ocean", false, 0, "")).toContain("linear-gradient(");
    expect(backgroundLayers("ocean", false, 70, "")!.startsWith("linear-gradient(rgba(0,0,0,0.7)")).toBe(true);
    expect(backgroundLayers("ocean", false, 999, "")).toContain("0.7"); // capped at 70
  });
});

describe("text contrast on every background", () => {
  it("the plate matches the stylesheet", () => {
    expect(css).toContain(`--plate-alpha: ${PLATE_ALPHA * 100}%`);
  });
  for (const theme of ["light", "dark"] as const)
    for (const id of TABLE_BACKGROUNDS)
      for (const dim of [0, 35, 70]) {
        it(`${id} in the ${theme} theme at dim ${dim}: side-bar text and labels reach 4.5:1`, () => {
          const v = THEMES[theme];
          const backs = worstBackdrops(id, theme === "dark", dim, parseColor(v["bg"]!));
          expect(plateContrast(parseColor(v["text"]!), parseColor(v["surface"]!), backs)).toBeGreaterThanOrEqual(4.5);
          expect(plateContrast(parseColor(v["muted"]!), parseColor(v["surface"]!), backs)).toBeGreaterThanOrEqual(4.5);
        });
      }
  for (const theme of ["light", "dark"] as const)
    it(`zone labels on the mat (${theme} theme) reach 4.5:1`, () => {
      const v = THEMES[theme];
      for (const mat of ["mat", "mat-me"]) {
        const under = parseColor(v[mat]!);
        // .z-label span is drawn in the theme's muted colour, at full strength (subtle by size and weight, not by fading)
        expect(contrast(parseColor(v["muted"]!), under)).toBeGreaterThanOrEqual(4.5);
      }
    });
});

const bytes = (...v: number[]) => Uint8Array.from([...v, ...new Array(32).fill(0)]);
describe("own background picture checks", () => {
  const PNG = bytes(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a);
  const JPG = bytes(0xff, 0xd8, 0xff, 0xe0);
  const WEBP = bytes(0x52, 0x49, 0x46, 0x46, 1, 2, 3, 4, 0x57, 0x45, 0x42, 0x50);
  it("accepts png, jpeg and webp by their first bytes", () => {
    expect(sniffImage(PNG)).toBe("png");
    expect(sniffImage(JPG)).toBe("jpeg");
    expect(sniffImage(WEBP)).toBe("webp");
    expect(checkImage(PNG)).toEqual({ ok: true, kind: "png" });
  });
  it("refuses everything else, however it is named: gif, svg, html, exe, a RIFF wave, empty, too big", () => {
    const text = (t: string) => new TextEncoder().encode(t);
    for (const b of [text("GIF89a......"), text("<svg xmlns='http://www.w3.org/2000/svg'/>"), text("<html></html>"), bytes(0x4d, 0x5a, 0x90), bytes(0x52, 0x49, 0x46, 0x46, 1, 2, 3, 4, 0x57, 0x41, 0x56, 0x45), new Uint8Array(0)]) {
      const r = checkImage(b);
      expect(r.ok).toBe(false);
    }
    const big = new Uint8Array(MAX_IMAGE_BYTES + 1);
    big.set(PNG);
    const r = checkImage(big);
    expect(r.ok).toBe(false);
    expect(!r.ok && r.reason).toMatch(/5 MB/);
    const edge = new Uint8Array(MAX_IMAGE_BYTES);
    edge.set(PNG);
    expect(checkImage(edge).ok).toBe(true);
  });
  it("becomes a local data URL, which the backdrop uses as a cover picture", () => {
    const url = toDataUrl(PNG, "png");
    expect(url.startsWith("data:image/png;base64,")).toBe(true);
    const layers = backgroundLayers("custom", true, 30, url)!;
    expect(layers).toContain(`url("${url}") center / cover no-repeat`);
    expect(backgroundLayers("custom", true, 30, "")).toBeNull();
    expect(backgroundLayers("custom", true, 0, 'x"); background:url(http://evil/a')).not.toContain('"); background');
  });
});
