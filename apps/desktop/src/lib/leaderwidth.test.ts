import type { BoardLayout } from "@tcggym/engine-client";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { PAD, computeHalf, pageGeometry, type Rect } from "./board.ts";

// The real One Piece layout, and the same layout with the old equal columns.
const real: BoardLayout = JSON.parse(readFileSync(resolve(process.cwd(), "../../tests/fixtures/onepiece/ruleset/layout.json"), "utf8"));
const old: BoardLayout = { ...real, columns: [1, 1, 1, 1, 1, 1] };
const counts = { life: 5, character: 5, "cost-area": 10, leader: 1, stage: 1, deck: 1, trash: 1, "don-deck": 1 };
const WINDOWS: [number, number][] = [[1440, 900], [1280, 800], [1100, 720]];
const BEFORE_CH: Record<number, number> = { 1440: 115, 1280: 100, 1100: 87 };

/** One half exactly as the page lays it out (the half's inner size is the page's half size less its border and padding). */
function half(l: BoardLayout, w: number, h: number) {
  const p = pageGeometry(l, w, h);
  const iw = p.halfW - 2 - 2 * PAD;
  const ih = p.halfH - 2 - 2 * PAD;
  return { p, iw, ih, g: computeHalf(l, iw, ih, false, counts, { "cost-area": 10, character: 5 }, "leader") };
}
const overlaps = (a: Rect, b: Rect) => a.x < b.x + b.w - 0.01 && b.x < a.x + a.w - 0.01 && a.y < b.y + b.h - 0.01 && b.y < a.y + a.h - 0.01;

describe("the Leader zone is one third narrower and stays centred", () => {
  for (const [w, h] of WINDOWS)
    it(`${w}x${h}`, () => {
      const o = half(old, w, h);
      const n = half(real, w, h);
      const lo = o.g.zones.get("leader")!;
      const ln = n.g.zones.get("leader")!;
      // Width relative to the mat: about two thirds of before.
      const ratio = ln.rect.w / n.iw / (lo.rect.w / o.iw);
      expect(Math.abs(n.iw - o.iw)).toBeLessThanOrEqual(2); // the mat itself is no wider or narrower
      expect(ln.rect.w / lo.rect.w).toBeGreaterThan(0.65); // one third narrower in pixels too
      expect(ln.rect.w / lo.rect.w).toBeLessThan(0.69); // the span includes one column gap
      expect(ratio).toBeGreaterThan(0.64);
      expect(ratio).toBeLessThan(0.69);
      // Zone centred on the mat (the half's inner width) and the card centred in the zone.
      expect(Math.abs(ln.rect.x + ln.rect.w / 2 - n.iw / 2)).toBeLessThan(1e-6);
      const s = ln.slots[0]!;
      expect(Math.abs(ln.rect.x + s.box.x + s.box.w / 2 - n.iw / 2)).toBeLessThan(1e-6);
      // Cards are not smaller than before, and nothing leaves the mat vertically.
      expect(n.g.ch).toBeGreaterThanOrEqual(BEFORE_CH[w]!);
      for (const z of n.g.zones.values()) expect(z.rect.y + z.rect.h).toBeLessThanOrEqual(n.ih + 0.01);
      // The cost area holds ten resources inside its box and no two zones overlap.
      const cost = n.g.zones.get("cost-area")!;
      expect(cost.slots).toHaveLength(10);
      for (const sl of cost.slots) {
        expect(sl.box.x).toBeGreaterThanOrEqual(-0.01);
        expect(sl.box.x + sl.box.w).toBeLessThanOrEqual(cost.rect.w + 0.01);
      }
      const rects = [...n.g.zones.entries()];
      for (let i = 0; i < rects.length; i++)
        for (let j = i + 1; j < rects.length; j++) expect(overlaps(rects[i]![1].rect, rects[j]![1].rect), `${rects[i]![0]} / ${rects[j]![0]}`).toBe(false);
      // Life still uses the same column and card size as the equal-column mat.
      const a = o.g.zones.get("life")!;
      const b = n.g.zones.get("life")!;
      expect(b.rect.x).toBeGreaterThanOrEqual(0);
      expect(Math.abs(b.card.w - a.card.w)).toBeLessThan(a.card.w * 0.25);
    });
});
