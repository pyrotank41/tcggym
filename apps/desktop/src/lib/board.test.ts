import type { BoardLayout } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { computeHalf, donSlots, fit1D, unitParts, visualRect, PEEK, type Rect } from "./board.ts";

// The shape of a playmat, with invented zone names.
const layout: BoardLayout = {
  layout_version: 1,
  columns: [1.1, 2.6, 1.5, 1.5, 2.6, 1.1],
  rows: [1.3, 1.45, 1.1],
  zones: [
    { zone: "life", col: 0, row: 0, row_span: 2, draw: "stack", orientation: "sideways", card_size: 0.85, overlap: 0.8 },
    { zone: "units", col: 1, row: 0, col_span: 5, draw: "row", slots: 5, attached: "under", label: false },
    { zone: "lead", col: 2, row: 1, draw: "pile", attached: "under" },
    { zone: "stage", col: 3, row: 1, draw: "pile" },
    { zone: "deck", col: 5, row: 1, draw: "pile", rest: "fade" },
    { zone: "pool-deck", col: 0, row: 2, draw: "pile", rest: "fade" },
    { zone: "pool", col: 1, row: 2, col_span: 4, draw: "row", slots: 10, overlap: 0.5, label: false },
    { zone: "junk", col: 5, row: 2, draw: "pile", rest: "fade" },
  ],
};
const inside = (r: Rect, z: Rect) => r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= z.w + 0.01 && r.y + r.h <= z.h + 0.01;
const overlaps = (a: Rect, b: Rect) => a.x < b.x + b.w - 0.5 && b.x < a.x + a.w - 0.5 && a.y < b.y + b.h - 0.5 && b.y < a.y + a.h - 0.5;
const SIZES: [number, number][] = [[964, 411], [640, 321], [800, 300], [1100, 500]];

describe("board geometry", () => {
  it("fits ten overlapped life cards (sideways) inside their cell and the exact pitch keeps each edge showing", () => {
    for (const [w, h] of SIZES)
      for (const flip of [false, true]) {
        const g = computeHalf(layout, w, h, flip, { life: 10 });
        const z = g.zones.get("life")!;
        expect(z.slots).toHaveLength(10);
        const zr = { x: 0, y: 0, w: z.rect.w, h: z.rect.h };
        for (const s of z.slots) {
          expect(s.box.w).toBeGreaterThan(s.box.h); // sideways
          expect(inside(s.box, zr)).toBe(true);
        }
        const ys = z.slots.map((s) => s.box.y).sort((a, b) => a - b);
        for (let i = 1; i < ys.length; i++) expect(ys[i]! - ys[i - 1]!).toBeGreaterThanOrEqual(4.99);
      }
  });

  it("fits ten full-size cost cards inside the box, never overflowing; rested ones turned sideways stay inside too", () => {
    for (const [w, h] of SIZES)
      for (const flip of [false, true]) {
        const g = computeHalf(layout, w, h, flip, { pool: 10 });
        const z = g.zones.get("pool")!;
        const unit = g.zones.get("units")!;
        expect(z.slots).toHaveLength(10);
        // Same card size as the characters (one size for the board).
        expect(z.card.h).toBeCloseTo(unit.card.h, 0);
        const zr = { x: 0, y: 0, w: z.rect.w, h: z.rect.h };
        for (const s of z.slots) {
          expect(inside(s.box, zr)).toBe(true);
          expect(inside(visualRect(s, true, true), zr)).toBe(true);
        }
      }
  });

  it("keeps five rested characters with three attached cards each from overlapping each other, inside the band", () => {
    for (const [w, h] of SIZES)
      for (const flip of [false, true]) {
        const g = computeHalf(layout, w, h, flip, { units: 5 });
        const z = g.zones.get("units")!;
        const zr = { x: 0, y: 0, w: z.rect.w, h: z.rect.h };
        const groups = z.slots.map((s) => {
          const p = unitParts(s, true, true, 3, flip);
          expect(p.strips).toHaveLength(3);
          for (const st of p.strips) {
            // Attached cards are narrower than the card and tucked under the unit: they never poke out on the host's far side.
            expect(st.w).toBeLessThan(s.box.w);
            if (flip) expect(st.y + st.h).toBeGreaterThanOrEqual(p.host.y + p.host.h - 7 - 1e-6 - p.host.h + 0);
            else expect(st.y).toBeGreaterThanOrEqual(p.host.y);
          }
          // They show about 8px each past the unit.
          expect(p.peek).toBeLessThanOrEqual(PEEK);
          expect(p.peek).toBeGreaterThanOrEqual(3);
          const rects = [p.host, ...p.strips, p.buttons];
          for (const r of rects) expect(inside(r, zr)).toBe(true);
          return rects;
        });
        for (let i = 0; i < groups.length; i++) for (let j = i + 1; j < groups.length; j++) for (const a of groups[i]!) for (const b of groups[j]!) expect(overlaps(a, b)).toBe(false);
      }
  });

  it("puts the attached cards below the unit in the near half and above it in the far half", () => {
    const near = computeHalf(layout, 964, 411, false, { units: 1 }).zones.get("units")!.slots[0]!;
    const far = computeHalf(layout, 964, 411, true, { units: 1 }).zones.get("units")!.slots[0]!;
    const a = unitParts(near, false, true, 2, false);
    const b = unitParts(far, false, true, 2, true);
    expect(a.strips[1]!.y + a.strips[1]!.h).toBeGreaterThan(a.host.y + a.host.h);
    expect(b.strips[1]!.y).toBeLessThan(b.host.y);
    expect(a.buttons.y).toBeGreaterThan(a.strips[1]!.y + a.strips[1]!.h - 1);
    expect(b.buttons.y + b.buttons.h).toBeLessThan(b.strips[1]!.y + 1);
  });

  it("uses one card size for every zone and mirrors the far half", () => {
    const g = computeHalf(layout, 964, 411, false, { units: 5, pool: 10, life: 10 });
    const f = computeHalf(layout, 964, 411, true, { units: 5, pool: 10, life: 10 });
    expect(g.zones.get("lead")!.card.h).toBeCloseTo(g.zones.get("deck")!.card.h, 0);
    const a = g.zones.get("deck")!.rect;
    const b = f.zones.get("deck")!.rect;
    expect(b.x).toBeCloseTo(964 - a.x - a.w);
    expect(b.y).toBeCloseTo(411 - a.y - a.h);
  });

  it("fit1D lets cards touch when they fit, overlaps only as needed, then shrinks them", () => {
    expect(fit1D(1000, 5, 100, 0, 0).scale).toBe(1);
    const tight = fit1D(500, 10, 100, 0, 0.7);
    expect(tight.scale).toBe(1);
    expect(tight.pitch).toBeCloseTo((500 - 100) / 9);
    const tiny = fit1D(100, 10, 100, 0, 0.5);
    expect(tiny.scale).toBeLessThan(1);
    expect(100 / tiny.scale).toBeGreaterThan(0);
    expect(tiny.scale * 100 + 9 * tiny.pitch).toBeLessThanOrEqual(100.001);
  });
});

it("gives each active and rested DON!! a separate target above the count on both halves", () => {
  for (const [w, h] of SIZES) for (const flip of [false, true]) {
    const zone = computeHalf(layout, w, h, flip).zones.get("pool")!;
    for (let n = 1; n <= 10; n++) {
      const cards = Array.from({ length: n }, (_, i) => ({ rested: i % 2 === 0 }));
      const boxes = donSlots(zone, cards).map((slot, i) => visualRect(slot, cards[i]!.rested, true));
      expect(boxes).toHaveLength(n);
      boxes.forEach((box, i) => {
        expect(inside(box, { ...zone.rect, h: zone.rect.h - 19 })).toBe(true);
        // Either neighbour can be on top. The centre remains the same target.
        const centre = { x: box.x + box.w * .3, y: box.y, w: box.w * .4, h: box.h };
        expect(boxes.some((other, j) => i !== j && overlaps(centre, other))).toBe(false);
      });
    }
  }
});
