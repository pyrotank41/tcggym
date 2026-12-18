import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import type { PendingObs } from "@tcggym/engine-client";
import { arrowGeometry, blendRect, currentBattle, easeOut, powerLabel, HEAD_LEN, TIP_GAP } from "./attack.ts";
import { PRESETS, contrast, parseColor } from "./backgrounds.ts";

const box = (x: number, y: number, w = 80, h = 112) => ({ x, y, w, h });

describe("attack arrow geometry", () => {
  it("starts at the attacker's centre and ends on the target's border, just outside it", () => {
    const g = arrowGeometry(box(100, 500), box(100, 100))!;
    expect(g.start).toEqual({ x: 140, y: 556 });
    // the target's centre is (140, 156); the tip rests at its bottom border (212) plus the gap, bent only a little
    expect(g.end.y).toBeGreaterThan(212);
    expect(g.end.y).toBeLessThan(212 + TIP_GAP + 6);
    expect(Math.abs(g.end.x - 140)).toBeLessThan(60);
    expect(g.mid.y).toBeLessThan(556);
    expect(g.mid.y).toBeGreaterThan(156);
  });
  it("is the mirror image when the halves are swapped (the opponent's half is on the other side)", () => {
    const up = arrowGeometry(box(100, 500), box(100, 100))!;
    const down = arrowGeometry(box(100, 100), box(100, 500))!;
    expect(down.start.y).toBeLessThan(up.start.y);
    expect(down.angle).toBeGreaterThan(0); // pointing down the screen
    expect(up.angle).toBeLessThan(0); // pointing up
    expect(Math.abs(Math.abs(up.angle) - Math.PI / 2)).toBeLessThan(0.3);
  });
  it("only centres count: a card turned a quarter turn (a wider, shorter box) gives the same start", () => {
    const upright = arrowGeometry(box(300, 300, 80, 112), box(600, 100))!;
    const turned = arrowGeometry(box(284, 316, 112, 80), box(600, 100))!;
    expect(turned.start).toEqual(upright.start);
  });
  it("the tip's head ends at the tip and is as long as it is meant to be; the shaft stops at the head's base", () => {
    const g = arrowGeometry(box(0, 0), box(400, 0))!;
    expect(g.head[0]).toEqual(g.end);
    const base = { x: (g.head[1].x + g.head[2].x) / 2, y: (g.head[1].y + g.head[2].y) / 2 };
    expect(Math.hypot(base.x - g.end.x, base.y - g.end.y)).toBeCloseTo(HEAD_LEN, 5);
    expect(g.d.startsWith("M 40 56 Q")).toBe(true);
  });
  it("gives nothing when both are in the same place", () => {
    expect(arrowGeometry(box(10, 10), box(10, 10))).toBeNull();
  });
  it("blends boxes for the glide to a new target", () => {
    expect(blendRect(box(0, 0), box(100, 200), 0.5)).toEqual({ x: 50, y: 100, w: 80, h: 112 });
    expect(blendRect(box(0, 0), box(100, 200), 2)).toEqual(box(100, 200));
    expect(easeOut(0)).toBe(0);
    expect(easeOut(1)).toBe(1);
  });
});

describe("attack label", () => {
  it("shows both powers, and nothing when one is not known", () => {
    expect(powerLabel(5000, 4000)).toBe("5000 vs 4000");
    expect(powerLabel(5000, undefined)).toBeNull();
    expect(powerLabel(undefined, 4000)).toBeNull();
  });
});

describe("the battle in progress", () => {
  it("is the innermost battle of the pending queue, or none", () => {
    const b = (source: number): PendingObs => ({ kind: "battle", player: 1, source, target: { kind: "player", seat: 0 }, action: 1 });
    expect(currentBattle(undefined)).toBeNull();
    expect(currentBattle([{ kind: "setup", step: 0, pos: 0 }])).toBeNull();
    expect(currentBattle([b(3), { kind: "window", window: 0, actor: 1, responders: [0], pos: 0, passes: 0 }, b(9)])).toEqual({ player: 1, source: 9, target: { kind: "player", seat: 0 }, bonus: 0 });
  });
});

const css = readFileSync(resolve(process.cwd(), "src/styles.css"), "utf8");
const tokens = (selector: string): Record<string, string> => {
  const start = css.indexOf(`${selector} {`);
  const block = css.slice(start, css.indexOf("}", start));
  return Object.fromEntries([...block.matchAll(/--([\w-]+):\s*(#[0-9a-fA-F]{6})/g)].map((m) => [m[1]!, m[2]!]));
};

describe("arrow outline contrast", () => {
  // The line is the theme's accent (my attacks) or bad (theirs); the halo around it is the opposite lightness.
  for (const [theme, v] of [["light", tokens(":root")], ["dark", tokens(':root[data-theme="dark"]')]] as const)
    for (const line of ["accent", "bad"])
      it(`${line} line and its halo in the ${theme} theme: the halo sets the line off (4.5:1) and every preset (either palette) is told apart from the line or the halo by 3:1`, () => {
        const l = parseColor(v[line]!);
        const h = parseColor(v["arrow-halo"]!);
        expect(contrast(l, h)).toBeGreaterThanOrEqual(4.5);
        for (const p of PRESETS)
          for (const pal of [p.light, p.dark])
            for (const stop of pal.stops) {
              const s = parseColor(stop);
              // the outer edge of the drawing is the halo; the line meets the background only where the halo is thin, so either one must stand out
              expect(Math.max(contrast(h, s), contrast(l, s))).toBeGreaterThanOrEqual(3);
            }
        // the plain theme backgrounds (Midnight shows these)
        for (const bg of ["bg", "mat", "mat-me", "surface"]) expect(Math.max(contrast(h, parseColor(v[bg]!)), contrast(l, parseColor(v[bg]!)))).toBeGreaterThanOrEqual(3);
      });
  it("the stylesheet defines the halo in all three theme blocks", () => {
    expect(css.match(/--arrow-halo:/g)).toHaveLength(3);
  });
});
