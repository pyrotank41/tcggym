import { FAKE_PACK, type CardInfo, type DeckRulesInfo, type LocalDeck } from "@tcggym/engine-client";
import { formatRules } from "./formats.ts";
import { describe, expect, it } from "vitest";
import { savedNameProblem, unusedDeckName, DEFAULT_FILTERS, addBlockReason, deckCards, deckCode, deckProgress, deckNameProblem, deckTextProblems, deckWarnings, exportDeck, filterCards, parseDeck, readDeckText, shortDeckName, sortDeckEntries, swapLeader, withFixed } from "./decks.ts";

const card = (id: string, patch: Partial<CardInfo> = {}): CardInfo => ({
  ...FAKE_PACK.cards[0]!, id, name: "Night Guide", kind: "character", text: "[Trigger] Draw a card.", colors: ["purple"],
  traits: ["Wanderer"], stats: { cost: 2, power: 3000, counter: 1000 }, rarity: "Uncommon", ...patch,
});
const cards = [
  card("A-1", { name: "Twilight Captain", kind: "leader", stats: {}, colors: ["purple", "black"] }),
  card("A-2"), card("A-10"), card("A-4", { colors: ["red"] }),
  card("B-2", { name: "Tide Guide", stats: { cost: 3, power: 4000 }, text: "Draw a card." }),
  card("A-5", { name: "Blocked Guide", support: { status: "needs-block", missing: ["test effect"], reopened: false } }),
  card("A-6", { name: "Lantern", kind: "resource", colors: [], stats: {} }),
];
const pack = { ...FAKE_PACK, cards, deck_min: 4, deck_max: 4, max_copies: 2 };
const rules: DeckRulesInfo = {
  leader_kind: "leader", colors_match_leader: true, copies_by_name: true, banned: ["B-2"], restricted: [["A-2", 2]],
  official_format: "local", kinds: [
    { kind: "leader", min: 1, max: 1, max_copies: 1 },
    { kind: "resource", min: 1, max: 1, max_copies: 1 },
  ], fixed_cards: [["A-6", 1]], unlimited: [], leader_counts: {}, sets: {},
};

describe("card filters", () => {
  it("combines all filters and sorts matches by cost and natural number", () => {
    const ids = (matches: CardInfo[]) => matches.map((c) => c.id);
    const selection = {
      ...DEFAULT_FILTERS, search: "guide character draw", colors: ["black", "purple"], kind: "character",
      minCost: "1", maxCost: "2", minPower: "2500", maxPower: "3500", counter: "1000",
      trait: "wanDer", set: "A", rarity: "Uncommon", trigger: true, playable: true,
    };
    expect(ids(filterCards(cards, selection, rules))).toEqual(["A-2", "A-10"]);
    expect(ids(filterCards(cards, { ...selection, playable: false }))).toEqual(["A-2", "A-5", "A-10"]);
    expect(ids(filterCards(cards, { ...DEFAULT_FILTERS, maxPower: "0" }))).toEqual([]);
    expect(ids(filterCards(cards, { ...DEFAULT_FILTERS, counter: "0", kind: "character" }))).toEqual(["B-2"]);
  });
});

describe("deck rules", () => {
  const draft = (cards: LocalDeck["cards"]): LocalDeck => ({ id: "local-test", name: "Night deck", cards: withFixed(cards, rules) });
  it("shows a rotation reason in Standard and allows the same deck in Extra", () => {
    const reason = "A-2 rotated out of Standard Regulation on 2026-04-01 (block 1).";
    const dated = { ...pack, formats: [
      { id: "standard", version: "1", banned: [], block_errors: { "A-2": reason } },
      { id: "extra", version: "1", banned: [] },
    ] };
    const deck = draft([["A-1", 1], ["A-2", 1], ["A-10", 1]]);
    const standard = formatRules(dated, rules, "standard");
    expect(deckWarnings(dated, standard, deck)).toEqual([reason]);
    expect(addBlockReason(dated, standard, deck, cards[1]!)).toBe(reason);
    expect(deckWarnings(dated, formatRules(dated, standard, "extra"), deck)).toEqual([]);
  });

  it("checks size, Leader, colours, banned cards, blocked cards and shared copy limits", () => {
    expect(deckWarnings(pack, rules, draft([["A-1", 1], ["A-2", 1], ["A-10", 1]]))).toEqual([]);
    const actual = deckWarnings(pack, rules, draft([["A-1", 1], ["A-2", 2], ["A-10", 1], ["A-4", 1], ["B-2", 1], ["A-5", 1]])).join(" ");
    for (const warning of ["Requires 2 cards · 6 selected", "does not match the Leader's colours", "is banned", "needs engine support", "2-copy limit", "restricted to 2"]) {
      expect(actual).toContain(warning);
    }
    expect(deckWarnings(pack, rules, draft([["A-2", 2]]))).toContain("Requires 1 leader · 0 selected.");
  });

  it("adjusts deck size for Leader-specific counts", () => {
    const changed = { ...rules, leader_counts: { "A-1": { resource: 2 } } };
    expect(deckWarnings(pack, changed, draft([["A-1", 1], ["A-2", 2]]))).toContain("Requires 3 cards · 2 selected.");
  });

  it("warns only when both members of a banned pair are selected", () => {
    const changed: DeckRulesInfo = { ...rules, banned_pairs: [["A-1", "A-2"]] };
    expect(deckWarnings(pack, changed, draft([["A-1", 1], ["A-10", 2]]))).toEqual([]);
    expect(deckWarnings(pack, changed, draft([["A-1", 1], ["A-2", 1], ["A-10", 1]])))
      .toContain("Twilight Captain and Night Guide cannot be in the same deck.");
  });
});

describe("plain text deck lists", () => {
  it("merges repeated lines and round-trips, including automatic resource cards", () => {
    const parsed = parseDeck("1xa-1\r\n1 x A-2\r\n1×a-2\r\n", cards);
    expect(parsed).toEqual([["A-1", 1], ["A-2", 2]]);
    const deck = { id: "local-test", name: "Guides", cards: withFixed(parsed, rules) };
    expect(exportDeck(deck, rules.fixed_cards)).toBe("1xA-1\n2xA-2");
    expect(withFixed(parseDeck(exportDeck(deck, rules.fixed_cards), cards), rules)).toEqual(deck.cards);
  });

  it("refuses unknown, malformed, zero and overflowing lines", () => {
    expect(() => parseDeck("1xNOPE", cards)).toThrow("Line 1: NOPE isn't a card we know. Check the card number.");
    expect(() => parseDeck("A-2 x 4", cards)).toThrow("Line 1 needs the count first, like 4xA-2.");
    expect(() => parseDeck("0xA-2", cards)).toThrow("Line 1 has a count that can't be right.");
    expect(() => parseDeck("1000xA-2\n2xA-2", cards)).toThrow("Line 2 has a count that can't be right.");
    expect(() => parseDeck("", cards)).toThrow("Paste a deck list with at least one card.");
  });
});

describe("two-pane deck builder helpers", () => {
  const tight: DeckRulesInfo = { ...rules, banned: [], restricted: [], copies_by_name: false, fixed_cards: [] };
  const small = { ...pack, deck_min: 4, deck_max: 4, max_copies: 2 };
  const empty = (list: LocalDeck["cards"]): LocalDeck => ({ id: "x", name: "x", cards: list });
  const byId = new Map(cards.map((c) => [c.id, c]));
  const get = (id: string) => byId.get(id)!;

  it("explains why a card cannot be added", () => {
    expect(addBlockReason(small, rules, empty([]), get("A-2"))).toBe("Choose a Leader first.");
    const withLeader = empty([["A-1", 1]]);
    expect(addBlockReason(small, tight, withLeader, get("A-2"))).toBeNull();
    expect(addBlockReason(small, tight, withLeader, get("A-4"))).toMatch(/Leader's colours/);
    expect(addBlockReason(small, { ...tight, banned: ["A-2"] }, withLeader, get("A-2"))).toMatch(/banned/);
    expect(addBlockReason(small, tight, empty([["A-1", 1], ["A-2", 2]]), get("A-2"))).toBe("Max 2 copies of Night Guide.");
    expect(addBlockReason(small, { ...tight, unlimited: ["A-2"] }, empty([["A-1", 1], ["A-2", 2]]), get("A-2"))).toBeNull();
    expect(addBlockReason(small, tight, empty([["A-1", 1], ["A-2", 2], ["A-10", 1]]), get("A-4"))).toMatch(/full|colours/);
    expect(addBlockReason(small, tight, empty([["A-1", 1], ["A-2", 1], ["A-10", 1], ["B-2", 1]]), get("A-2"))).toBe("The deck is full.");
    expect(addBlockReason(small, tight, withLeader, get("A-5"))).toMatch(/engine support/);
    expect(addBlockReason(small, { ...tight, banned_pairs: [["A-2", "A-10"]] }, empty([["A-1", 1], ["A-2", 1]]), get("A-10"))).toMatch(/same deck as Night Guide/);
    expect(addBlockReason(small, { ...tight, restricted: [["A-2", 1]] }, empty([["A-1", 1], ["A-2", 1]]), get("A-2"))).toMatch(/restricted to 1/);
  });

  it("honours per-name copies, per-kind caps and Leader-specific counts", () => {
    const byName = { ...tight, copies_by_name: true };
    expect(addBlockReason(small, byName, empty([["A-1", 1], ["A-2", 1], ["A-10", 1]]), get("A-2"))).toBe("Max 2 copies of Night Guide.");
    const capped = { ...tight, kinds: [...tight.kinds, { kind: "character", min: 0, max: 1, max_copies: null }] };
    expect(addBlockReason(small, capped, empty([["A-1", 1], ["A-2", 1]]), get("A-10"))).toBe("Only 1 character allowed.");
  });

  it("counts progress excluding the Leader and fixed cards", () => {
    const deck = { id: "x", name: "x", cards: withFixed([["A-1", 1], ["A-2", 1]], rules) };
    expect(deckProgress(pack, rules, deck)).toMatchObject({ current: 1, target: 2, complete: false, full: false });
    const done = { ...deck, cards: withFixed([["A-1", 1], ["A-2", 1], ["A-10", 1]], rules) };
    expect(deckProgress(pack, rules, done)).toMatchObject({ current: 2, target: 2, complete: true, full: true });
  });

  it("sorts by kind, cost then number and swaps Leaders keeping matching cards", () => {
    const sorted = sortDeckEntries([["B-2", 1], ["A-10", 1], ["A-2", 1], ["A-1", 1], ["A-6", 1]], byId, rules).map((e) => e.card.id);
    expect(sorted).toEqual(["A-1", "A-6", "A-2", "A-10", "B-2"]);
    const other = { ...get("A-1"), id: "L-2", colors: ["red"] };
    const swapped = swapLeader(empty([["A-1", 1], ["A-2", 1], ["A-4", 1]]), other, rules, byId);
    expect(swapped.cards).toEqual([["L-2", 1], ["A-4", 1]]);
    expect(swapped.removed).toEqual(["Night Guide"]);
  });

  it("sorts the pool by name or number and reads 4xID, 4 ID and 4 x ID lines", () => {
    expect(filterCards(cards, { ...DEFAULT_FILTERS, kind: "character", sort: "name" }).map((c) => c.id)).toEqual(["A-5", "A-2", "A-10", "A-4", "B-2"].sort((a, b) => get(a).name.localeCompare(get(b).name) || a.localeCompare(b, undefined, { numeric: true })));
    expect(filterCards(cards, { ...DEFAULT_FILTERS, kind: "character", sort: "number" }).map((c) => c.id)).toEqual(["A-2", "A-4", "A-5", "A-10", "B-2"]);
    expect(parseDeck("4xA-2\n3 A-10\n2 x B-2", cards)).toEqual([["A-2", 4], ["A-10", 3], ["B-2", 2]]);
  });
});

describe("deck names", () => {
  it("follows the engine rule and shortens long ready-made names", () => {
    expect(deckNameProblem("")).not.toBeNull();
    expect(deckNameProblem("   ")).not.toBeNull();
    expect(deckNameProblem("x".repeat(81))).not.toBeNull();
    expect(deckNameProblem("x".repeat(80))).toBeNull();
    expect(deckNameProblem("bad\nname")).not.toBeNull();
    expect(deckNameProblem("Night deck")).toBeNull();
    const long = "Test starter (every card number at least once, " + "and more ".repeat(20) + "; an approximation)";
    expect(shortDeckName(long)).toBe("Test starter");
    expect(deckNameProblem(shortDeckName("y".repeat(200)))).toBeNull();
    expect(deckNameProblem(shortDeckName("(odd)"))).toBeNull();
    expect(shortDeckName("Straw Hat Crew [ST-01]")).toBe("Straw Hat Crew");
    expect(deckCode("Straw Hat Crew [ST-01]")).toBe("ST-01");
    expect(deckCode("Test red (crew)")).toBeUndefined();
  });
  it("counts the size warning like the header: no Leader, no fixed cards", () => {
    const d = { id: "local-t", name: "n", cards: withFixed([["A-1", 1], ["A-2", 1]], rules) };
    expect(deckProgress(pack, rules, d).target).toBe(2);
    expect(deckWarnings(pack, rules, d)).toContain("Requires 2 cards · 1 selected.");
  });
});

it("distinguishes the printed Trigger line from mentions in an effect", () => {
  const mention = card("M-1", { text: "Choose a card with [Trigger].", effects: [] });
  const trigger = card("M-2", { text: "Draw a card.\n[Trigger] Draw a card.", effects: [] });
  expect(filterCards([mention, trigger], { ...DEFAULT_FILTERS, trigger: true })).toEqual([trigger]);
});

describe("a format's resource variant (for example a Double DON!! card)", () => {
  const variant = card("TX-DOUBLE", { name: "Test Double", kind: "resource", colors: [], stats: {}, text: "Invented test variant.", attach_bonus: 2000, supplied_by: "double-test", resource_first: true });
  const withVariant = { ...pack, cards: [...cards, variant] };
  const deck = (list: [string, number][]): LocalDeck => ({ id: "d", name: "Deck", cards: list });

  it("is never listed, parsed or added: the format adds it, a deck list never names it", () => {
    expect(deckCards(withVariant.cards).map((c) => c.id)).not.toContain("TX-DOUBLE");
    expect(deckCards(cards)).toBe(cards);
    expect(() => parseDeck("1xTX-DOUBLE", withVariant.cards)).toThrow(/isn't a card we know/);
    expect(addBlockReason(withVariant, rules, deck([["A-1", 1], ["A-6", 1]]), variant)).toMatch(/added by its format/);
    expect(deckWarnings(withVariant, rules, deck([["A-1", 1], ["A-6", 1], ["A-2", 2], ["TX-DOUBLE", 1]]))).toContain(
      "Test Double is added by its format. Deck lists never include it.");
  });

  it("leaves the fixed resource cards of a new deck alone", () => {
    expect(withFixed([["A-1", 1]], rules)).toEqual([["A-1", 1], ["A-6", 1]]);
  });
});

describe("community deck text (OPTCG Sim and deck sites)", () => {
  // Invented examples in the shapes players paste: these are not real deck lists.
  const op = (id: string, patch: Partial<CardInfo> = {}) => card(id, { name: `Card ${id}`, colors: ["red"], ...patch });
  const catalog = [
    op("OP01-001", { kind: "leader", stats: {} }), op("OP01-016"), op("OP01-025"), op("ST01-012"), op("P-001"), op("EB01-003"),
    op("OP05-060_p1", { name: "Separate art" }), op("OP05-060"),
    card("DON", { name: "DON!!", kind: "don", colors: [], stats: {} }),
  ];
  const fixed: [string, number][] = [["DON", 10]];
  const rulesWithDon: DeckRulesInfo = { ...rules, fixed_cards: fixed };

  it("reads the OPTCG Sim export exactly and writes it back byte for byte", () => {
    const sim = "1xOP01-001\n4xOP01-016\n4xOP01-025\n2xST01-012\n1xP-001\n3xEB01-003";
    const read = readDeckText(sim, catalog);
    expect(deckTextProblems(read)).toEqual([]);
    expect(read.cards).toEqual([["OP01-001", 1], ["OP01-016", 4], ["OP01-025", 4], ["ST01-012", 2], ["P-001", 1], ["EB01-003", 3]]);
    const deck: LocalDeck = { id: "d", name: "Sim", cards: withFixed(read.cards, rulesWithDon) };
    expect(exportDeck(deck, fixed, "OP01-001")).toBe(sim);
  });

  it("puts the Leader first and leaves out DON!! when exporting", () => {
    const deck: LocalDeck = { id: "d", name: "x", cards: [["OP01-016", 4], ["DON", 10], ["OP01-001", 1], ["P-001", 2]] };
    expect(exportDeck(deck, fixed, "OP01-001")).toBe("1xOP01-001\n4xOP01-016\n2xP-001");
  });

  it("accepts Windows line endings, separators, letter case, names and a byte-order mark", () => {
    const pasted = "\uFEFF1x op01-001\r\n4 X OP01-016\r\n4×OP01-025\r\n2 * st01-012\r\n1 p-001\r\n\r\n3xEB01-003 Some name\r\n";
    expect(readDeckText(pasted, catalog).cards).toEqual([["OP01-001", 1], ["OP01-016", 4], ["OP01-025", 4], ["ST01-012", 2], ["P-001", 1], ["EB01-003", 3]]);
    expect(readDeckText("4 Some Card Name OP01-016\n1 Leader Name (OP01-001)", catalog).cards).toEqual([["OP01-016", 4], ["OP01-001", 1]]);
    expect(readDeckText("1xOP01-001\r4xOP01-016", catalog).cards).toEqual([["OP01-001", 1], ["OP01-016", 4]]);
  });

  it("maps alternate art to the regular card unless the catalog has the art as its own card", () => {
    const read = readDeckText("1xOP01-001_p1\n2xOP01-016_P2\n2xOP01-016\n1xST01-012_r1\n4xOP05-060_p1", catalog);
    expect(read.cards).toEqual([["OP01-001", 1], ["OP01-016", 4], ["ST01-012", 1], ["OP05-060_p1", 4]]);
    expect(read.renamed).toEqual([{ from: "OP01-001_p1", to: "OP01-001" }, { from: "OP01-016_P2", to: "OP01-016" }, { from: "ST01-012_r1", to: "ST01-012" }]);
  });

  it("skips comments, headings and DON!! lines, and takes a first or last plain line as the name", () => {
    const site = "// exported from a deck site\nRed Test Deck\nLeader\n1xOP01-001\nCharacters (8)\n4xOP01-016\n4xOP01-025\n# events\nEvents: 0\n10xDON\n10 DON!!";
    const read = readDeckText(site, catalog, fixed);
    expect(deckTextProblems(read)).toEqual([]);
    expect(read.name).toBe("Red Test Deck");
    expect(read.cards).toEqual([["OP01-001", 1], ["OP01-016", 4], ["OP01-025", 4]]);
    expect(readDeckText("1xOP01-001\n4xOP01-016\nName: Trailing name", catalog).name).toBe("Trailing name");
    expect(readDeckText("1xOP01-001", catalog).name).toBeUndefined();
  });

  it("reports every problem in plain words, with line numbers", () => {
    const read = readDeckText("My deck\n1xOP01-001\n4xOP99-999\nsomething odd\n4 Unknown Name OP98-001\nOP01-016 x4\n0xOP01-025", catalog);
    expect(deckTextProblems(read)).toEqual([
      "Line 3: OP99-999 isn't a card we know. Check the card number.",
      "Line 5: OP98-001 isn't a card we know. Check the card number.",
      "Line 4 isn't a card line. Use one card per line, like 4xOP99-001.",
      "Line 6 needs the count first, like 4xOP01-016.",
      "Line 7 has a count that can't be right.",
    ]);
    expect(read.name).toBe("My deck");
    expect(deckTextProblems(readDeckText("1xOP01-001\n(op01-016) x4", catalog))).toEqual(["Line 2 needs the count first, like 4xOP01-016."]);
  });

  it("round-trips every deck: export, then import, gives the same cards", () => {
    const decks: [string, number][][] = [
      [["OP01-001", 1], ["OP01-016", 4], ["P-001", 4], ["EB01-003", 2]],
      [["OP01-001", 1], ["OP05-060_p1", 4], ["ST01-012", 1]],
    ];
    for (const cards of decks) {
      const deck: LocalDeck = { id: "d", name: "Round trip", cards: withFixed(cards, rulesWithDon) };
      const text = exportDeck(deck, fixed, "OP01-001");
      expect(withFixed(parseDeck(text, catalog), rulesWithDon)).toEqual(deck.cards);
      // Windows clipboards turn line feeds into CRLF: still the same deck.
      expect(withFixed(parseDeck(text.replace(/\n/g, "\r\n") + "\r\n", catalog), rulesWithDon)).toEqual(deck.cards);
    }
  });
});

it("keeps saved names unique while allowing an existing deck to be edited", () => {
  const decks = ["Sunny Day", "Sunny Day (2)", "x".repeat(80)].map((name, i) => ({ id: String(i), name, cards: [] }));
  expect(savedNameProblem("  sunny   DAY  ", decks)).toMatch(/already/);
  expect(savedNameProblem("Sunny Day", decks, "0")).toBeNull();
  expect(savedNameProblem("Sunny Day", decks, "1")).toMatch(/already/);
  expect(unusedDeckName("Sunny Day", decks)).toBe("Sunny Day (3)");
  expect(unusedDeckName("x".repeat(80), decks)).toBe("x".repeat(76) + " (2)");
});
