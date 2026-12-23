import type { CardInfo, DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";

export type SortKey = "cost" | "name" | "number";

export interface Filters {
  search: string;
  colors: string[];
  kind: string;
  minCost: string;
  maxCost: string;
  minPower: string;
  maxPower: string;
  counter: string;
  trait: string;
  set: string;
  rarity: string;
  trigger: boolean;
  playable: boolean;
  sort: SortKey;
}

export const DEFAULT_FILTERS: Filters = {
  search: "", colors: [], kind: "", minCost: "", maxCost: "", minPower: "", maxPower: "", counter: "",
  trait: "", set: "", rarity: "", trigger: false, playable: false, sort: "cost",
};

const byNumber = new Intl.Collator(undefined, { numeric: true });

export const isPlayable = (card: CardInfo) => card.support.status !== "needs-block";
export const setOf = (card: CardInfo, rules?: DeckRulesInfo) => rules?.sets[card.id] ?? card.id.match(/^([^-]+)-.+$/)?.[1] ?? "";
export const hasTrigger = (card: CardInfo) => /^\s*\[\s*trigger\s*\]/im.test(card.text) || card.effects?.some((effect) => effect.trigger === "on-taken") === true;

function inRange(value: number | undefined, min: string, max: string) {
  return (!min && !max) || (value !== undefined && (!min || value >= Number(min)) && (!max || value <= Number(max)));
}

export function filterCards(cards: CardInfo[], f: Filters, rules?: DeckRulesInfo) {
  const terms = f.search.toLocaleLowerCase().trim().split(/\s+/).filter(Boolean);
  const trait = f.trait.trim().toLocaleLowerCase();
  return cards.filter((c) => {
    if (f.kind && c.kind !== f.kind || f.colors.length && !c.colors.some((color) => f.colors.includes(color))) return false;
    if (!inRange(c.stats.cost, f.minCost, f.maxCost) || !inRange(c.stats.power, f.minPower, f.maxPower)) return false;
    if (f.counter && (c.stats.counter ?? 0) !== Number(f.counter)) return false;
    if (f.set && setOf(c, rules) !== f.set || f.rarity && c.rarity !== f.rarity) return false;
    if (f.trigger && !hasTrigger(c) || f.playable && !isPlayable(c)) return false;
    if (trait && !c.traits.join(" ").toLocaleLowerCase().includes(trait)) return false;
    const searchable = [c.name, c.id, c.kind, ...c.traits, c.text].join(" ").toLocaleLowerCase();
    return terms.every((term) => searchable.includes(term));
  }).sort((a, b) => f.sort === "name" ? byNumber.compare(a.name, b.name) || byNumber.compare(a.id, b.id)
    : f.sort === "number" ? byNumber.compare(a.id, b.id)
    : (a.stats.cost ?? -1) - (b.stats.cost ?? -1) || byNumber.compare(a.id, b.id));
}

export function deckWarnings(pack: PackInfo, rules: DeckRulesInfo, deck: LocalDeck) {
  const warnings: string[] = [];
  const catalog = new Map(pack.cards.map((c) => [c.id, c]));
  const known = deck.cards.flatMap(([id, count]) => {
    const card = catalog.get(id);
    if (!card) warnings.push(`Unknown card ${id}.`);
    return card ? [{ card, count }] : [];
  });
  const size = deck.cards.reduce((n, [, count]) => n + count, 0);
  const counts = new Map<string, number>();
  const copies = new Map<string, number>();
  const overrides = known.find(({ card }) => card.kind === rules.leader_kind)?.card;
  const leaderCounts = overrides ? rules.leader_counts[overrides.id] ?? {} : {};
  const fixed = rules.fixed_cards.reduce((n, [, count]) => n + count, 0);
  const leaders = known.filter(({ card }) => card.kind === rules.leader_kind);
  const leader = leaders[0]?.card;
  const keyFor = (card: CardInfo) => rules.copies_by_name ? card.name : card.id;
  const banned = new Set(rules.banned);
  const present = new Set(known.filter(({ count }) => count > 0).map(({ card }) => card.id));
  for (const [first, second] of rules.banned_pairs ?? []) {
    if (present.has(first) && present.has(second)) {
      warnings.push(`${catalog.get(first)?.name ?? first} and ${catalog.get(second)?.name ?? second} cannot be in the same deck.`);
    }
  }
  const unlimited = new Set(rules.unlimited);
  for (const { card, count } of known) {
    const key = keyFor(card);
    if (!unlimited.has(card.id)) copies.set(key, (copies.get(key) ?? 0) + count);
    counts.set(card.kind, (counts.get(card.kind) ?? 0) + count);
    if (card.supplied_by) warnings.push(SUPPLIED_NOTE(card));
    if (!isPlayable(card)) warnings.push(`${card.name} needs engine support.`);
    if (banned.has(card.id)) warnings.push(`${card.name} is banned.`);
    else if (rules.block_errors?.[card.id]) warnings.push(rules.block_errors[card.id]!);
    if (rules.colors_match_leader && leader && card.kind !== rules.leader_kind && card.colors.length > 0 && !card.colors.some((color) => leader.colors.includes(color))) {
      warnings.push(`${card.name} does not match the Leader's colours.`);
    }
  }

  const { min: minSize, max: maxSize } = sizeBounds(pack, rules, overrides);
  for (const limit of rules.kinds) {
    const exact = leaderCounts[limit.kind];
    const min = exact ?? limit.min;
    const max = exact ?? limit.max;
    const have = counts.get(limit.kind) ?? 0;
    if (have < min || have > max) warnings.push(`Requires ${min === max ? min : `${min}–${max}`} ${limit.kind} · ${have} selected.`);
  }
  if (size < minSize || size > maxSize) {
    // Same convention as the "N / 50" header: main-deck cards only, without the Leader slots and fixed cards.
    const fixedIds = new Set(rules.fixed_cards.map(([id]) => id));
    const leaderSlots = rules.leader_kind ? rules.kinds.find((k) => k.kind === rules.leader_kind)?.min ?? 1 : 0;
    const base = fixed + leaderSlots;
    const picked = known.reduce((n, { card, count }) => n + (fixedIds.has(card.id) || card.kind === rules.leader_kind ? 0 : count), 0);
    const target = minSize === maxSize ? minSize - base : `${minSize - base}–${maxSize - base}`;
    warnings.unshift(`Requires ${target} cards · ${picked} selected.`);
  }

  for (const { card } of known) {
    const limit = rules.kinds.find((k) => k.kind === card.kind)?.max_copies ?? pack.max_copies;
    if (!unlimited.has(card.id) && (copies.get(keyFor(card)) ?? 0) > limit) warnings.push(`${card.name} has a ${limit}-copy limit.`);
  }
  for (const [id, limit] of rules.restricted) {
    const restricted = catalog.get(id);
    if (!restricted) continue;
    const total = known.reduce((n, { card, count }) => n + (keyFor(card) === keyFor(restricted) ? count : 0), 0);
    if (total > limit) warnings.push(`${restricted.name} is restricted to ${limit}.`);
  }
  return [...new Set(warnings)];
}

/** Total deck size bounds (including Leader and fixed cards), adjusted for a Leader's own per-kind counts. */
export function sizeBounds(pack: PackInfo, rules: DeckRulesInfo, leader?: CardInfo) {
  let min = pack.deck_min;
  let max = pack.deck_max;
  const leaderCounts = leader ? rules.leader_counts[leader.id] ?? {} : {};
  for (const limit of rules.kinds) {
    const exact = leaderCounts[limit.kind];
    if (exact !== undefined) {
      min += exact - limit.min;
      max += exact - limit.max;
    }
  }
  return { min, max };
}

export const leaderOf = (deck: LocalDeck, byId: Map<string, CardInfo>, rules: DeckRulesInfo) =>
  rules.leader_kind ? deck.cards.map(([id]) => byId.get(id)).find((card) => card?.kind === rules.leader_kind) : undefined;

/**
 * The counter shown as "N / 50": the player's own picks, excluding the Leader and automatic fixed cards (as in other card-game
 * simulators). `complete` means the whole deck size is within the allowed range.
 */
export function deckProgress(pack: PackInfo, rules: DeckRulesInfo, deck: LocalDeck, catalog?: Map<string, CardInfo>) {
  const byId = catalog ?? new Map(pack.cards.map((card) => [card.id, card]));
  const leader = leaderOf(deck, byId, rules);
  const fixedIds = new Set(rules.fixed_cards.map(([id]) => id));
  const fixed = rules.fixed_cards.reduce((n, [, count]) => n + count, 0);
  const leaderSlots = rules.leader_kind ? rules.kinds.find((k) => k.kind === rules.leader_kind)?.min ?? 1 : 0;
  const bounds = sizeBounds(pack, rules, leader);
  const total = deck.cards.reduce((n, [, count]) => n + count, 0);
  const current = deck.cards.reduce((n, [id, count]) => n + (fixedIds.has(id) || byId.get(id)?.kind === rules.leader_kind ? 0 : count), 0);
  return {
    current, target: bounds.max - fixed - leaderSlots, minimum: bounds.min - fixed - leaderSlots,
    complete: total >= bounds.min && total <= bounds.max && (!rules.leader_kind || !!leader), full: total >= bounds.max,
  };
}

const kindRank = (card: CardInfo, rules: DeckRulesInfo) => {
  if (card.kind === rules.leader_kind) return -1;
  const index = rules.kinds.findIndex((k) => k.kind === card.kind);
  return index < 0 ? 1000 : index;
};

/** Deck list order: by kind (the Leader's kind first, then the rules' kind order, then A-Z), then cost, then card number. */
export function sortDeckEntries(entries: [string, number][], byId: Map<string, CardInfo>, rules: DeckRulesInfo) {
  return entries.flatMap(([id, count]) => { const card = byId.get(id); return card ? [{ card, count }] : []; })
    .sort((a, b) => kindRank(a.card, rules) - kindRank(b.card, rules) || a.card.kind.localeCompare(b.card.kind)
      || (a.card.stats.cost ?? -1) - (b.card.stats.cost ?? -1) || byNumber.compare(a.card.id, b.card.id));
}

export const colorMismatch = (card: CardInfo, leader: CardInfo | undefined, rules: DeckRulesInfo) =>
  !!rules.colors_match_leader && !!leader && card.kind !== rules.leader_kind && card.colors.length > 0 && !card.colors.some((color) => leader.colors.includes(color));

/**
 * Why one more copy of a card cannot go into the deck, or null if it can. The rules decide; this mirrors deckWarnings so a
 * deck built by clicking never reaches a warning state through the pool. Leaders are chosen, never "added".
 */
export function addBlockReason(pack: PackInfo, rules: DeckRulesInfo, deck: LocalDeck, card: CardInfo, catalog?: Map<string, CardInfo>): string | null {
  if (card.supplied_by) return SUPPLIED_NOTE(card);
  if (!isPlayable(card)) return `${card.name} needs engine support.`;
  if (rules.banned.includes(card.id)) return `${card.name} is banned in this format.`;
  if (rules.block_errors?.[card.id]) return rules.block_errors[card.id]!;
  if (card.kind === rules.leader_kind) return null;
  const byId = catalog ?? new Map(pack.cards.map((c) => [c.id, c]));
  const counts = new Map(deck.cards);
  for (const [a, b] of rules.banned_pairs ?? []) {
    const other = a === card.id ? b : b === card.id ? a : null;
    if (other && (counts.get(other) ?? 0) > 0) return `${card.name} cannot be in the same deck as ${byId.get(other)?.name ?? other}.`;
  }
  const leader = leaderOf(deck, byId, rules);
  if (rules.leader_kind && !leader && rules.colors_match_leader) return "Choose a Leader first.";
  if (colorMismatch(card, leader, rules)) return `${card.name} does not match the Leader's colours.`;
  if (deckProgress(pack, rules, deck, byId).full) return "The deck is full.";
  const keyFor = (c: CardInfo) => rules.copies_by_name ? c.name : c.id;
  if (!rules.unlimited.includes(card.id)) {
    const key = keyFor(card);
    const have = deck.cards.reduce((n, [id, count]) => { const c = byId.get(id); return n + (c && keyFor(c) === key ? count : 0); }, 0);
    const limit = rules.kinds.find((k) => k.kind === card.kind)?.max_copies ?? pack.max_copies;
    if (have >= limit) return `Max ${limit} ${limit === 1 ? "copy" : "copies"} of ${card.name}.`;
    for (const [id, cap] of rules.restricted) {
      const restricted = byId.get(id);
      if (restricted && keyFor(restricted) === key && have >= cap) return `${card.name} is restricted to ${cap}.`;
    }
  }
  const kindLimit = rules.kinds.find((k) => k.kind === card.kind);
  if (kindLimit) {
    const max = leader ? rules.leader_counts[leader.id]?.[card.kind] ?? kindLimit.max : kindLimit.max;
    const have = deck.cards.reduce((n, [id, count]) => n + (byId.get(id)?.kind === card.kind ? count : 0), 0);
    if (have >= max) return `Only ${max} ${card.kind} allowed.`;
  }
  return null;
}

/** Applies a new Leader: keeps cards that still fit its colours and reports the removed ones so the caller can say so. */
export function swapLeader(deck: LocalDeck, leader: CardInfo, rules: DeckRulesInfo, byId: Map<string, CardInfo>) {
  const removed: string[] = [];
  const kept = deck.cards.filter(([id]) => {
    const card = byId.get(id);
    if (!card) return true;
    if (card.kind === rules.leader_kind) return false;
    if (colorMismatch(card, leader, rules)) { removed.push(card.name); return false; }
    return true;
  });
  return { cards: [[leader.id, 1] as [string, number], ...kept], removed: [...new Set(removed)] };
}

/** A format's resource variant (for example a special DON!! card): the format adds it, so a deck list never names it. */
export const SUPPLIED_NOTE = (card: CardInfo) => `${card.name} is added by its format. Deck lists never include it.`;

/** The cards a deck list may name: every card except a format's resource variants. */
export function deckCards(cards: CardInfo[]): CardInfo[] {
  return cards.some((card) => card.supplied_by) ? cards.filter((card) => !card.supplied_by) : cards;
}

/**
 * A deck list in the community text format that OPTCG Sim and deck sites use: one card per line, count first
 * ("4xOP01-016"). Reading is tolerant so lists pasted from anywhere work:
 * - "4xID", "4 x ID", "4×ID", "4*ID" and "4 ID"; card numbers in any letter case;
 * - a card name between the count and the number ("4 Sailor OP01-016") or after it ("4xOP01-016 Sailor");
 * - alternate-art numbers ("OP01-001_p1") become the regular card when the catalog has no separate entry;
 * - Windows or old Mac line endings, a byte-order mark, blank lines, comments ("#", "//", ";"), section headings
 *   ("Leader", "Characters (32)") and DON!! lines: `fixed` cards (the rules add them) are skipped;
 * - one plain line at the very start or end is the deck's name.
 * Problems are collected per line, never thrown, so the player sees all of them at once.
 */
export interface DeckText {
  /** The cards read, merged by card number, in list order. */
  cards: [string, number][];
  /** A name line from the list, if it had one. */
  name?: string;
  /** Card numbers the catalog doesn't know. */
  unknown: { line: number; id: string }[];
  /** Lines that aren't a card, a comment, a heading or the name. */
  unreadable: { line: number; text: string; reason: string }[];
  /** Alternate-art numbers read as the regular card. */
  renamed: { from: string; to: string }[];
}

const COMMENT = /^(#|\/\/|;|--)/;
const HEADING = /^(leaders?|characters?|events?|stages?|main(\s*deck)?|deck( ?list)?|side ?deck|don!*( deck)?|counters?|triggers?)\s*[:\-–]?\s*(\(?\d+\)?)?\s*:?$/i;
const NAME_PREFIX = /^(deck\s*name|name|deck|title)\s*[:\-–]\s*/i;
const ALT_ART = /_[a-z]+\d*$/i;

export function readDeckText(text: string, catalog: CardInfo[], fixed: [string, number][] = []): DeckText {
  const added = new Set(fixed.map(([id]) => id));
  const ids = new Map(deckCards(catalog).map((card) => [card.id.toUpperCase(), card.id]));
  const counts = new Map<string, number>();
  const result: DeckText = { cards: [], unknown: [], unreadable: [], renamed: [] };
  const renamed = new Map<string, string>();
  const resolve = (token: string): string | undefined => {
    const clean = token.replace(/^[[(]+|[\]),.;]+$/g, "").toUpperCase();
    const exact = ids.get(clean) ?? ids.get(clean.replace(/!+$/, ""));
    if (exact) return exact;
    const base = ids.get(clean.replace(ALT_ART, ""));
    if (base && ALT_ART.test(clean)) renamed.set(token.replace(/^[[(]+|[\]),.;]+$/g, ""), base);
    return base;
  };
  const isDon = (token: string) => /^DON!*$/i.test(token.replace(/[\]),.;]+$/, ""));
  const lines = text.replace(/^\uFEFF/, "").split(/\r\n|\r|\n/).map((raw) => raw.replace(/[\u00A0\t]/g, " ").trim());
  const filled = lines.flatMap((line, i) => line && !COMMENT.test(line) && !HEADING.test(line) ? [i] : []);
  const [first, last] = [filled[0], filled[filled.length - 1]];
  let nameLine: string | undefined;
  for (const [i, line] of lines.entries()) {
    const number = i + 1;
    if (!line || COMMENT.test(line) || HEADING.test(line)) continue;
    const match = /^(\d+)\s*(?:[xX×*]\s*)?(\S+)(.*)$/.exec(line);
    if (match) {
      const count = Number(match[1]);
      const rest = match[3]!.trim().split(/\s+/).filter(Boolean);
      const tokens = [match[2]!, ...rest.slice(-1)];
      let id: string | undefined;
      for (const token of tokens) if ((id = resolve(token))) break;
      if (id && added.has(id)) continue;
      if (!id) {
        if (tokens.some(isDon)) continue;
        // Report the token that looks most like a card number: the last word when the first is a name.
        const guess = !/\d/.test(match[2]!) && rest.length ? rest[rest.length - 1]! : match[2]!;
        result.unknown.push({ line: number, id: guess.replace(/^[[(]+|[\]),.;]+$/g, "") });
        continue;
      }
      const total = (counts.get(id) ?? 0) + count;
      if (count < 1 || !Number.isSafeInteger(total) || total > 1000) {
        result.unreadable.push({ line: number, text: line, reason: `Line ${number} has a count that can't be right.` });
        continue;
      }
      counts.set(id, total);
      continue;
    }
    // A known card number without a count in front: say how to write it.
    const named = line.split(/\s+/).map((token) => ids.get(token.replace(/^[[(]+|[\]),.;]+$/g, "").toUpperCase())).find(Boolean);
    if (named) {
      result.unreadable.push({ line: number, text: line, reason: `Line ${number} needs the count first, like 4x${named}.` });
      continue;
    }
    if (nameLine === undefined && (i === first || i === last)) {
      nameLine = line.replace(NAME_PREFIX, "").trim();
      continue;
    }
    result.unreadable.push({ line: number, text: line, reason: `Line ${number} isn't a card line. Use one card per line, like 4xOP99-001.` });
  }
  result.cards = [...counts];
  if (nameLine) result.name = [...nameLine.replace(CONTROL, " ")].slice(0, DECK_NAME_MAX).join("").trim() || undefined;
  result.renamed = [...renamed].map(([from, to]) => ({ from, to }));
  return result;
}

/** The plain-words problems that stop a list from being imported (unknown cards, unreadable lines, nothing to read). */
export function deckTextProblems(read: DeckText): string[] {
  return [
    ...read.unknown.map(({ line, id }) => `Line ${line}: ${id} isn't a card we know. Check the card number.`),
    ...read.unreadable.map(({ reason }) => reason),
    ...(read.cards.length || read.unknown.length || read.unreadable.length ? [] : ["Paste a deck list with at least one card."]),
  ];
}

/** Reads a deck list, throwing the first problem (the editor's Import text). */
export function parseDeck(text: string, catalog: CardInfo[], fixed: [string, number][] = []): [string, number][] {
  const read = readDeckText(text, catalog, fixed);
  const problem = deckTextProblems(read)[0];
  if (problem) throw new Error(problem);
  return read.cards;
}

/**
 * The deck in the format OPTCG Sim imports and exports: "NxCARD-ID" lines, the Leader first, no DON!! or other cards the
 * rules add, joined with line feeds. Reading accepts Windows line endings too, so a list survives any clipboard.
 */
export function exportDeck(deck: LocalDeck, fixed: [string, number][] = [], leaderId?: string) {
  const omitted = new Set(fixed.map(([id]) => id));
  const merged = new Map<string, number>();
  for (const [id, count] of deck.cards) if (!omitted.has(id) && count > 0) merged.set(id, (merged.get(id) ?? 0) + count);
  const entries = [...merged];
  const ordered = leaderId && merged.has(leaderId) ? [...entries.filter(([id]) => id === leaderId), ...entries.filter(([id]) => id !== leaderId)] : entries;
  return ordered.map(([id, count]) => `${count}x${id}`).join("\n");
}

export function withFixed(cards: [string, number][], rules: DeckRulesInfo): [string, number][] {
  const fixed = new Map(rules.fixed_cards);
  return [...cards.filter(([id]) => !fixed.has(id)), ...fixed];
}

export function inferredRules(pack: PackInfo): DeckRulesInfo {
  const primaryZone = pack.roles.primary_unit ?? pack.roles.leader;
  const leader = primaryZone == null ? null : pack.kinds.find((kind) => kind.play_to === primaryZone)?.name ?? null;
  const format = pack.formats?.[0];
  return {
    leader_kind: leader, colors_match_leader: false, copies_by_name: false, banned: format?.banned ?? [],
    banned_pairs: format?.banned_pairs ?? [],
    restricted: [], official_format: format?.id ?? null,
    kinds: leader ? [{ kind: leader, min: 1, max: 1, max_copies: 1 }] : [],
    fixed_cards: [], unlimited: [], leader_counts: {}, sets: {},
  };
}

/** The engine's deck-name rule (engine-shell hub.rs): not blank, at most 80 characters, no control characters. */
export const DECK_NAME_MAX = 80;
// eslint-disable-next-line no-control-regex
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/g;
export function deckNameProblem(name: string): string | null {
  if (!name.trim()) return "Give the deck a name.";
  if ([...name].length > DECK_NAME_MAX) return `Deck names can be at most ${DECK_NAME_MAX} characters.`;
  if (CONTROL.test(name)) { CONTROL.lastIndex = 0; return "Deck names cannot contain control characters."; }
  CONTROL.lastIndex = 0;
  return null;
}
/** A ready-made deck's product code, written at the end of its name in brackets: "Straw Hat Crew [ST-01]" gives "ST-01". */
export const deckCode = (name: string) => /\[([A-Za-z0-9-]+)\]\s*$/.exec(name)?.[1];
/** The quiet label that tells a deck that came with the game from the player's own. */
export const includedLabel = (deck: LocalDeck) => deckCode(deck.name) ?? "Included";
/** A short valid name from a long one (for example a ready-made deck's description): drops "(...)" notes and trims to fit. */
export function shortDeckName(name: string): string {
  const clean = name.replace(CONTROL, " ").replace(/\s*[([].*$/, "").replace(/\s+/g, " ").trim() || name.replace(CONTROL, " ").replace(/\s+/g, " ").trim() || "New deck";
  const chars = [...clean];
  return chars.length > DECK_NAME_MAX ? chars.slice(0, DECK_NAME_MAX).join("").trim() : clean;
}

/** Names are unique within a game's saved decks. A previous name may keep its spelling. */
const nameKey = (name: string) => name.normalize("NFKC").trim().replace(/\s+/g, " ").toLowerCase();
export function savedNameProblem(name: string, decks: LocalDeck[], editing?: string) {
  const problem = deckNameProblem(name);
  if (problem) return problem;
  const key = nameKey(name);
  if (editing && decks.some(d => d.id === editing && nameKey(d.name) === key)) return null;
  return decks.some(d => nameKey(d.name) === key) ? "You already have a deck with this name. Choose another name." : null;
}

export function unusedDeckName(name: string, decks: LocalDeck[]) {
  const used = new Set(decks.map(d => nameKey(d.name)));
  let result = name;
  for (let n = 2; used.has(nameKey(result)); n++) {
    const suffix = ' (' + n + ')';
    result = [...name].slice(0, DECK_NAME_MAX - suffix.length).join("").trimEnd() + suffix;
  }
  return result;
}

/** Older profiles and built-in lists can share names. Distinguish them without changing either list. */
export function deckOptionName(deck: LocalDeck, decks: LocalDeck[]) {
  const key = nameKey(deck.name);
  const matches = decks.filter(d => nameKey(d.name) === key);
  return matches.length < 2 ? deck.name : deck.name + " · " + (matches.findIndex(d => d.id === deck.id) + 1) + " of " + matches.length;
}

const totals = (deck: LocalDeck) => {
  const m = new Map<string, number>();
  for (const [id, n] of deck.cards) m.set(id, (m.get(id) ?? 0) + n);
  return m;
};

/** Card count changes from `other` to `deck`: positive = this deck has more. Sorted by card id, zero changes omitted. */
export function deckDifference(deck: LocalDeck, other: LocalDeck): { id: string; change: number }[] {
  const a = totals(deck);
  const b = totals(other);
  return [...new Set([...a.keys(), ...b.keys()])].sort()
    .map((id) => ({ id, change: (a.get(id) ?? 0) - (b.get(id) ?? 0) }))
    .filter((d) => d.change !== 0);
}
