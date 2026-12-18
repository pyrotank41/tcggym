import { expect, it } from "vitest";
import { listingParts, listingText } from "./listing.ts";

const base = { pack_id: "gin-rummy", steps: 90, turn: 5, human_seat: 0 };
const modified = Date.UTC(2026, 11, 17, 12) / 1000;

it("names a Gin replay by game, players, date and result, without ids or deck names", () => {
  const row = { ...base, id: "hub-1a2b3c", decks: ["standard", "standard"], modified,
    label: { game: "Gin Rummy", players: ["You", "Built-in program"], detail: "You won 357–76" } };
  expect(listingText(row)).toBe("Gin Rummy · You vs Built-in program · 17 Dec 2026 · You won 357–76");
  expect(listingText(row)).not.toMatch(/hub-|standard|Turn/);
});

it("falls back to named decks for an older row and hides the shared standard deck", () => {
  const old = { ...base, id: "hub-ff", decks: ["standard", "standard"], modified: null };
  expect(listingParts(old)).toEqual([]);
  expect(listingText(old)).toBe("Saved match");
  expect(listingParts({ ...old, decks: ["red", "green"], modified })).toEqual(["red vs green", "17 Dec 2026"]);
});
