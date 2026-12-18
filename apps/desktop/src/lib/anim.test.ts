import type { CardView, MoveView, PendingObs, View } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { blindSlots, findCard, flipAngle, splitHeld, withLifeOrigins, takenAnchor, takenHold, ghostFace, ghostGeometry, ghostPose, MAX_ANIMATED, planGhosts, staggerStep, type Places, type Rect } from "./anim.ts";

const r = (x: number, y: number, w = 80, h = 112): Rect => ({ x, y, w, h });
const end = (seat: number, zone: string, host?: number) => ({ seat, zone, ...(host !== undefined ? { host } : {}) });
const mv = (from: ReturnType<typeof end>, to: ReturnType<typeof end>, handle: number | null, ff = false, ft = false): MoveView => ({ from, to, handle, face_from: ff, face_to: ft });

function places(over: Partial<Places> = {}): Places {
  return {
    before: () => undefined,
    beforeAttached: () => undefined,
    after: () => undefined,
    afterAttached: () => undefined,
    zone: () => undefined,
    ...over,
  };
}
const zones: Record<string, { box: Rect; card?: { w: number; h: number } }> = {
  "0:deck": { box: r(900, 600, 90, 120), card: { w: 80, h: 112 } },
  "0:hand": { box: r(10, 500, 200, 300) },
  "0:life": { box: r(10, 100, 120, 300), card: { w: 112, h: 80 } },
  "1:hand": { box: r(10, 10, 200, 40) },
  "1:life": { box: r(1200, 100, 100, 300), card: { w: 80, h: 56 } },
  "1:deck": { box: r(1200, 600, 100, 130), card: { w: 80, h: 112 } },
};
const zone = (s: number, z: string) => zones[`${s}:${z}`];

describe("planGhosts", () => {
  it("a visible card goes from where it was to where it is, with its face the whole way", () => {
    const g = planGhosts([mv(end(0, "hand"), end(0, "character"), 7, true, true)], places({ before: (h) => (h === 7 ? r(20, 520) : undefined), after: (h) => (h === 7 ? r(400, 300) : undefined) }));
    expect(g).toHaveLength(1);
    expect(g[0]).toMatchObject({ handle: 7, from: r(20, 520), to: r(400, 300), faceFrom: true, faceTo: true });
  });

  it("a card drawn from a hidden deck starts at the deck pile and turns face up as it lands", () => {
    const g = planGhosts([mv(end(0, "deck"), end(0, "hand"), 9, false, true)], places({ after: () => r(30, 540), zone }));
    expect(g[0]!.from).toEqual({ x: 905, y: 604, w: 80, h: 112 });
    expect(g[0]).toMatchObject({ faceFrom: false, faceTo: true, handle: 9 });
  });

  it("opponent cards the viewer cannot see travel as backs with no handle", () => {
    const g = planGhosts([mv(end(1, "deck"), end(1, "hand"), null)], places({ zone }));
    expect(g).toHaveLength(1);
    expect(g[0]).toMatchObject({ handle: null, faceFrom: false, faceTo: false });
    // a back lands at the middle of the hand's box, as big as a card of that zone (or as the card it left)
    expect(g[0]!.to.x + g[0]!.to.w / 2).toBeCloseTo(110);
    expect(g[0]!.to.y + g[0]!.to.h / 2).toBeCloseTo(30);
  });

  it("a face flag without a handle never makes a face ghost", () => {
    const g = planGhosts([mv(end(1, "deck"), end(1, "hand"), null, true, true)], places({ zone }));
    expect(g[0]).toMatchObject({ faceFrom: false, faceTo: false });
  });

  it("life taken: from the life stack to the hand", () => {
    const g = planGhosts([mv(end(0, "life"), end(0, "hand"), 3, false, true)], places({ after: () => r(20, 520), zone }));
    expect(g[0]!.from.x).toBeGreaterThanOrEqual(zones["0:life"]!.box.x);
    expect(g[0]).toMatchObject({ faceFrom: false, faceTo: true });
    // life cards are drawn sideways: the card leaves turned a quarter turn and straightens on the way to the hand
    expect(g[0]!.from.turn).toBe(90);
    expect(ghostGeometry(g[0]!).up0).toEqual({ w: 80, h: 112 });
    expect(ghostPose(g[0]!, 0).rot).toBe(90);
    expect(ghostPose(g[0]!, 1).rot).toBe(0);
  });

  it("a DON given to a unit flies to the unit's attached strip, and one taken off flies from it", () => {
    const give = planGhosts([mv(end(0, "cost-area"), end(0, "character", 5), 11, true, true)], places({ before: () => r(100, 800, 60, 84), afterAttached: (h) => (h === 5 ? r(400, 330, 60, 14) : undefined) }));
    // it keeps card shape (70% of the DON), centred on the strip, and fades into it
    expect(give[0]!.to).toEqual({ x: 400 + 30 - 21, y: 330 + 7 - 29.4, w: 42, h: 58.8 });
    expect(give[0]!.tuckTo).toBe(true);
    expect(ghostPose(give[0]!, 1).fade).toBe(0);
    expect(ghostPose(give[0]!, 0.5).fade).toBe(1);
    const off = planGhosts([mv(end(0, "character", 5), end(0, "cost-area"), 11, true, true)], places({ beforeAttached: (h) => (h === 5 ? r(400, 330, 60, 14) : undefined), after: () => r(100, 800, 60, 84) }));
    expect(off[0]!.from).toMatchObject({ w: 42, h: 58.8 });
    expect(off[0]!.tuckFrom).toBe(true);
    expect(ghostPose(off[0]!, 0).fade).toBe(0);
    expect(ghostPose(off[0]!, 1).fade).toBe(1);
  });

  it("moves that cannot be placed at both ends, or that did not travel, are left out", () => {
    expect(planGhosts([mv(end(0, "hand"), end(0, "trash"), 1, true, true)], places())).toEqual([]);
    expect(planGhosts([mv(end(0, "hand"), end(0, "trash"), 1, true, true)], places({ before: () => r(5, 5), after: () => r(5, 5) }))).toEqual([]);
  });

  it("past the cap the first ones fly, quickly one after another, and the rest are left to snap", () => {
    const one = mv(end(1, "deck"), end(1, "hand"), null);
    const over = planGhosts(Array(MAX_ANIMATED + 5).fill(one), places({ zone }), { ms: 800 });
    expect(over).toHaveLength(MAX_ANIMATED);
    expect(over[1]!.delay).toBeLessThan(over[2]!.delay);
    // quick: 12 cards launch within a quarter of one flight
    expect(over[MAX_ANIMATED - 1]!.delay).toBeLessThanOrEqual(200);
    expect(planGhosts(Array(MAX_ANIMATED).fill(one), places({ zone }))).toHaveLength(MAX_ANIMATED);
    expect(planGhosts(undefined, places({ zone }))).toEqual([]);
    expect(planGhosts([], places({ zone }))).toEqual([]);
  });

  it("cards of one step launch 80 ms apart, cut so the whole step stays within a quarter longer than one flight", () => {
    const one = mv(end(1, "deck"), end(1, "hand"), null);
    const three = planGhosts(Array(3).fill(one), places({ zone }), { ms: 800 });
    expect(three.map((g) => g.delay)).toEqual([0, 80, 160]);
    const ten = planGhosts(Array(10).fill(one), places({ zone }), { ms: 800 });
    expect(ten[9]!.delay).toBeLessThanOrEqual(200);
    expect(ten.map((g) => g.delay)).toEqual([...ten.map((g) => g.delay)].sort((a, b) => a - b));
    // a faster setting shortens the stagger with it
    const fast = planGhosts(Array(10).fill(one), places({ zone }), { ms: 400 });
    expect(fast[9]!.delay).toBeLessThanOrEqual(100);
    expect(staggerStep(1, 800)).toBe(0);
    expect(staggerStep(2, 800)).toBe(80);
  });

  it("the flight starts at the identical card the player used, not the one the engine named", () => {
    // DON 11 is the one the engine lists; the player dragged DON 13 (third in the row)
    const boxes: Record<number, Rect> = { 11: r(100, 800, 60, 84), 12: r(130, 800, 60, 84), 13: r(160, 800, 60, 84) };
    const p = places({ before: (h) => boxes[h], afterAttached: (h) => (h === 5 ? r(400, 330, 60, 14) : undefined) });
    const m = mv(end(0, "cost-area"), end(0, "character", 5), 11, true, true);
    expect(planGhosts([m], p)[0]!.from).toEqual(boxes[11]);
    expect(planGhosts([m], p, { origins: new Map([[11, 13]]) })[0]!.from).toEqual(boxes[13]);
    // an override for another card changes nothing; one that cannot be placed falls back to the named card
    expect(planGhosts([m], p, { origins: new Map([[99, 13]]) })[0]!.from).toEqual(boxes[11]);
    expect(planGhosts([m], p, { origins: new Map([[11, 77]]) })[0]!.from).toEqual(boxes[11]);
    // a card taken off a unit still starts at its strip
    const off = mv(end(0, "character", 5), end(0, "cost-area"), 11, true, true);
    const q = places({ beforeAttached: () => r(400, 330, 60, 14), before: (h) => boxes[h], after: () => r(100, 800, 60, 84) });
    expect(planGhosts([off], q, { origins: new Map([[11, 13]]) })[0]!.from.x).toBeCloseTo(409);
  });

  it("a ghost knows where it lands (zone, and the unit it goes under)", () => {
    const g = planGhosts([mv(end(0, "cost-area"), end(0, "character", 5), 11, true, true)], places({ before: () => r(100, 800, 60, 84), afterAttached: () => r(400, 330, 60, 14) }));
    expect(g[0]!.toEnd).toEqual({ seat: 0, zone: "character", host: 5 });
  });

  it("every ghost of one update has its own key", () => {
    const g = planGhosts(Array(3).fill(mv(end(1, "deck"), end(1, "hand"), null)), places({ zone }));
    expect(new Set(g.map((x) => x.key)).size).toBe(3);
  });
});

describe("planGhosts into a stack", () => {
  /** A stack of `n` slots, 30 px apart going down, drawn sideways (the box is wider than tall). */
  const stackPlaces = (n: number): Places =>
    places({
      zone,
      slotCount: (seat, z) => (seat === 0 && z === "life" ? n : undefined),
      slot: (seat, z, i) => (seat === 0 && z === "life" && i >= 0 && i < n ? { x: 20, y: 100 + i * 30, w: 112, h: 80 } : undefined),
    });
  const deal = (k: number) => Array.from({ length: k }, () => mv(end(0, "deck"), end(0, "life"), null));

  it("each hidden card goes to the exact slot it ends in: the last slots, first dealt card in the lowest", () => {
    const g = planGhosts(deal(5), stackPlaces(5));
    expect(g.map((x) => x.toSlot)).toEqual([0, 1, 2, 3, 4]);
    expect(g.map((x) => x.to.y)).toEqual([100, 130, 160, 190, 220]);
    // the box is the slot's box, not the zone's middle, and the sideways card keeps its quarter turn
    expect(g[0]!.to).toMatchObject({ x: 20, w: 112, h: 80 });
    expect(g[4]!.toEnd).toEqual({ seat: 0, zone: "life" });
  });

  it("a card added to a pile that already has cards takes the next slot, not the middle of the zone", () => {
    const g = planGhosts(deal(1), stackPlaces(4));
    expect(g).toHaveLength(1);
    expect(g[0]!.toSlot).toBe(3);
    expect(g[0]!.to.y).toBe(190);
  });

  it("the pile builds up in slot order: launch delays rise with the slot", () => {
    const g = planGhosts(deal(5), stackPlaces(5), { ms: 800 });
    expect(g.map((x) => x.delay)).toEqual([...g.map((x) => x.delay)].sort((a, b) => a - b));
    expect(g[0]!.delay).toBe(0);
    expect(g[4]!.delay).toBeLessThanOrEqual(200);
  });

  it("a card the viewer can see lands at its own slot box (its handle's place)", () => {
    const g = planGhosts([mv(end(0, "deck"), end(0, "life"), 9, false, false)], { ...stackPlaces(3), after: () => r(20, 160, 112, 80) });
    expect(g[0]!.to.y).toBe(160);
    expect(g[0]!.toSlot).toBeUndefined();
  });

  it("past the cap only the first MAX_ANIMATED fly, into the last slots; the lower ones are already there", () => {
    const total = MAX_ANIMATED + 3;
    const g = planGhosts(deal(total), stackPlaces(total));
    expect(g).toHaveLength(MAX_ANIMATED);
    expect(g.map((x) => x.toSlot)).toEqual(Array.from({ length: MAX_ANIMATED }, (_, i) => total - MAX_ANIMATED + i));
  });

  it("a zone that is not a stack keeps going to the zone's middle, with no slot", () => {
    const g = planGhosts([mv(end(0, "deck"), end(0, "hand"), null)], stackPlaces(5));
    expect(g[0]!.toSlot).toBeUndefined();
  });
});

describe("ghostPose", () => {
  const g = { from: r(100, 600, 80, 112), to: r(500, 200, 80, 112), faceFrom: false, faceTo: false };
  it("starts at the start, ends at the end, and does not travel in a straight line", () => {
    expect(ghostPose(g, 0)).toMatchObject({ sx: 1, sy: 1, rot: 0, lift: 0, flip: 0 });
    expect(Math.abs(ghostPose(g, 0).x) + Math.abs(ghostPose(g, 0).y)).toBe(0);
    const end = ghostPose(g, 1);
    expect(end.x).toBeCloseTo(400);
    expect(end.y).toBeCloseTo(-400);
    // halfway the card is off the straight line (which would be x = 200, y = -200), on the upper side, lifted and a little bigger
    const mid = ghostPose(g, 0.5);
    const off = (mid.x - 200) * (-400) / Math.hypot(400, 400) - (mid.y + 200) * 400 / Math.hypot(400, 400);
    expect(Math.abs(off)).toBeGreaterThan(20);
    expect(mid.y).toBeLessThan(-200 + 1);
    expect(mid.lift).toBeCloseTo(1);
    expect(mid.sx).toBeGreaterThan(1.1);
  });
  it("a spring may go past the end and settle back without lifting", () => {
    const over = ghostPose(g, 1.05);
    expect(over.lift).toBeCloseTo(0);
    expect(over.x).toBeGreaterThan(400);
  });
  it("turns smoothly between a resting and an upright card, and sizes from the upright size", () => {
    const rest = { from: { ...r(100, 600, 112, 80), turn: 90 }, to: r(500, 200, 80, 112), faceFrom: true, faceTo: true };
    const geo = ghostGeometry(rest);
    expect(geo.up0).toEqual({ w: 80, h: 112 });
    expect(geo.rot0).toBe(90);
    expect(ghostPose(rest, 0).rot).toBe(90);
    expect(ghostPose(rest, 0.5).rot).toBeCloseTo(45);
    expect(ghostPose(rest, 1).rot).toBe(0);
    expect(ghostPose(rest, 1).sx).toBeCloseTo(1);
  });
  it("turns over only when the card changes side", () => {
    expect(ghostPose({ ...g, faceFrom: false, faceTo: true }, 0.5).flip).toBeCloseTo(90);
    expect(ghostPose({ ...g, faceFrom: false, faceTo: true }, 1.2).flip).toBe(180);
    expect(ghostPose({ ...g, faceFrom: true, faceTo: true }, 0.5).flip).toBe(0);
  });
  it("a short hop bulges little", () => {
    const short = { ...g, to: r(110, 600, 80, 112) };
    expect(Math.abs(ghostPose(short, 0.5).y)).toBeLessThan(5);
  });
});

interface TC {
  handle: number;
  id: string;
  rested: boolean;
  mods: never[];
  attached: TC[];
}
const card = (handle: number, id: string, attached: TC[] = []): TC => ({ handle, id, rested: false, mods: [], attached });
const viewOf = (cards: TC[]): View =>
  ({ viewer: 0, turn: 1, active: 0, phase: "main", decision_maker: 0, result: null, prompt: null, legal_choices: [], players: [{ seat: 0, alive: true, counters: [], zones: [{ name: "character", count: cards.length, cards }] }] }) as unknown as View;

describe("ghostFace", () => {
  const g = (handle: number | null, faceFrom: boolean, faceTo: boolean) => ({ key: "k", handle, from: r(0, 0), to: r(9, 9), faceFrom, faceTo, fromZone: "deck", toEnd: { seat: 0, zone: "z" }, tuckTo: false, tuckFrom: false, delay: 0 });
  it("finds a card, a unit's attached card too", () => {
    const v = viewOf([card(1, "U", [card(2, "D")])]);
    expect(findCard(v, 2)?.id).toBe("D");
    expect(findCard(v, 3)).toBeUndefined();
  });
  it("gives a face only for a card with a handle that a view shows, preferring the new view", () => {
    const next = viewOf([card(1, "NOW")]);
    const prev = viewOf([card(1, "OLD"), card(4, "GONE")]);
    expect(ghostFace(g(1, false, true), next, prev)?.id).toBe("NOW");
    expect(ghostFace(g(4, true, false), next, prev)?.id).toBe("GONE");
    expect(ghostFace(g(null, true, true), next, prev)).toBeNull();
    expect(ghostFace(g(1, false, false), next, prev)).toBeNull();
    expect(ghostFace(g(8, true, true), next, prev)).toBeNull();
  });
});

describe("a card taken from a stack, waiting for its owner's answer", () => {
  const face = { handle: 5, id: "D-1", rested: false } as unknown as CardView;
  const viewWith = (over: Partial<View> = {}): View =>
    ({ viewer: 0, prompt: { purpose: "taken", options: [] }, players: [{ seat: 0, zones: [{ name: "hand", count: 1, cards: [face] }] }, { seat: 1, zones: [{ name: "hand", count: 1 }] }], ...over }) as unknown as View;
  const taken = (player: number, source: number | null, card: string | null): PendingObs => ({ kind: "taken", player, source, card });

  it("the owner gets the card and its face (found in the view)", () => {
    const h = takenHold(viewWith(), [taken(0, 5, "D-1")]);
    expect(h.all).toEqual([5]);
    expect(h.current).toMatchObject({ handle: 5, seat: 0, face: { id: "D-1" } });
  });

  it("the owner can flip a checked card before it enters the hand", () => {
    const view = viewWith({ players: [{ seat: 0, zones: [{ name: "hand", count: 0, cards: [] }, { name: "damage-check", count: 1, cards: [face] }] }] as unknown as View["players"] });
    expect(takenHold(view, [taken(0, 5, "D-1")]).current?.face.id).toBe("D-1");
  });

  it("the opponent's view has no handle and no face, so nothing is held or shown", () => {
    expect(takenHold(viewWith({ viewer: 1 }), [taken(0, null, null)])).toEqual({ current: null, all: [] });
    // even if a stray entry named the card, a card of another seat is never turned up for this viewer
    expect(takenHold(viewWith({ viewer: 1 }), [taken(0, 5, "D-1")])).toEqual({ current: null, all: [] });
  });

  it("nothing is held when no such question is open, or the view does not show the card", () => {
    expect(takenHold(viewWith({ prompt: null }), [taken(0, 5, "D-1")]).current).toBeNull();
    expect(takenHold(viewWith(), [taken(0, 99, "D-1")]).current).toBeNull();
    expect(takenHold(viewWith(), undefined).all).toEqual([]);
  });

  it("with several taken cards, the question open is the last queued one; all of them wait", () => {
    const view = viewWith({ players: [{ seat: 0, zones: [{ name: "hand", count: 2, cards: [face, { ...face, handle: 6 }] }] }] as unknown as View["players"] });
    const h = takenHold(view, [taken(0, 5, "D-1"), taken(0, 6, "D-1")]);
    expect(h.all).toEqual([5, 6]);
    expect(h.current!.handle).toBe(6);
  });

  it("splitHeld keeps the held cards' moves back and lets the others fly", () => {
    const a = mv(end(0, "life"), end(0, "hand"), 5, false, true);
    const b = mv(end(1, "deck"), end(1, "hand"), null);
    expect(splitHeld([a, b], [5])).toEqual({ now: [b], held: [a] });
    expect(splitHeld(undefined, [5])).toEqual({ now: [], held: [] });
  });

  it("is shown over the top slot of its stack, or the middle of the box when the stack is empty", () => {
    const slots = [r(10, 100), r(10, 140), r(10, 180)];
    expect(takenAnchor(places({ slotCount: () => 3, slot: (_s, _z, i) => slots[i], zone }), 0, "life")).toEqual(slots[2]);
    const empty = takenAnchor(places({ slotCount: () => 0, zone }), 0, "life")!;
    expect(empty.x + empty.w / 2).toBeCloseTo(70);
  });

  it("turns from the back to the face", () => {
    expect(flipAngle(0)).toBe(180);
    expect(flipAngle(0.5)).toBe(90);
    expect(flipAngle(1)).toBe(0);
    expect(flipAngle(2)).toBe(0);
  });
});

describe("opponent hand window", () => {
  it("keeps a full upper sleeve on the board while it flies to the discard pile", () => {
    const from = { ...r(760, 60, 50, 70), handCrop: 0 };
    const move = { from, to: r(240, 96, 100, 140), faceFrom: false, faceTo: true };
    for (let i = 0; i <= 100; i++) {
      const frame = ghostPose(move, i / 100);
      expect(from.y + frame.y + from.h * (1 - frame.sy) / 2).toBeGreaterThanOrEqual(from.y);
    }
  });
  const upper = { ...r(788, -55, 97, 136), handCrop: 0.5 };
  it.each([["draw", r(234, 247, 97, 136), upper], ["discard", upper, r(234, 88, 97, 136)], ["play", upper, r(931, 247, 97, 136)]] as const)(
    "keeps every frame on the mat and matches the cropped sleeve on %s", (_, from, to) => {
      const g = { from, to, faceFrom: false, faceTo: from === upper };
      expect(ghostPose(g, 0).crop).toBe(from === upper ? 0.5 : 0);
      expect(ghostPose(g, 1).crop).toBe(to === upper ? 0.5 : 0);
      expect(ghostPose(g, 0.5).crop).toBe(0);
      for (let i = 0; i <= 100; i++) {
        const frame = ghostPose(g, i / 100);
        const top = from.y + frame.y + from.h * (1 - frame.sy) / 2;
        const visibleTop = top + from.h * frame.sy * frame.crop;
        expect(visibleTop).toBeCloseTo(Math.max(13, top));
      }
    },
  );
});

describe("opponent Life through a private damage check", () => {
  const life = end(1, "life"), check = end(1, "damage-check"), hand = end(1, "hand");
  const first = { ...r(1050, 270, 112, 80), turn: 90 };
  const second = { ...first, y: 255 };
  const arrival = { ...r(730, -56), handCrop: .5 };
  const before = places({ beforeSlot: (_, name, depth) => name === "life" ? [first, second][depth] : undefined });
  const after = places({ slotCount: () => 5, slot: (_, name, i) => name === "hand" && i === 4 ? arrival : undefined });

  it("waits for the answer and flies the back to its new hand slot, even for the last Life", () => {
    const waiting = new Map<number, Rect[]>();
    const take = [mv(life, check, null)];
    expect(planGhosts(take, withLifeOrigins(before, take, 0, "life", waiting))).toEqual([]);
    const moves = [mv(check, hand, null)];
    expect(planGhosts(moves, withLifeOrigins(after, moves, 0, "life", waiting))).toMatchObject([{
      handle: null, faceFrom: false, faceTo: false, from: first, to: arrival, toSlot: 4,
    }]);
    expect(waiting.size).toBe(0);
  });

  it("consumes the Trigger origin without faking a hand arrival and keeps the next card separate", () => {
    const waiting = new Map<number, Rect[]>();
    withLifeOrigins(before, [mv(life, check, null), mv(life, check, null)], 0, "life", waiting);
    const trigger = [mv(check, end(1, "resolving"), 88, false, true)];
    expect(planGhosts(trigger, withLifeOrigins(after, trigger, 0, "life", waiting))).toEqual([]);
    const moves = [mv(check, hand, null)];
    expect(planGhosts(moves, withLifeOrigins(after, moves, 0, "life", waiting))[0]?.from).toEqual(second);
    expect(planGhosts(moves, withLifeOrigins(after, moves, 0, "life", waiting))).toEqual([]);
  });
});

it("uses the two picked positions only after the engine moves the cards", () => {
  const legal = [0, 1, 2, 3, 4, 6].map(index => ({ type: "mode" as const, index }));
  expect(blindSlots(7, legal, 1, 2)).toEqual([5, 1]);
  expect(blindSlots(7, legal, 5, 2)).toEqual([]);
  expect(blindSlots(7, legal, 1, 0)).toEqual([]);
  expect(blindSlots(7, legal, 1, 1)).toEqual([]);
});
