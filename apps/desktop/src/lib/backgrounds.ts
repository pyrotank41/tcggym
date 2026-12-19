import type { TableBackground } from "../stores/settings.ts";

/**
 * Table backgrounds: all original, drawn here from colours and a tiny inline SVG pattern. No picture files, no third-party art.
 * Each preset has a palette for the light and for the dark theme. Text that sits straight on the background (the side-bar titles, the
 * hand labels, the strip between the halves) is drawn on a plate of the theme's surface colour, so it stays readable on any
 * background, including the player's own picture; `plateContrast` checks that with real numbers.
 */

export interface Palette {
  /** Gradient stops, top-left to bottom-right (also used to check contrast against the worst of them). */
  stops: string[];
  angle: number;
}
export interface Preset {
  id: Exclude<TableBackground, "custom">;
  label: string;
  light: Palette;
  dark: Palette;
  /** A very light inline SVG texture laid over the gradient (stroke colour only; opacity is in the SVG). */
  pattern?: (dark: boolean) => string;
}

const dots = (c: string) =>
  `<svg xmlns='http://www.w3.org/2000/svg' width='48' height='48'><circle cx='6' cy='6' r='1.4' fill='${c}' fill-opacity='.22'/><circle cx='30' cy='26' r='1' fill='${c}' fill-opacity='.16'/></svg>`;
const grid = (c: string) =>
  `<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'><path d='M32 0H0V32' fill='none' stroke='${c}' stroke-opacity='.09'/></svg>`;
const waves = (c: string) =>
  `<svg xmlns='http://www.w3.org/2000/svg' width='64' height='24'><path d='M0 12Q16 2 32 12T64 12' fill='none' stroke='${c}' stroke-opacity='.10' stroke-width='1.5'/></svg>`;

export const PRESETS: Preset[] = [
  { id: "midnight", label: "Midnight", light: { stops: [], angle: 0 }, dark: { stops: [], angle: 0 } },
  {
    id: "lavender",
    label: "Lavender dusk",
    light: { stops: ["#efe6fb", "#dccaf3", "#f2d8ea"], angle: 160 },
    dark: { stops: ["#2b2145", "#46346f", "#6b4a8f"], angle: 160 },
    pattern: (d) => dots(d ? "#ffffff" : "#6b4a8f"),
  },
  {
    id: "ocean",
    label: "Ocean",
    light: { stops: ["#e0f0fb", "#b9dcf3", "#8fc3e8"], angle: 170 },
    dark: { stops: ["#0b2545", "#13447a", "#1d6aa5"], angle: 170 },
    pattern: (d) => waves(d ? "#ffffff" : "#13447a"),
  },
  {
    id: "sunset",
    label: "Sunset",
    light: { stops: ["#ffe6d0", "#ffc9b0", "#f3a6b8"], angle: 175 },
    dark: { stops: ["#3a1a3f", "#7a2e57", "#b8483f"], angle: 175 },
  },
  {
    id: "paper",
    label: "Paper (light)",
    light: { stops: ["#f7f3ea", "#efe8d8"], angle: 160 },
    dark: { stops: ["#f3eee2", "#e6dec9"], angle: 160 },
    pattern: () => grid("#7a6a4a"),
  },
];

export const presetOf = (id: TableBackground): Preset | undefined => PRESETS.find((p) => p.id === id);

const svgUrl = (svg: string) => `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;

/** The CSS `background` layers for the backdrop (top layer first), or null for Midnight (the theme's own colour). */
export function backgroundLayers(id: TableBackground, dark: boolean, dim: number, image: string, glass = false): string | null {
  const d = Math.min(70, Math.max(0, Math.round(dim)));
  const shade = d > 0 ? `linear-gradient(rgba(0,0,0,${d / 100}),rgba(0,0,0,${d / 100}))` : null;
  if (id === "custom") {
    if (!image) return null;
    const safe = image.replace(/["\\\n\r]/g, "");
    return [shade, `url("${safe}") center / cover no-repeat`].filter(Boolean).join(",");
  }
  if (glass && id === "midnight") {
    const glow = dark ? ["#7650bb30", "#b7478414", "#47349838"] : ["#a68ce840", "#f5a7cd38", "#9886e540"];
    return [shade, `radial-gradient(ellipse at 18% 18%, ${glow[0]}, transparent 54%)`,
      `radial-gradient(ellipse at 92% 60%, ${glow[1]}, transparent 43%)`,
      `radial-gradient(ellipse at 46% 100%, ${glow[2]}, transparent 52%)`, "var(--bg)"].filter(Boolean).join(",");
  }
  const p = presetOf(id);
  if (!p || p.id === "midnight") return shade; // the theme colour shows through the shade
  const pal = dark ? p.dark : p.light;
  const grad = `linear-gradient(${pal.angle}deg,${pal.stops.join(",")})`;
  return [shade, p.pattern ? svgUrl(p.pattern(dark)) : null, grad].filter(Boolean).join(",");
}

// ---- Contrast (WCAG 2.x) ----
export type RGB = [number, number, number];
export function parseColor(c: string): RGB {
  const m = /^#([0-9a-f]{6})$/i.exec(c.trim());
  if (!m) throw new Error(`not a #rrggbb colour: ${c}`);
  const n = parseInt(m[1]!, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
const lin = (v: number) => {
  const s = v / 255;
  return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
};
export const luminance = ([r, g, b]: RGB) => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
export function contrast(a: RGB, b: RGB): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}
/** `top` laid over `bottom` at the given opacity (0..1). */
export const blend = (top: RGB, bottom: RGB, alpha: number): RGB => [0, 1, 2].map((i) => Math.round(top[i]! * alpha + bottom[i]! * (1 - alpha))) as RGB;

/** How solid the plate under page-level text is (a share of the theme's surface colour). Must match `--plate-alpha` in styles.css. */
export const PLATE_ALPHA = 0.9;

/** The colours text can end up on: every gradient stop, after the dim; for a picture of the player's, pure white and pure black too. */
export function worstBackdrops(id: TableBackground, dark: boolean, dim: number, themeBg: RGB): RGB[] {
  const base: RGB[] =
    id === "custom"
      ? [
          [255, 255, 255],
          [0, 0, 0],
        ]
      : id === "midnight"
        ? [themeBg]
        : (dark ? presetOf(id)!.dark : presetOf(id)!.light).stops.map(parseColor);
  return base.map((c) => blend([0, 0, 0], c, Math.min(70, Math.max(0, dim)) / 100));
}

/** Lowest contrast of a text colour on the plate, over every backdrop the preset can show. */
export function plateContrast(text: RGB, surface: RGB, backdrops: RGB[]): number {
  return Math.min(...backdrops.map((b) => contrast(text, blend(surface, b, PLATE_ALPHA))));
}

// ---- The player's own picture ----
export const MAX_IMAGE_BYTES = 5 * 1024 * 1024;
export type ImageKind = "png" | "jpeg" | "webp";

/** What a file really is, from its first bytes (the name and the claimed type are not trusted). */
export function sniffImage(b: Uint8Array): ImageKind | null {
  const at = (i: number, ...v: number[]) => v.every((x, k) => b[i + k] === x);
  if (b.length >= 8 && at(0, 0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a)) return "png";
  if (b.length >= 3 && at(0, 0xff, 0xd8, 0xff)) return "jpeg";
  if (b.length >= 12 && at(0, 0x52, 0x49, 0x46, 0x46) && at(8, 0x57, 0x45, 0x42, 0x50)) return "webp";
  return null;
}

export type ImageCheck = { ok: true; kind: ImageKind } | { ok: false; reason: string };
export function checkImage(b: Uint8Array): ImageCheck {
  if (b.length === 0) return { ok: false, reason: "That file is empty." };
  if (b.length > MAX_IMAGE_BYTES) return { ok: false, reason: "That picture is bigger than 5 MB. Choose a smaller one." };
  const kind = sniffImage(b);
  if (!kind) return { ok: false, reason: "Only png, jpeg and webp pictures can be used." };
  return { ok: true, kind };
}

export function toDataUrl(b: Uint8Array, kind: ImageKind): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return `data:image/${kind};base64,${btoa(s)}`;
}
