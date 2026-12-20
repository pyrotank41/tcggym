import type { Choice, Handle, PackInfo, View } from "@tcggym/engine-client";
import { cardIndex, choiceKey, optionChoice } from "./choices.ts";

/**
 * Which legal choices the board page cannot offer on the board or in the question panel. With the full list of moves switched
 * off these must still be reachable, so the question panel shows each of them as a plain button.
 *
 * A choice is reachable when the thing it needs is drawn and clickable:
 *  - play: the card is drawn (in the hand section or a placed zone; of a pile, only its top card);
 *  - attack: the attacker is drawn, and so is a unit target (a player target is the half itself and a button);
 *  - attach, activate: the unit is drawn in a zone that draws attached cards (that is where the small buttons are);
 *  - select, redirect, counter, trigger, answer, pass, seat: the open question lists it as an option (it is a card or a button there);
 *  - end-phase: the turn controls (the layout must list them).
 */
export function unreachableChoices(view: View, pack: PackInfo): Choice[] {
  const L = pack.layout;
  if (!L) return [];
  const { drawn, sections, placed, idx } = tableCards(view, L, pack.roles.hand);
  const inPrompt = new Set((view.prompt?.options ?? []).map(optionChoice).filter((c): c is Choice => c !== null).map(choiceKey));
  const out: Choice[] = [];
  for (const c of view.legal_choices) {
    let ok: boolean;
    switch (c.type) {
      case "end-phase":
        ok = sections.includes("controls");
        break;
      case "play":
        ok = drawn(c.card);
        break;
      case "attack":
        ok = drawn(c.attacker) && (c.target.kind === "player" || drawn(c.target.card));
        break;
      case "attach":
        // `behind` draws no give button: the resource is clicked (or dragged) and then the unit, so both must be drawn.
        ok = drawn(c.target, true) && (placed.get(idx.get(c.target)?.zone ?? "")?.attached !== "behind" || drawn(c.card));
        break;
      case "activate":
        ok = drawn(c.card, true);
        break;
      default:
        ok = inPrompt.has(choiceKey(c));
    }
    if (!ok) out.push(c);
  }
  return out;
}

/** Prompt choices that can be taken by clicking cards already shown on the table. */
export function boardPromptChoices(view: View, pack: PackInfo): Set<string> {
  const choices = new Set<string>();
  // Which DON!! a rule used: the question shows the different cards (for example the Double DON!! and a plain DON!!) itself.
  if (!pack.layout || !view.prompt || view.prompt.purpose === "resource-pick") return choices;
  const { drawn } = tableCards(view, pack.layout, pack.roles.hand);
  const legal = new Set(view.legal_choices.map(choiceKey));
  for (const option of view.prompt.options) {
    if (option.kind !== "card" && option.kind !== "counter" && option.kind !== "redirect"
      && option.kind !== "counter-to" && option.kind !== "trigger") continue;
    const choice = optionChoice(option);
    if (choice && legal.has(choiceKey(choice)) && drawn(option.card)) choices.add(choiceKey(choice));
  }
  return choices;
}

/** The amount can be picked from the mat when every resource and the recipient are visible there. */
export function boardRestedGift(view: View, pack: PackInfo) {
  const gift = view.prompt?.give_rested;
  if (gift?.max === undefined || gift.cards.length < gift.max || !pack.layout) return null;
  const { drawn } = tableCards(view, pack.layout, pack.roles.hand);
  return drawn(gift.target) && gift.cards.every((card) => drawn(card)) ? { ...gift, max: gift.max } : null;
}

function tableCards(view: View, layout: NonNullable<PackInfo["layout"]>, hand: string) {
  const bars = layout.sidebars ?? { left: [], right: ["session", "preview", "log", "prompt", "controls"] };
  const sections = [...(bars.left ?? []), ...(bars.right ?? [])];
  const placed = new Map(layout.zones.map((z) => [z.zone, z]));
  const idx = cardIndex(view);
  const drawn = (h: Handle, needAttached = false): boolean => {
    const l = idx.get(h);
    if (!l) return false;
    if (!needAttached && l.zone === hand && l.seat === view.viewer && sections.includes("hand")) return true;
    const pl = placed.get(l.zone);
    if (!pl || (needAttached && !pl.attached)) return false;
    if (pl.draw === "pile") {
      const cards = view.players.find((p) => p.seat === l.seat)?.zones.find((z) => z.name === l.zone)?.cards;
      return !!cards && cards[cards.length - 1]?.handle === h;
    }
    return true;
  };
  return { drawn, sections, placed, idx };
}

// A mixed pool with one unique card has exactly two outcomes. The engine accepts one
// representative for each. Leave other combinations and older servers on the usual prompt.
export function boardPayment(view: View, pack: PackInfo) {
  const pick = view.prompt?.resource_pick;
  const cards = pick?.payment_cards;
  if (pack.game !== "onepiece" || !pack.layout || !pack.attach || view.prompt?.purpose !== "resource-pick" ||
      pick?.kind !== "rest" || pick.owner !== view.viewer || !cards || pick.left < 1 || pick.left >= cards.length ||
      new Set(cards).size !== cards.length || view.legal_choices.length !== 2) return null;
  const { idx, drawn, placed } = tableCards(view, pack.layout, pack.roles.hand);
  if (placed.get(pack.attach.pool)?.draw !== "row") return null;
  const counts = new Map<string, number>();
  for (const h of cards) {
    const at = idx.get(h);
    if (!at || at.seat !== view.viewer || at.zone !== pack.attach.pool || !drawn(h)) return null;
    counts.set(at.card.id, (counts.get(at.card.id) ?? 0) + 1);
  }
  const [a, b] = view.legal_choices;
  if (counts.size !== 2 || a?.type !== "select" || b?.type !== "select" || !cards.includes(a.card) || !cards.includes(b.card)) return null;
  const first = idx.get(a.card)!.card.id, second = idx.get(b.card)!.card.id;
  if (first === second || (counts.get(first) !== 1 && counts.get(second) !== 1)) return null;
  const [single, other] = counts.get(first) === 1 ? [a, b] as const : [b, a] as const;
  return { cards, total: pick.left, single, other };
}
