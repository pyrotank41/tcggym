import { expect, it } from "vitest";
import { FAKE_PACK, type PackInfo, type View } from "@tcggym/engine-client";
import { planGhosts } from "./anim.ts";
import { discardCaption, paceFlight, readingProgress } from "./publicFlight.ts";

const pack = { ...FAKE_PACK, roles: { ...FAKE_PACK.roles, trash: "trash" },
  zones: [{ name: "trash", visibility: "public" }] } as PackInfo;
const view = { viewer: 0, players: [{ seat: 1, zones: [{ name: "trash", cards: [{ handle: 7, id: "example" }] }] }] } as View;
const move = { from: { seat: 1, zone: "hand" }, to: { seat: 1, zone: "trash" },
  handle: 7, face_from: false, face_to: true, counterValue: 2000 };
const box = { x: 0, y: 0, w: 70, h: 98 };
const [flight] = planGhosts([move], { beforeAttached: () => undefined, afterAttached: () => undefined, before: () => box, after: () => ({ ...box, x: 100 }), zone: () => undefined });

it("names only an opponent's visible public discard and uses the confirmed counter value", () => {
  const g = flight!;
  expect(discardCaption(g, view, pack)).toBe("example · Counter +2000");
  expect(discardCaption({ ...g, counterValue: 0 }, view, pack)).toBe("example · To trash");
  expect(discardCaption({ ...g, handle: 8 }, view, pack)).toBeUndefined();
  expect(discardCaption({ ...g, faceTo: false }, view, pack)).toBeUndefined();
  expect(discardCaption(g, { ...view, viewer: 1 }, pack)).toBeUndefined();
  expect(discardCaption(g, view, { ...pack, zones: [] })).toBeUndefined();
});
it.each([400, 800, 1200])("separates fast responses and holds each face at %i ms speed", ms => {
  const first = paceFlight(0, 0, ms, 0, true);
  const next = paceFlight(50, first.available, ms, 0, true);
  expect(next.delay + 50).toBeGreaterThan(ms * 1.2);
  expect(paceFlight(0, 10000, ms, 0, true).delay).toBeLessThanOrEqual(ms * 2);
  expect(readingProgress(.25)).toEqual(readingProgress(.75));
  expect(readingProgress(0)).toEqual({ lift: 0, travel: 0 });
  expect(readingProgress(1)).toEqual({ lift: 0, travel: 1 });
});
