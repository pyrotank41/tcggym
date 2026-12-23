import type { CardInfo, DeckRulesInfo, LocalDeck } from "@tcggym/engine-client";
import { leaderOf, sortDeckEntries } from "./decks.ts";

/** Copies drawn one behind another. A bigger stack also says its number. */
export const MAX_LAYERS = 4;
/** How far each copy sticks out behind the one in front, as a share of the card's width. */
export const PEEK = 0.075;
const RATIO = 7 / 5;
const GAP = 0.16;

export interface ShowcaseCard { id: string; card?: CardInfo; count: number; leader: boolean }

/**
 * What the deck view shows: the Leader first (if the game has one), then every card by cost. Cards of equal cost, and
 * games without costs, keep the deck list's order. Cards the rules add themselves are left out; cards this pack doesn't
 * know come last.
 */
export function showcaseCards(deck: LocalDeck, byId: Map<string, CardInfo>, rules: DeckRulesInfo): ShowcaseCard[] {
  const added = new Set(rules.fixed_cards.map(([id]) => id));
  const counts = new Map<string, number>();
  for (const [id, n] of deck.cards) if (n > 0 && !added.has(id)) counts.set(id, (counts.get(id) ?? 0) + n);
  const leader = leaderOf(deck, byId, rules)?.id;
  const known = sortDeckEntries([...counts], byId, rules)
    .map(({ card, count }) => ({ id: card.id, card, count, leader: card.id === leader }))
    .sort((a, b) => Number(b.leader) - Number(a.leader) || (a.card.stats.cost ?? -1) - (b.card.stats.cost ?? -1));
  const unknown = [...counts].filter(([id]) => !byId.has(id)).map(([id, count]) => ({ id, count, leader: false }));
  return [...known, ...unknown];
}

export interface Place { row: number; col: number; x: number; y: number }
export interface StackLayout { card: number; places: Place[] }

/**
 * The biggest card size at which every stack fits the area without scrolling, and where each stack goes, row by row.
 * `corner` keeps the lower right free: rows that would reach into it stop short of it.
 */
export function fitStacks({ width, height, count, layers, max, corner }: {
  width: number; height: number; count: number;
  /** Copies in the tallest stack, so every stack gets the same room. */
  layers: number;
  /** The widest a card may be. */
  max: number;
  corner?: { width: number; height: number };
}): StackLayout {
  if (!count) return { card: 0, places: [] };
  let lone: StackLayout | undefined;
  const peek = 1 + PEEK * (Math.min(MAX_LAYERS, Math.max(1, layers)) - 1);
  for (let card = Math.floor(Math.min(max, width / peek)); card > 0; card--) {
    const gap = card * GAP;
    const [w, h] = [card * peek, card * (RATIO + peek - 1)];
    const places: Place[] = [];
    for (let row = 0; places.length < count; row++) {
      const y = row * (h + gap);
      if (y + h > height) break;
      const room = corner && y + h > height - corner.height ? width - corner.width : width;
      const cols = Math.floor((room + gap) / (w + gap));
      for (let col = 0; col < cols && places.length < count; col++) places.push({ row, col, x: col * (w + gap), y });
    }
    if (lone && card < lone.card * 0.88) break;
    if (places.length < count) continue;
    const rows = places.at(-1)!.row + 1;
    // One card alone in the last row looks like a mistake: a slightly smaller size may close the row.
    if (rows > 1 && places.at(-1)!.col === 0) { lone ??= { card, places }; continue; }
    // Spare height goes between the rows.
    const spread = corner || rows < 2 ? 0 : Math.min(gap * 1.2, (height - rows * h) / (rows - 1) - gap);
    return { card, places: places.map((p) => ({ ...p, y: p.y + p.row * spread })) };
  }
  return lone ?? { card: 0, places: Array.from({ length: count }, (_, col) => ({ row: 0, col, x: 0, y: 0 })) };
}

/** Where an arrow key goes from stack `at`. Up and Down keep the column, or take the end of a shorter row. */
export function stepStack(places: Place[], at: number, key: string): number {
  const from = places[at];
  if (key === "Home") return 0;
  if (key === "End") return Math.max(0, places.length - 1);
  if (key === "ArrowLeft") return Math.max(0, at - 1);
  if (key === "ArrowRight") return Math.min(places.length - 1, at + 1);
  if (!from || (key !== "ArrowUp" && key !== "ArrowDown")) return at;
  const row = from.row + (key === "ArrowDown" ? 1 : -1);
  const there = places.flatMap((p, i) => p.row === row && p.col <= from.col ? [i] : []);
  return there.at(-1) ?? at;
}
