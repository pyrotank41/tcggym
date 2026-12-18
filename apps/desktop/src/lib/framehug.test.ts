import type { BoardLayout } from "@tcggym/engine-client";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { BEHIND_OFFSET, INSET, PAD, computeHalf, pageGeometry } from "./board.ts";
import { contrast, parseColor } from "./backgrounds.ts";

const real: BoardLayout = JSON.parse(readFileSync(resolve(process.cwd(), "../../tests/fixtures/onepiece/ruleset/layout.json"), "utf8"));
const css = readFileSync(resolve(process.cwd(), "src/styles.css"), "utf8");
const counts = { life: 5, character: 5, "cost-area": 10, leader: 1, stage: 1, deck: 1, trash: 1, "don-deck": 1 };
const WINDOWS: [number, number][] = [[1440, 900], [1280, 800], [1100, 720]];

function half(w: number, h: number, flip = false) {
  const p = pageGeometry(real, w, h);
  const iw = p.halfW - 2 - 2 * PAD;
  const ih = p.halfH - 2 - 2 * PAD;
  return { iw, ih, g: computeHalf(real, iw, ih, flip, counts, { "cost-area": 10, character: 5 }, "leader") };
}

describe("piles and stacks draw a frame that hugs their cards; nothing moves", () => {
  for (const [w, h] of WINDOWS)
    for (const flip of [false, true])
      it(`${w}x${h}${flip ? " (far half)" : ""}`, () => {
        const { iw, g } = half(w, h, flip);
        // Leader: card plus the room of the attached card behind it, plus INSET each side; centred exactly on the mat.
        const l = g.zones.get("leader")!;
        const cardW = l.slots[0]!.box.w;
        const room = Math.max(3, Math.round(BEHIND_OFFSET * cardW));
        expect(l.frame.w).toBeLessThanOrEqual(cardW + 2 * INSET + 1); // just the card and a small margin
        expect(l.frameAttached.w).toBeLessThanOrEqual(cardW + 2 * (INSET + room) + 3); // with an attached DON: room for its offset
        expect(l.frameAttached.w).toBeGreaterThan(l.frame.w);
        expect(l.frame.w).toBeGreaterThanOrEqual(cardW);
        expect(Math.abs(l.rect.x + l.frameAttached.x + l.frameAttached.w / 2 - iw / 2)).toBeLessThan(1e-6);
        expect(l.frame.w).toBeLessThan(l.rect.w);
        if (process.env['FRAME_NUMBERS']) console.log(`${w}x${h} flip=${flip} leader cell ${l.rect.w.toFixed(1)} frame ${l.frame.w.toFixed(1)} card ${cardW.toFixed(1)} centre ${(l.rect.x + l.frame.x + l.frame.w / 2 - iw / 2).toFixed(3)}; life cell ${g.zones.get("life")!.rect.w.toFixed(1)} frame ${g.zones.get("life")!.frame.w.toFixed(1)} card ${g.zones.get("life")!.card.w.toFixed(1)}; ch ${g.ch}`);
        expect(Math.abs(l.rect.x + l.frame.x + l.frame.w / 2 - iw / 2)).toBeLessThan(1e-6);
        expect(Math.abs(l.rect.x + l.slots[0]!.box.x + cardW / 2 - iw / 2)).toBeLessThan(1e-6); // the card itself still exactly centred
        // Life: the frame is the stack plus INSET, and holds every card.
        const life = g.zones.get("life")!;
        const cw = life.card.w;
        expect(life.rect.x).toBeGreaterThanOrEqual(-0.01);
        expect(life.rect.x + life.rect.w).toBeLessThanOrEqual(iw + 0.01);
        expect(life.frame.w).toBeLessThanOrEqual(cw + 2 * INSET + 0.01);
        for (const s of life.slots) {
          expect(s.box.x).toBeGreaterThanOrEqual(life.frame.x - 0.01);
          expect(s.box.x + s.box.w).toBeLessThanOrEqual(life.frame.x + life.frame.w + 0.01);
        }
        expect(life.frame.w).toBeLessThan(life.rect.w);
        // Every zone's frame sits inside its cell; rows keep their whole cell.
        for (const z of g.zones.values()) {
          expect(z.frame.x).toBeGreaterThanOrEqual(-0.01);
          expect(z.frame.x + z.frame.w).toBeLessThanOrEqual(z.rect.w + 0.01);
          if (z.spec.draw === "row") expect(z.frame).toEqual({ x: 0, y: 0, w: z.rect.w, h: z.rect.h });
        }
      });
  it("the cells and card sizes are the same as in the unhugged layout (cell width only, from the columns)", () => {
    for (const [w, h] of WINDOWS) {
      const { g } = half(w, h);
      const l = g.zones.get("leader")!;
      // The cell is still the two-column span of the layout.
      expect(l.rect.w).toBeGreaterThan(l.frame.w);
      expect(l.rect.h).toBe(l.frame.h);
    }
  });
});

describe("the End button and the answer buttons are not made transparent by the glass", () => {
  it("the glass rule only covers the session buttons", () => {
    expect(css).not.toMatch(/\.page-natural \.bar-right button\s*\{/);
    expect(css).toMatch(/\.page-natural \.bar-right \.session-btn\s*\{/);
  });
  for (const theme of ["light", "dark"] as const)
    it(`a disabled End button keeps readable text (${theme})`, () => {
      const start = css.indexOf(theme === "light" ? ":root {" : ':root[data-theme="dark"] {');
      const block = css.slice(start, css.indexOf("}", start));
      const v = (n: string) => block.match(new RegExp(`--${n}:\\s*(#[0-9a-fA-F]{6})`))![1]!;
      expect(css).toMatch(/\.end-btn:disabled \{[^}]*opacity: 1;[^}]*background: var\(--surface-2\);[^}]*color: var\(--text\)/);
      expect(contrast(parseColor(v("text")), parseColor(v("surface-2")))).toBeGreaterThanOrEqual(4.5);
    });
});

describe("hand hover is a small lift that never catches the pointer", () => {
  it("scales 1.15, lifts 9px, on the face only, which ignores the pointer", () => {
    expect(css).toMatch(/translateY\(-9px\) scale\(1\.15\)/);
    expect(css).not.toMatch(/scale\(1\.5\)/);
    expect(css).toMatch(/\.hand-pop\.can-pop \[data-card-handle\] > \* \{ pointer-events: none;/);
  });
});
