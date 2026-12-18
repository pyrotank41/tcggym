// Standard 52-card deck ids, as the knock-rummy packs name them: rank then suit, e.g. `AS`, `10H`, `QD`.

export type Suit = "S" | "H" | "D" | "C";
export interface ParsedCard {
  id: string;
  /** 1 (ace) to 13 (king). */
  rank: number;
  /** The corner index: A, 2-10, J, Q, K. */
  rankLabel: string;
  suit: Suit;
  red: boolean;
  /** Deadwood value: ace 1, pip cards their number, courts 10. */
  value: number;
}

const RANKS = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"] as const;
const RANK_NAMES = ["Ace", "2", "3", "4", "5", "6", "7", "8", "9", "10", "Jack", "Queen", "King"];
export const SUITS: readonly Suit[] = ["S", "H", "D", "C"];
export const SUIT_NAMES: Record<Suit, string> = { S: "spades", H: "hearts", D: "diamonds", C: "clubs" };
export const SUIT_SYMBOLS: Record<Suit, string> = { S: "♠", H: "♥", D: "♦", C: "♣" };
const ID = /^(A|[2-9]|10|J|Q|K)(S|H|D|C)$/;

/** The card behind an id, or null when the id is not one of the 52. */
export function parseCard(id: string): ParsedCard | null {
  const m = ID.exec(id);
  if (!m) return null;
  const rank = RANKS.indexOf(m[1] as (typeof RANKS)[number]) + 1;
  const suit = m[2] as Suit;
  return { id, rank, rankLabel: m[1]!, suit, red: suit === "H" || suit === "D", value: Math.min(rank, 10) };
}

/** Every id of the deck, suit by suit. */
export const ALL_CARDS: readonly string[] = SUITS.flatMap((s) => RANKS.map((r) => r + s));

/** "7 of hearts", "Queen of spades". */
export function cardName(id: string): string {
  const c = parseCard(id);
  return c ? `${RANK_NAMES[c.rank - 1]} of ${SUIT_NAMES[c.suit]}` : id;
}

/** Short form for prose: "7♥", "Q♠". */
export function cardShort(id: string): string {
  const c = parseCard(id);
  return c ? c.rankLabel + SUIT_SYMBOLS[c.suit] : id;
}

/**
 * Least deadwood points the given cards can be left with (sets of 3-4 of a rank, runs of 3+ in a suit, aces low).
 * Display hint only: the engine decides every arrangement; the table uses this to name a knock that would be gin.
 */
export function leastDeadwood(ids: readonly string[]): number {
  const cards = ids.map(parseCard).filter((c): c is ParsedCard => c !== null);
  const n = cards.length;
  const melds: number[] = [];
  for (let r = 1; r <= 13; r++) {
    const same = cards.map((c, i) => (c.rank === r ? i : -1)).filter((i) => i >= 0);
    if (same.length >= 3) {
      const all = same.reduce((m, i) => m | (1 << i), 0);
      melds.push(all);
      if (same.length === 4) for (const leave of same) melds.push(all & ~(1 << leave));
    }
  }
  for (const s of SUITS) {
    const at = new Map(cards.map((c, i) => [c, i] as const).filter(([c]) => c.suit === s).map(([c, i]) => [c.rank, i]));
    for (let start = 1; start <= 11; start++) {
      let mask = 0;
      for (let r = start; r <= 13 && at.has(r); r++) {
        mask |= 1 << at.get(r)!;
        if (r - start >= 2) melds.push(mask);
      }
    }
  }
  const memo = new Map<number, number>();
  const best = (used: number): number => {
    let first = 0;
    while (first < n && used & (1 << first)) first++;
    if (first === n) return 0;
    const known = memo.get(used);
    if (known !== undefined) return known;
    let low = cards[first]!.value + best(used | (1 << first));
    for (const m of melds) if (m & (1 << first) && !(m & used)) low = Math.min(low, best(used | m));
    memo.set(used, low);
    return low;
  };
  return best(0);
}
