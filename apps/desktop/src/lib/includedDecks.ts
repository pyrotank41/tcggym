import type { DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { deckCode, deckWarnings, leaderOf } from "./decks.ts";
import { formatRules } from "./formats.ts";

/**
 * The decks that came with the game, in the order to offer them under a format: allowed ones first, by product code.
 * A rotating format starts with its newest products, one-colour Leaders first because they are easier to pick up;
 * Extra starts from the originals. Decks without a code, and games without formats, keep the game's own order.
 */
export function includedDecks(pack: PackInfo, rules: DeckRulesInfo, format?: string): LocalDeck[] {
  const applied = formatRules(pack, rules, format);
  const coded = pack.decks.filter((deck) => format && deckCode(deck.name))
    .sort((a, b) => deckCode(a.name)!.localeCompare(deckCode(b.name)!, undefined, { numeric: true }));
  if (!format?.startsWith("extra-")) {
    const byId = new Map(pack.cards.map((card) => [card.id, card]));
    const simple = (deck: LocalDeck) => leaderOf(deck, byId, rules)?.colors.length === 1 ? 0 : 1;
    coded.reverse().sort((a, b) => simple(a) - simple(b));
  }
  const ordered = [...coded, ...pack.decks.filter((deck) => !coded.includes(deck))];
  const allowed = new Set(ordered.filter((deck) => !deckWarnings(pack, applied, deck).length));
  return [...allowed, ...ordered.filter((deck) => !allowed.has(deck))];
}
