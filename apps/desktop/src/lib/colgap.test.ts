import type { BoardLayout } from "@tcggym/engine-client";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { PAD, computeHalf, pageGeometry, type Rect } from "./board.ts";

const real: BoardLayout = JSON.parse(readFileSync(resolve(process.cwd(), "../../tests/fixtures/onepiece/ruleset/layout.json"), "utf8"));
const counts = { life: 5, character: 5, "cost-area": 10, leader: 1, stage: 1, deck: 1, trash: 1, "don-deck": 1 };
const WINDOWS: [number, number][] = [[1440, 900], [1280, 800], [1100, 720]];
const overlaps = (a: Rect, b: Rect) => a.x < b.x + b.w - 0.01 && b.x < a.x + a.w - 0.01 && a.y < b.y + b.h - 0.01 && b.y < a.y + a.h - 0.01;

function half(w: number, h: number) {
  const p = pageGeometry(real, w, h);
  const iw = p.halfW - 2 - 2 * PAD;
  const ih = p.halfH - 2 - 2 * PAD;
  return { p, iw, ih, g: computeHalf(real, iw, ih, false, counts, { "cost-area": 10, character: 5 }, "leader") };
}

describe("natural mode keeps a gap between zones side by side", () => {
  for (const [w, h] of WINDOWS)
    it(`${w}x${h}`, () => {
      const { p, iw, ih, g } = half(w, h);
      const z = (n: string) => g.zones.get(n)!.rect;
      const gapOf = (a: Rect, b: Rect) => b.x - (a.x + a.w);
      const ln = z("leader");
      const cost = z("cost-area");
      const trash = z("trash");
      const gaps = {
        costTrash: gapOf(cost, trash),
        donCost: gapOf(z("don-deck"), cost),
        leaderStage: gapOf(z("leader"), z("stage")),
        stageDeck: gapOf(z("stage"), z("deck")),
      };
      const costZ = g.zones.get("cost-area")!;
      const want = Math.min(12, Math.max(6, g.cw * 0.08));
      for (const v of Object.values(gaps)) expect(Math.abs(v - want)).toBeLessThan(0.5);
      expect(gaps.costTrash).toBeGreaterThanOrEqual(6);
      expect(Math.abs(ln.x + ln.w / 2 - iw / 2)).toBeLessThan(1e-6);
      for (const zz of g.zones.values()) expect(zz.rect.y + zz.rect.h).toBeLessThanOrEqual(ih + 0.01);
      expect(costZ.slots).toHaveLength(10);
      for (const sl of costZ.slots) {
        expect(sl.box.x).toBeGreaterThanOrEqual(-0.01);
        expect(sl.box.x + sl.box.w).toBeLessThanOrEqual(cost.w + 0.01);
      }
      const rects = [...g.zones.entries()];
      for (let i = 0; i < rects.length; i++)
        for (let j = i + 1; j < rects.length; j++) expect(overlaps(rects[i]![1].rect, rects[j]![1].rect), `${rects[i]![0]} / ${rects[j]![0]}`).toBe(false);
    });
});
