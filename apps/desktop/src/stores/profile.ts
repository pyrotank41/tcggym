import { localMode } from "../lib/localStorageUpgrade.ts";
import { createStore } from "zustand/vanilla";
import type { ProgramLevel, GameMode, LocalDeck, PackSource } from "@tcggym/engine-client";

export const PROGRAM_LEVELS = {
  rookie: { label: "Rookie", rating: 800, detail: "Picks a random legal move." },
  regular: { label: "Regular", rating: 1000, detail: "Plays cards and attacks more often." },
  challenger: { label: "Challenger", rating: 1200, detail: "Also weighs visible battle power." },
} satisfies Record<ProgramLevel, { label: string; rating: number; detail: string }>;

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
}

type Finished = Omit<MatchEntry, "change" | "bounty" | "replayId">;

interface ProfileData {
  lastGame: PackSource | null;
  decks: Record<string, LocalDeck[]>;
  matches: MatchEntry[];
}

export interface ProfileState extends ProfileData {
  storageError: boolean;
  pick(source: PackSource): void;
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

function read(): ProfileData {
  const empty: ProfileData = { lastGame: null, decks: {}, matches: [] };
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "null") as Partial<ProfileData> | null;
    if (!raw) return empty;
    return { lastGame: raw.lastGame ?? null, decks: raw.decks ?? {}, matches: Array.isArray(raw.matches) ? raw.matches.map(entry => ({ ...entry, mode: localMode(entry.mode) })) : [] };
  } catch {
    return empty;
  }
}

export function createProfileStore() {
  return createStore<ProfileState>((set, get) => {
    const store = (patch: Partial<ProfileData>) => {
      set(patch);
      const { lastGame, decks, matches } = get();
      try {
        localStorage.setItem(KEY, JSON.stringify({ lastGame, decks, matches }));
        set({ storageError: false });
      } catch {
        set({ storageError: true });
      }
    };
    return {
      ...read(),
      storageError: false,
      pick: (lastGame) => store({ lastGame }),
      putDeck: (pack, deck) => {
        const decks = get().decks;
        const previous = decks[pack] ?? [];
        const items = previous.some((d) => d.id === deck.id) ? previous.map((d) => d.id === deck.id ? deck : d) : [...previous, deck];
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
