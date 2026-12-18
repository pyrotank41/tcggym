import type { AttachInfo, CardInfo, CardView, PackInfo } from "@tcggym/engine-client";

export function cardRules(info?: CardInfo) {
  return info?.text?.startsWith("Coverage import:") ? "See the card image for its rules." : info?.text;
}

/** Small stable hash of a string (FNV-1a), used to give every card id its own emblem. */
export function hash(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}

/** The resource deck is a zone. Older manifests name the same role "resources". */
export function resourceDeck(pack: PackInfo) {
  return pack.roles.resource_deck ?? pack.roles.resources ?? (pack.game === "onepiece" ? "don-deck" : undefined);
}

export function infoOf(pack: PackInfo, id: string): CardInfo | undefined {
  return pack.cards.find((c) => c.id === id);
}

const variantCache = new WeakMap<object, Map<string, number>>();

/** A format's resource variants of the pack (cards with an attach bonus of their own, for example the Double DON!!): id → bonus. */
export function variantBonuses(pack: Pick<PackInfo, "cards">): Map<string, number> {
  let found = variantCache.get(pack.cards);
  if (!found) {
    found = new Map(pack.cards.flatMap((c) => (c.attach_bonus === undefined ? [] : [[c.id, c.attach_bonus] as [string, number]])));
    variantCache.set(pack.cards, found);
  }
  return found;
}

/** What one attached card adds: its own attach bonus (a format's variant, for example the Double DON!!) or the attach action's. */
export function attachBonus(attach: AttachInfo, card: Pick<CardView, "id">, pack?: Pick<PackInfo, "cards"> | null): number {
  return (pack && variantBonuses(pack).get(card.id)) ?? attach.bonus;
}

/** A stat's value with this card's temporary modifiers and attached cards added (`pack` names each attached card's own bonus). */
export function effectiveStat(info: CardInfo | undefined, view: CardView | undefined, stat: string, attach?: AttachInfo | null, pack?: Pick<PackInfo, "cards"> | null): number | undefined {
  const base = info?.stats[stat];
  if (base === undefined) return undefined;
  // A unit's view carries every stat as it is now, continuous effects included.
  const now = view?.effective?.find((m) => m.stat === stat);
  if (now) return now.amount;
  let delta = (view?.mods ?? []).filter((m) => m.stat === stat).reduce((a, m) => a + m.amount, 0);
  if (attach && attach.stat === stat) delta += (view?.attached ?? []).reduce((a, card) => a + attachBonus(attach, card, pack), 0);
  return Math.max(0, base + delta);
}

/** Stats shown as small badges: everything except cost and power, which have their own places. */
export function otherStats(_pack: PackInfo | null | undefined, info: CardInfo | undefined): [string, number][] {
  if (!info) return [];
  return Object.entries(info.stats).filter(([k, v]) => k !== "cost" && k !== "power" && v !== 0);
}

/** Cards of a kind that is not played onto the board (spells, events, resources) get round emblems. */
export function offBoardKind(pack: PackInfo | null | undefined, kind: string): boolean {
  if (!pack) return kind === "spell";
  const k = pack.kinds.find((x) => x.name === kind);
  return !!k && k.play_to !== pack.roles.board;
}
