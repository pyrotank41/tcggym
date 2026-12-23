import { describe, expect, it } from "vitest";
import { FAKE_PACK, type CardInfo, type DeckRulesInfo, type LocalDeck } from "@tcggym/engine-client";
import { inferredRules } from "./decks.ts";
import { fitStacks, PEEK, showcaseCards, stepStack, type Place } from "./showcase.ts";

const deck = (cards: [string, number][]): LocalDeck => ({ id: "d", name: "D", cards });
const byId = new Map(FAKE_PACK.cards.map((c): [string, CardInfo] => [c.id, c]));
const plain = { ...inferredRules(FAKE_PACK), leader_kind: null };
const all = FAKE_PACK.cards.map((c): [string, number] => [c.id, 1]);

describe("showcaseCards", () => {
  it("goes by cost across kinds in a game without a Leader", () => {
    const shown = showcaseCards(deck([...all].reverse()), byId, plain);
    const costs = shown.map((c) => c.card!.stats.cost ?? -1);
    expect(costs).toEqual([...costs].sort((a, b) => a - b));
    expect(shown.some((c) => c.leader)).toBe(false);
  });
  it("puts the Leader first, merges repeated lines, drops added cards and keeps unknown ones last", () => {
    const rules: DeckRulesInfo = { ...plain, leader_kind: "spell", fixed_cards: [["F-003", 2]] };
    const shown = showcaseCards(deck([["nope", 2], ["F-002", 1], ["F-003", 2], ["F-002", 2], ["F-005", 1]]), byId, rules);
    expect(shown.map((c) => [c.id, c.count, c.leader])).toEqual([["F-005", 1, true], ["F-002", 3, false], ["nope", 2, false]]);
  });
});

describe("fitStacks", () => {
  const areas = [[1166, 940], [780, 610], [780, 690], [880, 780], [560, 440]] as const;
  it.each(areas)("fits any deck in %i × %i, with and without the free corner", (width, height) => {
    const wrong: string[] = [];
    for (let count = 1; count <= 60; count++) for (const layers of [1, 4, 20]) for (const corner of [undefined, { width: width * .42, height: height * .4 }]) {
      const { card, places } = fitStacks({ width, height, count, layers, corner, max: 320 });
      const say = (what: string) => wrong.push(`${what}: ${count} stacks of ${layers}${corner ? " with corner" : ""}`);
      if (places.length !== count || card <= 30) say("does not fit");
      const peek = card * PEEK * (Math.min(4, layers) - 1);
      const boxes = places.map(({ x, y }) => ({ x, y, r: x + card + peek, b: y + card * 1.4 + peek }));
      for (const [i, a] of boxes.entries()) {
        if (a.r > width + .01 || a.b > height + .01) say("runs outside");
        if (corner && a.r > width - corner.width + .01 && a.b > height - corner.height + .01) say("enters the corner");
        const next = boxes[i + 1];
        if (next && next.x < a.r && next.y < a.b) say("overlaps");
      }
    }
    expect(wrong).toEqual([]);
  });
  it("closes a row that would hold one card when that costs little", () => {
    const { places } = fitStacks({ width: 1166, height: 934, count: 16, layers: 4, max: 324, corner: { width: 498, height: 370 } });
    expect(places.filter((p) => p.row === places.at(-1)!.row).length).toBeGreaterThan(1);
  });
  it("accepts an empty deck", () => {
    expect(fitStacks({ width: 800, height: 600, count: 0, layers: 1, max: 200 }).places).toEqual([]);
  });
  it("still lists every card before the window has a size", () => {
    expect(fitStacks({ width: 0, height: 0, count: 3, layers: 1, max: 0 }).places).toHaveLength(3);
  });
});

it("moves by arrow key and stops at the edges and short rows", () => {
  const places: Place[] = [0, 1, 2, 3, 4].map((i) => ({ row: Math.floor(i / 3), col: i % 3, x: 0, y: 0 }));
  expect(stepStack(places, 2, "ArrowDown")).toBe(4);
  expect(stepStack(places, 4, "ArrowUp")).toBe(1);
  expect(stepStack(places, 4, "ArrowRight")).toBe(4);
  expect(stepStack(places, 0, "ArrowLeft")).toBe(0);
  expect(stepStack(places, 0, "ArrowUp")).toBe(0);
  expect(stepStack(places, 1, "End")).toBe(4);
  expect(stepStack(places, 4, "Home")).toBe(0);
});
