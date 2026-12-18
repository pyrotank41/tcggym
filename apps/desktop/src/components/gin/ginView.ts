// Reading a knock-rummy View: the shared table zones, seat counters, the legal choices by meaning, and the hand grouped by melds.
// Only fields of the View are read; nothing here knows more than the viewer does.
import type { CardView, Choice, MeldKind, PackInfo, View, ZoneView } from "@tcggym/engine-client";
import { cardShort, leastDeadwood } from "./cards.ts";

export const KNOCK_RUMMY = "knock-rummy";
export const isGinPack = (pack: PackInfo | null | undefined) => pack?.family === KNOCK_RUMMY;

export const tableZone = (view: View, name: string): ZoneView | undefined => view.table?.find((z) => z.name === name);
export const handZone = (view: View, seat: number): ZoneView | undefined =>
  view.players[seat]?.zones.find((z) => z.name === "hand");
export const counter = (view: View, seat: number, name: string): number =>
  view.players[seat]?.counters.find((c) => c.name === name)?.value ?? 0;

/** The legal choices of the viewer, sorted by what they mean at a knock-rummy table. */
export interface GinChoices {
  stock: Choice | null;
  discardPile: Choice | null;
  pass: Choice | null;
  knock: Choice | null;
  cancel: Choice | null;
  done: Choice | null;
  /** Hand cards that may be picked now (discard, knock discard or lay-off), by handle. */
  select: Map<number, Choice>;
}
export function ginChoices(view: View): GinChoices {
  const out: GinChoices = { stock: null, discardPile: null, pass: null, knock: null, cancel: null, done: null, select: new Map() };
  for (const c of view.legal_choices) {
    if (c.type === "mode" && c.index === 0) out.stock = c;
    else if (c.type === "mode" && c.index === 1) out.discardPile = c;
    else if (c.type === "pass") out.pass = c;
    else if (c.type === "answer") (c.yes ? (out.knock = c) : (out.cancel = c));
    else if (c.type === "end-phase") out.done = c;
    else if (c.type === "select") out.select.set(c.card, c);
  }
  return out;
}

/** The number of the hand being played (or, once the match is over, of the last one). */
export function handNumber(view: View): number {
  if (view.deal && !view.result) return view.deal.hand;
  const r = view.round;
  if (!r) return 1;
  return r.status === "laying-off" || view.result ? r.hand : r.hand + 1;
}

/** The dealer of the hand being played: `View.deal` names it; an older view falls back to the last summary. */
export function dealerSeat(view: View): number | null {
  if (view.deal && !view.result) return view.deal.dealer;
  const r = view.round;
  if (!r) return null;
  if (r.status === "scored" && !view.result) return r.winner ?? r.dealer;
  return r.dealer;
}

export interface HandGroup {
  kind: MeldKind | "deadwood" | "hand";
  cards: CardView[];
}
/** The viewer's hand, grouped by the arrangement in `View.melds` (melds first, then deadwood); a plain row without one. */
export function handGroups(view: View): HandGroup[] {
  const cards = handZone(view, view.viewer)?.cards ?? [];
  const melds = view.melds;
  if (!melds) return cards.length ? [{ kind: "hand", cards }] : [];
  const byHandle = new Map(cards.map((c) => [c.handle, c]));
  const used = new Set<number>();
  const take = (list: CardView[]) => list.flatMap((c) => {
    const card = byHandle.get(c.handle);
    if (!card || used.has(c.handle)) return [];
    used.add(c.handle);
    return [card];
  });
  const groups: HandGroup[] = melds.melds.map((m) => ({ kind: m.kind, cards: take(m.cards) })).filter((g) => g.cards.length);
  const rest = [...take(melds.deadwood), ...cards.filter((c) => !used.has(c.handle))];
  if (rest.length) groups.push({ kind: "deadwood", cards: rest });
  return groups;
}

/** Deadwood left after discarding each pickable hand card (a hint the table shows; the engine decides). */
export function deadwoodAfter(view: View, handles: Iterable<number>): Map<number, number> {
  const cards = handZone(view, view.viewer)?.cards ?? [];
  const out = new Map<number, number>();
  for (const h of handles) out.set(h, leastDeadwood(cards.filter((c) => c.handle !== h).map((c) => c.id)));
  return out;
}

/** How many cards have been laid off on the knocker's melds so far in the hand being laid off. */
export function laidOffCount(view: View): number {
  const r = view.round;
  if (!r || r.status !== "laying-off" || r.knocker === null) return 0;
  return r.seats[r.knocker]?.melds.reduce((n, m) => n + (m.laid_off?.length ?? 0), 0) ?? 0;
}

/**
 * True at the first decision of a hand that follows a finished hand (or at the end of the match): the moment the round summary is news.
 * A replay shows the summary only here, not over the rest of the next hand.
 */
export function atHandEnd(view: View): boolean {
  if (view.result) return true;
  const r = view.round;
  if (!r || (r.status !== "scored" && r.status !== "void")) return false;
  if (view.phase !== "offer-upcard" || (tableZone(view, "discard")?.count ?? 0) !== 1) return false;
  const dealer = dealerSeat(view);
  return dealer === null || view.decision_maker === 1 - dealer;
}

export const seatName = (names: readonly string[] | undefined, seat: number) => names?.[seat] ?? `Player ${seat + 1}`;
const is = (name: string) => (name === "You" ? "are" : "is");

/** One short line saying whose turn it is and what to do. */
export function statusLine(view: View, names: readonly string[] | undefined, canAct: boolean): string {
  const ch = ginChoices(view);
  if (view.result) {
    const w = view.result.winner;
    if (w === null) return "The match is over.";
    const name = seatName(names, w);
    return name === "You" ? "You win the match." : `${name} wins the match.`;
  }
  const who = view.decision_maker;
  if (who === null) return "";
  const top = tableZone(view, "discard")?.cards?.at(-1);
  const knocker = view.round?.status === "laying-off" && view.round.knocker !== null ? seatName(names, view.round.knocker) : "the knocker";
  if (who === view.viewer && canAct) {
    switch (view.phase) {
      case "offer-upcard": return `Take the upcard${top ? ` (${cardShort(top.id)})` : ""}, or pass.`;
      case "draw": return ch.discardPile ? `Draw from the stock, or take the ${top ? cardShort(top.id) : "top discard"}.` : "Draw from the stock.";
      case "discard": return ch.knock ? "Discard a card, or knock." : "Discard a card.";
      case "knock-discard": return "Choose the card to discard face down.";
      case "lay-off": return ch.select.size ? `Lay off cards on ${knocker === "You" ? "your" : knocker + "'s"} melds, then press Done.`
        : `${laidOffCount(view) > 0 ? "No more cards" : "No cards"} to lay off. Press Done.`;
      default: return "Your move.";
    }
  }
  const name = seatName(names, who);
  switch (view.phase) {
    case "offer-upcard": return `${name} ${is(name)} deciding on the upcard.`;
    case "draw": return `${name} ${is(name)} drawing.`;
    case "discard": return `${name} ${is(name)} choosing a discard.`;
    case "knock-discard": return `${name} ${is(name)} knocking.`;
    case "lay-off": return `${name} ${is(name)} laying off.`;
    default: return `${name} to move.`;
  }
}
