import { localMode } from "../lib/localStorageUpgrade.ts";
import { createStore } from "zustand/vanilla";
import type { ProgramLevel, GameMode, LocalDeck, PackSource } from "@tcggym/engine-client";

export const PROGRAM_LEVELS = {
  rookie: { label: "Rookie", rating: 800, detail: "Picks a random legal move." },
  regular: { label: "Regular", rating: 1000, detail: "Plays cards and attacks more often." },
  challenger: { label: "Challenger", rating: 1200, detail: "Also weighs visible battle power." },
} satisfies Record<ProgramLevel, { label: string; rating: number; detail: string }>;

/** The built-in opponent, described honestly (owner-approved wording). */
export const BUILTIN_OPPONENT = {
  name: "Built-in opponent",
  tag: "Basic · comes with TCGgym",
  detail: "Good for learning the rules and testing how your deck draws. It won't play like a strong person.",
};

export interface MatchEntry {
  rulesVersion?: string;
  format?: string;
  id: string;
  game: string;
  packId: string;
  date: number;
  mode: GameMode;
  level: ProgramLevel;
  leaders: (string | null)[];
  result: "Win" | "Loss" | "Draw" | string;
  score: number;
  change: number;
  bounty: number;
  replayId: string | null;
  /** The player's seat and the seat that went first (left out in entries saved before 0.3). */
  humanSeat?: number;
  firstSeat?: number;
}

type Finished = Omit<MatchEntry, "change" | "bounty" | "replayId">;

/**
 * The last format and deck picked for a game, in any way to play (and by the deck viewer's "Use this
 * deck"). Every way to play pre-selects them on steps 1 and 2. Keyed like `decks`, by game.
 */
export interface GamePicks {
  format?: string;
  deckId?: string;
}

interface ProfileData {
  lastGame: PackSource | null;
  decks: Record<string, LocalDeck[]>;
  matches: MatchEntry[];
  picks: Record<string, GamePicks>;
}

export interface ProfileState extends ProfileData {
  storageError: boolean;
  pick(source: PackSource | null): void;
  /** Remember the format and/or deck picked for a game. A field left out keeps its value; `undefined` clears it. */
  remember(game: string, picks: GamePicks): void;
  putDeck(pack: string, deck: LocalDeck): void;
  removeDeck(pack: string, id: string): void;
  finish(entry: Finished): void;
  attachReplay(id: string, replayId: string): void;
}

const KEY = "tcggym.profile.v1";

export function currentBounty(matches: MatchEntry[], game: string) {
  return matches.find((entry) => entry.game === game && entry.mode === "ranked")?.bounty ?? 1000;
}

export function nextBounty(bounty: number, opponent: number, score: number) {
  const expected = 1 / (1 + 10 ** ((opponent - bounty) / 400));
  return Math.max(0, bounty + Math.round(32 * (score - expected)));
}

const text = (value: unknown) => typeof value === "string" && value.length > 0 && value.length <= 200 ? value : undefined;

// Older profiles have no picks; a damaged entry is dropped rather than pre-selecting something odd.
function readPicks(raw: unknown): Record<string, GamePicks> {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
  const out: Record<string, GamePicks> = {};
  for (const [game, value] of Object.entries(raw as Record<string, unknown>)) {
    if (!value || typeof value !== "object") continue;
    const { format, deckId } = value as Record<string, unknown>;
    const picks: GamePicks = {};
    if (text(format)) picks.format = format as string;
    if (text(deckId)) picks.deckId = deckId as string;
    if (picks.format || picks.deckId) out[game] = picks;
  }
  return out;
}

function read(): ProfileData {
  const empty: ProfileData = { lastGame: null, decks: {}, matches: [], picks: {} };
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "null") as Partial<ProfileData> | null;
    if (!raw) return empty;
    return { lastGame: raw.lastGame ?? null, decks: raw.decks ?? {}, matches: Array.isArray(raw.matches) ? raw.matches.map(entry => ({ ...entry, mode: localMode(entry.mode) })) : [], picks: readPicks(raw.picks) };
  } catch {
    return empty;
  }
}

export function createProfileStore() {
  return createStore<ProfileState>((set, get) => {
    const store = (patch: Partial<ProfileData>) => {
      set(patch);
      const { lastGame, decks, matches, picks } = get();
      try {
        localStorage.setItem(KEY, JSON.stringify({ lastGame, decks, matches, picks }));
        set({ storageError: false });
      } catch {
        set({ storageError: true });
      }
    };
    return {
      ...read(),
      storageError: false,
      pick: (lastGame) => store({ lastGame }),
      remember: (game, next) => {
        const merged: GamePicks = { ...get().picks[game], ...next };
        const kept: GamePicks = {};
        if (text(merged.format)) kept.format = merged.format;
        if (text(merged.deckId)) kept.deckId = merged.deckId;
        const { [game]: _old, ...others } = get().picks;
        store({ picks: kept.format || kept.deckId ? { ...others, [game]: kept } : others });
      },
      putDeck: (pack, deck) => {
        const decks = get().decks;
        const previous = decks[pack] ?? [];
        // The deck viewer shows when a deck was last saved.
        const saved = { ...deck, edited: Date.now() };
        const items = previous.some((d) => d.id === deck.id) ? previous.map((d) => d.id === deck.id ? saved : d) : [...previous, saved];
        store({ decks: { ...decks, [pack]: items } });
      },
      removeDeck: (pack, id) => {
        const decks = get().decks;
        store({ decks: { ...decks, [pack]: (decks[pack] ?? []).filter((d) => d.id !== id) } });
      },
      finish: (entry) => {
        const matches = get().matches;
        if (matches.some((match) => match.id === entry.id)) return;
        const before = currentBounty(matches, entry.game);
        const bounty = entry.mode === "ranked" ? nextBounty(before, PROGRAM_LEVELS[entry.level].rating, entry.score) : before;
        store({ matches: [{ ...entry, change: bounty - before, bounty, replayId: null }, ...matches] });
      },
      attachReplay: (id, replayId) => store({ matches: get().matches.map((match) => match.id === id ? { ...match, replayId } : match) }),
    };
  });
}
