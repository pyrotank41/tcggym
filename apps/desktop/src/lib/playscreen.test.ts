import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { BoardLayout } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { BEHIND_OFFSET, INSET, PAD, RATIO, behindParts, computeHalf, fit1D, pageGeometry, type Rect } from "./board.ts";

// The shipped layout follows docs/mockups/screen_v16.html with the Life stacks inside the mat.
const layout = JSON.parse(readFileSync(resolve(__dirname, "../../../../tests/fixtures/onepiece/ruleset/layout.json"), "utf8")) as BoardLayout;
const caps = { character: 5, "cost-area": 10, life: null, leader: 1, stage: 1 };
const COUNTS = { life: 10, "cost-area": 10, character: 5, leader: 1, stage: 1, deck: 40, trash: 3, "don-deck": 5 };
const WINDOWS: [number, number][] = [[1440, 900 - 53], [1280, 800 - 53], [1100, 720 - 53]];

describe("the play screen geometry", () => {
  for (const [W, H] of WINDOWS) {
    const page = pageGeometry(layout, W, H, caps);
    for (const flip of [false, true]) {
      it(`${W}x${H + 53} ${flip ? "far" : "near"} half: three rows of one card height, the same card size everywhere`, () => {
        const g = computeHalf(layout, page.halfW - 2 * PAD - 2, page.halfH - 2 * PAD - 2, flip, COUNTS, caps);
        const rowH = (z: string) => g.zones.get(z)!.rect.h;
        // Characters, the leader row and the DON row are exactly the same height, and one card (plus its inset) tall.
        expect(rowH("character")).toBeCloseTo(rowH("leader"), 0);
        expect(rowH("leader")).toBeCloseTo(rowH("cost-area"), 0);
        expect(Math.abs(rowH("character") - (g.ch + 2 * INSET))).toBeLessThan(2);
        for (const z of ["character", "leader", "stage", "deck", "cost-area", "trash", "don-deck", "life"]) {
          expect(Math.abs(g.zones.get(z)!.card.h - g.zones.get("character")!.card.h)).toBeLessThan(1.5);
        }
        // The row gap is the drawing's 6 of 44 of a card.
        const lead = g.zones.get("leader")!.rect;
        const chars = g.zones.get("character")!.rect;
        const gap = Math.abs(lead.y - chars.y) - chars.h;
        expect(gap / g.ch).toBeGreaterThan(0.1);
        expect(gap / g.ch).toBeLessThan(0.16);
      });
      it(`${W}x${H + 53} ${flip ? "far" : "near"} half: ten Life cards and ten resources fit inside the mat`, () => {
        const g = computeHalf(layout, page.halfW - 2 * PAD - 2, page.halfH - 2 * PAD - 2, flip, COUNTS, caps);
        const life = g.zones.get("life")!;
        expect(life.slots).toHaveLength(10);
        if (flip) expect(life.rect.x + life.rect.w).toBeCloseTo(g.width);
        else expect(life.rect.x).toBeCloseTo(0);
        // Upright and overlapped vertically inside the cell, spanning the two top rows.
        const zr = { x: 0, y: 0, w: life.rect.w, h: life.rect.h };
        for (const s of life.slots) {
          expect(s.box.h).toBeGreaterThan(s.box.w);
          expect(s.box.x).toBeGreaterThanOrEqual(-0.01);
          expect(s.box.x + s.box.w).toBeLessThanOrEqual(zr.w + 0.01);
          expect(s.box.y).toBeGreaterThanOrEqual(-0.01);
          expect(s.box.y + s.box.h).toBeLessThanOrEqual(zr.h + 0.01);
        }
        const ys = life.slots.map((s) => s.box.y).sort((a, b) => a - b);
        for (let i = 1; i < ys.length; i++) expect(ys[i]! - ys[i - 1]!).toBeGreaterThanOrEqual(4.99);
        expect(life.rect.h).toBeGreaterThan(2 * g.ch);
        // Ten DON, rested ones turned, inside the cost area, same card size as the others.
        const cost = g.zones.get("cost-area")!;
        expect(cost.slots).toHaveLength(10);
        for (const s of cost.slots) {
          for (const r of [s.box, { x: s.restCenter.x - s.box.h / 2, y: s.restCenter.y - s.box.w / 2, w: s.box.h, h: s.box.w } as Rect]) {
            expect(r.x).toBeGreaterThanOrEqual(-0.5);
            expect(r.x + r.w).toBeLessThanOrEqual(cost.rect.w + 0.5);
          }
        }
      });
    }
    it(`${W}x${H + 53}: the board fits the window, the sidebars keep their minimum and the cards are large`, () => {
      expect(page.matH).toBeLessThanOrEqual(H);
      expect(page.matH).toBeGreaterThan(H - 40); // fills the height
      expect(page.left + page.right + page.matW + 2 * page.gap).toBeLessThanOrEqual(W + 1);
      expect(page.left).toBeGreaterThanOrEqual(200);
      expect(page.right).toBeGreaterThanOrEqual(220);
      expect(page.cw).toBeGreaterThan(60);
    });
  }

  it("the board keeps the drawing's proportions: card width is about 0.14 of the mat height and the mat is about 0.72 as wide as it is tall", () => {
    const p = pageGeometry(layout, 1440, 847, caps);
    expect(p.ch / p.matH).toBeGreaterThan(0.12);
    expect(p.ch / p.matH).toBeLessThan(0.16);
    const ratio = p.matW / p.matH; // 225 / 318 = 0.71 in the drawing
    expect(ratio).toBeGreaterThan(0.62);
    expect(ratio).toBeLessThan(0.78);
  });

  it("the Leader is exactly centred in its half (both halves, so the two Leaders face each other); a rested unit turns about its own middle", () => {
    for (const [W, H] of WINDOWS) {
      const page = pageGeometry(layout, W, H, caps);
      const centres = [false, true].map((flip) => {
        const g = computeHalf(layout, page.halfW - 2 * PAD - 2, page.halfH - 2 * PAD - 2, flip, COUNTS, caps);
        const z = g.zones.get("leader")!;
        const sl = z.slots[0]!;
        // Standing and rested units share one vertical centre (no jump between neighbours).
        const ch = g.zones.get("character")!;
        for (const c of ch.slots) expect(c.restCenter.y).toBeCloseTo(c.box.y + c.box.h / 2, 3);
        expect(sl.restCenter.y).toBeCloseTo(sl.box.y + sl.box.h / 2, 3);
        return z.rect.x + sl.box.x + sl.box.w / 2 - g.width / 2;
      });
      expect(Math.abs(centres[0]!)).toBeLessThan(0.51);
      expect(Math.abs(centres[1]!)).toBeLessThan(0.51);
    }
  });

  it("a stack in the last column hangs out of the right edge (and, in the far half, the left); one in the first column the other way", () => {
    const l: BoardLayout = {
      layout_version: 1,
      fit: "natural",
      columns: [1, 1, 1],
      rows: [1, 1],
      zones: [
        { zone: "a", col: 0, row: 0, row_span: 2, draw: "stack", overhang: 0.25, label: false },
        { zone: "b", col: 2, row: 0, row_span: 2, draw: "stack", overhang: 0.25, label: false },
        { zone: "m", col: 1, row: 0, draw: "pile", label: false },
      ],
    };
    const p = pageGeometry(l, 1200, 700, {});
    for (const flip of [false, true]) {
      const g = computeHalf(l, p.halfW - 2 * PAD - 2, p.halfH - 2 * PAD - 2, flip, { a: 4, b: 4 }, {});
      const edge = (z: string, right: boolean) => {
        const zg = g.zones.get(z)!;
        const sl = zg.slots[0]!;
        const x0 = zg.rect.x + sl.box.x;
        return right ? x0 + sl.box.w - g.width : -x0;
      };
      const cw = g.zones.get("a")!.card.w;
      // near half: a hangs left, b hangs right; far half: swapped.
      expect(edge("a", flip) - PAD - 1).toBeGreaterThan(0.2 * cw);
      expect(edge("b", !flip) - PAD - 1).toBeGreaterThan(0.2 * cw);
    }
  });

  it("an attached card behind its unit is shifted the same distance right and down (left and up in the far half), scaled to the card", () => {
    for (const flip of [false, true]) {
      const slot = { index: 0, box: { x: 100, y: 50, w: 62, h: 87 }, restCenter: { x: 131, y: 93 }, width: 62 };
      const p = behindParts(slot, flip);
      const dx = p.card.x - slot.box.x;
      const dy = p.card.y - slot.box.y;
      expect(Math.abs(dx)).toBeCloseTo(Math.abs(dy), 5);
      expect(Math.abs(dx)).toBeCloseTo(Math.round(BEHIND_OFFSET * 62), 0);
      expect(Math.sign(dx)).toBe(flip ? -1 : 1);
      expect(p.card.w).toBe(62);
      expect(p.badge.w).toBeGreaterThanOrEqual(14);
      // The row height does not grow: the DON stays within a few pixels of the unit.
      expect(Math.abs(dx)).toBeLessThan(slot.box.w * 0.25);
    }
  });

  it("a hand of twenty fits one overlapped row without leaving its box, and a small hand sits side by side with a small gap", () => {
    for (const [W] of WINDOWS) {
      const p = pageGeometry(layout, W, 800, caps);
      const f = fit1D(p.left, 20, p.cw, 0, 0.92);
      expect(f.scale).toBe(1); // never smaller than readable
      expect(f.pitch).toBeLessThan(p.cw);
      expect(19 * f.pitch + p.cw * f.scale).toBeLessThanOrEqual(p.left + 0.01);
      expect(f.pitch).toBeGreaterThanOrEqual(5);
      const few = fit1D(p.left, 2, p.cw, 0, 0.92);
      expect(few.pitch).toBeGreaterThanOrEqual(p.cw);
      expect(few.pitch).toBeLessThanOrEqual(p.cw + 6);
    }
    expect(RATIO).toBe(1.4);
  });
});
