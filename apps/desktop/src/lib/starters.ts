import type { CardInfo, DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { deckCode, deckWarnings, leaderOf } from "./decks.ts";
import { formatGroups, formatRules, today } from "./formats.ts";

export const FEATURED_STARTERS = 4;

export interface StarterDeck { deck: LocalDeck; code: string; leader: CardInfo }
export interface StarterFormat { id: string; name: string; all: StarterDeck[]; featured: StarterDeck[] }

/** A game marks a ready-made deck as a starter product with an "[ST-01]" style code. Other ready-made decks stay in the general list. */
const starterCode = (deck: LocalDeck) => {
  const code = deckCode(deck.name);
  return code && /^ST-\d+$/i.test(code) ? code.toUpperCase() : undefined;
};
const byCode = (a: StarterDeck, b: StarterDeck) => a.code.localeCompare(b.code, undefined, { numeric: true });

/** Four easy picks: the newest decks with a one-colour Leader, topped up with the newest others. */
function newest(decks: StarterDeck[]) {
  const recent = [...decks].reverse();
  const simple = recent.filter(({ leader }) => leader.colors.length === 1);
  return [...simple, ...recent.filter((d) => !simple.includes(d))].slice(0, FEATURED_STARTERS).sort(byCode);
}

/**
 * The game's starter decks under each current regulation, using the installed rules to decide what is allowed.
 * A rotating format shows its newest products first; Extra starts from the originals. Empty when the game has
 * no starter decks or no dated regulations.
 */
export function starterFormats(pack: PackInfo, rules: DeckRulesInfo, day = today()): StarterFormat[] {
  const catalog = new Map(pack.cards.map((card) => [card.id, card]));
  const starters = pack.decks.flatMap((deck): StarterDeck[] => {
    const code = starterCode(deck);
    const leader = leaderOf(deck, catalog, rules);
    return code && leader ? [{ deck, code, leader }] : [];
  }).sort(byCode);
  if (!starters.length) return [];
  return formatGroups(pack, day).main.map(({ id, label }) => {
    const applied = formatRules(pack, rules, id);
    const allowed = starters.filter(({ deck }) => !deckWarnings(pack, applied, deck).length);
    const extra = id.startsWith("extra-");
    return {
      id, name: label.replace(/ · Current$/, "").replace(/ Regulation/, ""),
      all: extra ? allowed : [...allowed].reverse(),
      featured: extra ? allowed.slice(0, FEATURED_STARTERS) : newest(allowed),
    };
  });
}

/** Ready-made decks not already offered as starters, including any starter without a known Leader. */
export function otherReadyMade(pack: PackInfo, rules: DeckRulesInfo, formats: StarterFormat[]) {
  if (!formats.length) return pack.decks;
  const catalog = new Map(pack.cards.map((card) => [card.id, card]));
  return pack.decks.filter((deck) => !starterCode(deck) || !leaderOf(deck, catalog, rules));
}
