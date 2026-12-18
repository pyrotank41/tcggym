// Example Views of a Gin Rummy match (pack family `knock-rummy`), shaped exactly as the engine sends them. Tests only.
// Seat 0 is the viewer unless noted. Handles are arbitrary numbers, as the engine assigns them at random.
import type { CardView, Choice, MeldsView, PackInfo, PlayerView, RoundView, View, ZoneView } from "@tcggym/engine-client";

const HANDLES: Record<string, number> = {};
let next = 4100;
/** The same card always gets the same handle across fixtures. */
export const cv = (id: string): CardView => ({ handle: (HANDLES[id] ??= (next += 37)), id, rested: false, mods: [] });
export const cards = (ids: string) => ids.split(" ").filter(Boolean).map(cv);
export const handleOf = (id: string) => cv(id).handle;

const hand = (seat: number, viewer: number, ids: string, count?: number): ZoneView => {
  const list = cards(ids);
  return seat === viewer ? { name: "hand", count: list.length, cards: list } : { name: "hand", count: count ?? list.length, cards: null };
};
const player = (seat: number, score: number, won: number, zone: ZoneView): PlayerView => ({
  seat, alive: true, counters: [{ name: "score", value: score }, { name: "hands-won", value: won }], zones: [zone],
});
const table = (stock: number, discard: string): ZoneView[] => {
  const pile = cards(discard);
  return [{ name: "stock", count: stock, cards: null }, { name: "discard", count: pile.length, cards: pile }];
};
const melds = (groups: [("set" | "run"), string][], deadwood: string, points: number): MeldsView => ({
  melds: groups.map(([kind, ids]) => ({ kind, cards: cards(ids) })), deadwood: cards(deadwood), deadwood_points: points,
});
const select = (ids: string): Choice[] => cards(ids).map((c) => ({ type: "select", card: c.handle }));

/** Hand 2 of the match, as it was scored: seat 0 knocked with 4 and seat 1 was left with 17. */
export const hand2Scored: RoundView = {
  hand: 2, dealer: 1, status: "scored", knocker: 0, gin: false, knock_card: cv("9S"),
  seats: [
    { seat: 0, melds: [{ kind: "run", cards: cards("3C 4C 5C"), laid_off: [] }, { kind: "set", cards: cards("8S 8H 8D"), laid_off: [] }, { kind: "run", cards: cards("10H JH QH"), laid_off: [] }],
      deadwood: cards("4D"), deadwood_points: 4, revealed: true },
    { seat: 1, melds: [{ kind: "set", cards: cards("KS KD KC"), laid_off: [] }, { kind: "run", cards: cards("5S 6S 7S"), laid_off: [] }],
      deadwood: cards("AH 2C 6D 8C"), deadwood_points: 17, revealed: true },
  ],
  lines: [{ seat: 0, label: "deadwood difference", points: 13 }],
  winner: 0, points: 13, scores: [31, 18],
};

const base = {
  prompt: null,
  result: null,
} as const;

// Hand 3. Seat 0 holds a run of hearts, three nines and four loose cards; the top discard (8H) extends the run.
const HAND3 = "2S 9S 5H 6H 7H 3D 9D KD AC 9C";
const HAND3_MELDS = melds([["run", "5H 6H 7H"], ["set", "9S 9D 9C"]], "AC 2S 3D KD", 16);

/** Draw step: stock or the 8 of hearts. */
export const drawView: View = {
  ...base, viewer: 0, turn: 21, active: 0, phase: "draw", decision_maker: 0,
  players: [player(0, 31, 2, hand(0, 0, HAND3)), player(1, 18, 1, hand(1, 0, "", 10))],
  legal_choices: [{ type: "mode", index: 0 }, { type: "mode", index: 1 }],
  table: table(29, "QC 3H 8H"),
  melds: HAND3_MELDS,
  round: hand2Scored,
};

const HAND3_TAKEN = "2S 9S 5H 6H 7H 8H 3D 9D KD AC 9C";
const HAND3_TAKEN_MELDS = melds([["run", "5H 6H 7H 8H"], ["set", "9S 9D 9C"]], "AC 2S 3D KD", 16);

/** Discard step after taking the 8 of hearts: it may not go straight back. Discarding the king leaves 6, so a knock is legal. */
export const discardView: View = {
  ...drawView, phase: "discard",
  players: [player(0, 31, 2, hand(0, 0, HAND3_TAKEN)), player(1, 18, 1, hand(1, 0, "", 10))],
  legal_choices: [...select("2S 9S 5H 6H 7H 3D 9D KD AC 9C"), { type: "answer", yes: true }],
  table: table(29, "QC 3H"),
  melds: HAND3_TAKEN_MELDS,
};

/** Knock discard: only the king leaves 10 or less. */
export const knockDiscardView: View = {
  ...discardView, phase: "knock-discard",
  legal_choices: [...select("KD"), { type: "answer", yes: false }],
};

/** Waiting: the opponent is drawing. */
export const waitingView: View = {
  ...drawView, active: 1, decision_maker: 1, legal_choices: [],
};

// Lay-off in hand 3: seat 1 knocked with 2 (knock discard QS); seat 0 may lay off 7C on the club run and JD on the diamond run.
const KNOCKER_HAND = "JS 4C 5C 6C JC 2H JH 8D 9D 10D";
const DEFENDER_HAND = "2S 3S 4S 5H 6H 7H 7C JD KD QH";
export const layingOff: RoundView = {
  hand: 3, dealer: 0, status: "laying-off", knocker: 1, gin: false, knock_card: cv("QS"),
  seats: [
    { seat: 0, melds: [], deadwood: [], deadwood_points: 0, revealed: false },
    { seat: 1, melds: [{ kind: "run", cards: cards("4C 5C 6C"), laid_off: [] }, { kind: "set", cards: cards("JS JH JC"), laid_off: [] },
      { kind: "run", cards: cards("8D 9D 10D"), laid_off: [] }], deadwood: cards("2H"), deadwood_points: 2, revealed: true },
  ],
  lines: [], winner: null, points: 0, scores: [31, 18],
};

/** The defender (seat 0) lays off. */
export const layOffView: View = {
  ...base, viewer: 0, turn: 27, active: 0, phase: "lay-off", decision_maker: 0,
  players: [player(0, 31, 2, hand(0, 0, DEFENDER_HAND)), player(1, 18, 1, hand(1, 0, "", 10))],
  legal_choices: [...select("7C JD"), { type: "end-phase" }],
  table: table(17, "QC 3H 8H 2D AS 6S 4H"),
  melds: melds([["run", "2S 3S 4S"], ["run", "5H 6H 7H"]], "7C JD QH KD", 37),
  round: layingOff,
};

/** The same moment seen by the knocker (seat 1): the defender's cards stay hidden. */
export const knockerWaitingView: View = {
  ...base, viewer: 1, turn: 27, active: 0, phase: "lay-off", decision_maker: 0,
  players: [player(0, 31, 2, hand(0, 1, "", 10)), player(1, 18, 1, hand(1, 1, KNOCKER_HAND))],
  legal_choices: [],
  table: table(17, "QC 3H 8H 2D AS 6S 4H"),
  melds: melds([["run", "4C 5C 6C"], ["set", "JS JH JC"], ["run", "8D 9D 10D"]], "2H", 2),
  round: layingOff,
};

/** Hand 3 once scored: seat 0 laid off 7C and JD, kept 20 deadwood; seat 1 scores the 18-point difference. */
export const hand3Scored: RoundView = {
  hand: 3, dealer: 0, status: "scored", knocker: 1, gin: false, knock_card: cv("QS"),
  seats: [
    { seat: 0, melds: [{ kind: "run", cards: cards("2S 3S 4S"), laid_off: [] }, { kind: "run", cards: cards("5H 6H 7H"), laid_off: [] }],
      deadwood: cards("QH KD"), deadwood_points: 20, revealed: true },
    { seat: 1, melds: [{ kind: "run", cards: cards("4C 5C 6C"), laid_off: cards("7C") }, { kind: "set", cards: cards("JS JH JC"), laid_off: [] },
      { kind: "run", cards: cards("8D 9D 10D"), laid_off: cards("JD") }], deadwood: cards("2H"), deadwood_points: 2, revealed: true },
  ],
  lines: [{ seat: 1, label: "deadwood difference", points: 18 }],
  winner: 1, points: 18, scores: [31, 36],
};

/** Hand 4 begins (seat 1, the winner of hand 3, dealt): seat 0 is offered the upcard; hand 3's summary is still there. */
export const upcardView: View = {
  ...base, viewer: 0, turn: 28, active: 0, phase: "offer-upcard", decision_maker: 0,
  players: [player(0, 31, 2, hand(0, 0, "AS 4S 5S 6S 2H 2D 7D 10D 8C QC")), player(1, 36, 2, hand(1, 0, "", 10))],
  legal_choices: [{ type: "mode", index: 1 }, { type: "pass" }],
  table: table(31, "3S"),
  melds: melds([["run", "4S 5S 6S"]], "AS 2H 2D 7D 8C 10D QC", 41),
  round: hand3Scored,
};

/** The match is over: seat 0 went gin in hand 9 and passed 100. */
export const matchOverView: View = {
  ...base, viewer: 0, turn: 88, active: 0, phase: "match-over", decision_maker: null,
  result: { winner: 0, reason: { kind: "score" } },
  players: [player(0, 112, 5, hand(0, 0, "")), player(1, 64, 3, hand(1, 0, "", 0))],
  legal_choices: [],
  table: table(14, "QC 3H 8H 2H AS 6S 10C 9C KS 10S JD 5D 5C 8S"),
  melds: null,
  round: {
    hand: 9, dealer: 1, status: "scored", knocker: 0, gin: true, knock_card: cv("KH"),
    seats: [
      { seat: 0, melds: [{ kind: "run", cards: cards("AD 2D 3D 4D"), laid_off: [] }, { kind: "set", cards: cards("7S 7H 7C"), laid_off: [] },
        { kind: "run", cards: cards("9H 10H JH"), laid_off: [] }], deadwood: [], deadwood_points: 0, revealed: true },
      { seat: 1, melds: [{ kind: "set", cards: cards("QS QH QD"), laid_off: [] }], deadwood: cards("AC 3C 4H 6H 6C 2S 3S"), deadwood_points: 25, revealed: true },
    ],
    lines: [{ seat: 0, label: "deadwood", points: 25 }, { seat: 0, label: "gin bonus", points: 25 }],
    winner: 0, points: 50, scores: [112, 64],
  },
  tally: {
    target: 100, shutout: false,
    seats: [
      { seat: 0, points: 112, hands_won: 5, line_bonus: 125, game_bonus: 100, total: 337 },
      { seat: 1, points: 64, hands_won: 3, line_bonus: 75, game_bonus: 0, total: 139 },
    ],
  },
};

/** A pack with the knock-rummy family, enough for the table. */
export const ginPack = {
  pack_id: "gin-rummy", pack_version: "0.1.0", game: "gin-rummy", title: "Gin Rummy", ruleset_id: "gin-rummy", ruleset_version: "0.1.0",
  rules_source: "RULES.md", license: "AGPL-3.0-or-later", art: "own-faces", bundled: false, players: 2, stats: [], zones: [], counters: [],
  roles: { library: "stock", hand: "hand", trash: "discard", board: "melds" }, kinds: [], phases: [], deck_min: 52, deck_max: 52, max_copies: 1,
  turn_limit: 0, decks: [{ id: "standard", name: "Standard deck", size: 52, cards: [] }], cards: [], family: "knock-rummy",
} satisfies PackInfo;
