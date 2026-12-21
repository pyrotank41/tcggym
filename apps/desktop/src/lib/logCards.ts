import type { CardInfo, PackInfo } from "@tcggym/engine-client";

export type Mention = { text: string; cards: CardInfo[] };

// Only index printed catalog labels. Never look at a deck, a later board, or
// the other seat to disambiguate a name in an older log.
const indexes = new WeakMap<PackInfo, { names: Map<string, CardInfo[]>; longest: number }>();
function indexFor(pack: PackInfo) {
  const cached = indexes.get(pack);
  if (cached) return cached;
  const names = new Map<string, CardInfo[]>();
  let longest = 0;
  for (const card of pack.cards) {
    if (!card.name) continue;
    longest = Math.max(longest, card.name.length);
    const group = names.get(card.name);
    if (group) group.push(card);
    else names.set(card.name, [card]);
  }
  const index = { names, longest };
  indexes.set(pack, index);
  return index;
}

export function logCardName(pack: PackInfo, id: string) {
  const card = pack.cards.find(c => c.id === id);
  if (!card) return id;
  return (indexFor(pack).names.get(card.name)?.length ?? 0) > 1 ? `${card.name} (${id})` : card.name;
}

// Match longest names first, including punctuation and multi-card sentences.
// Looking up spans in a short sentence avoids scanning the catalog per row.
export function logMentions(pack: PackInfo, text: string): (string | Mention)[] {
  const { names, longest } = indexFor(pack);
  const parts: (string | Mention)[] = [];
  let cursor = 0;
  for (let start = 0; start < text.length; start++) {
    if (start && !/\s/.test(text[start - 1]!)) continue;
    for (let end = Math.min(text.length, start + longest); end > start; end--) {
      if (end < text.length && !/[\s.,:;!?]/.test(text[end]!)) continue;
      const name = text.slice(start, end);
      const cards = names.get(name);
      if (!cards) continue;
      const exact = cards.find(card => text.startsWith(` (${card.id})`, end));
      if (start > cursor) parts.push(text.slice(cursor, start));
      cursor = end + (exact ? exact.id.length + 3 : 0);
      parts.push({ text: name, cards: exact ? [exact] : cards });
      start = cursor - 1;
      break;
    }
  }
  if (cursor < text.length) parts.push(text.slice(cursor));
  return parts;
}
