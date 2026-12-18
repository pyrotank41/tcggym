import { describe, expect, it } from "vitest";
import { createProfileStore, currentBounty, nextBounty } from "./profile.ts";

const result = {
  id: "match-1", game: "test", packId: "test-pack", date: 42, mode: "ranked" as const, level: "challenger" as const,
  leaders: ["Twilight Captain", "Lunar Guardian"], result: "Win", score: 1,
};

describe("bounty", () => {
  it("starts at 1000 and moves further for an upset", () => {
    expect(currentBounty([], "test")).toBe(1000);
    expect([nextBounty(1000, 800, 1), nextBounty(1000, 1000, 1), nextBounty(1000, 1200, 1)]).toEqual([1008, 1016, 1024]);
    expect(nextBounty(1000, 800, 0)).toBe(976);
    expect(nextBounty(1000, 1000, 0.5)).toBe(1000);
  });

  it("saves each result once and retains match details and replay links across restarts", () => {
    const profile = createProfileStore();
    profile.getState().finish(result);
    profile.getState().attachReplay(result.id, "hub-match-1");
    profile.getState().finish(result);
    profile.getState().finish({ ...result, id: "match-2", mode: "friend", score: 0 });
    const reopened = createProfileStore().getState();
    expect(reopened.matches).toHaveLength(2);
    expect(reopened.matches[0]).toMatchObject({ bounty: 1024, change: 0, replayId: null });
    expect(reopened.matches[1]).toMatchObject({ ...result, replayId: "hub-match-1", bounty: 1024, change: 24 });
    expect(currentBounty(reopened.matches, "another-game")).toBe(1000);
  });
});

describe("remembered picks", () => {
  it("keeps one format and deck per game, shared by every way to play, across restarts", () => {
    localStorage.clear();
    const profile = createProfileStore();
    expect(profile.getState().picks).toEqual({});
    profile.getState().remember("onepiece", { format: "standard" });
    profile.getState().remember("onepiece", { deckId: "local-red" });
    profile.getState().remember("gin-rummy", { deckId: "standard" });
    expect(createProfileStore().getState().picks).toEqual({ onepiece: { format: "standard", deckId: "local-red" }, "gin-rummy": { deckId: "standard" } });
    // A new pick replaces the old one; clearing both forgets the game.
    profile.getState().remember("onepiece", { format: "extra" });
    expect(profile.getState().picks.onepiece).toEqual({ format: "extra", deckId: "local-red" });
    profile.getState().remember("gin-rummy", { deckId: undefined });
    expect(createProfileStore().getState().picks).toEqual({ onepiece: { format: "extra", deckId: "local-red" } });
  });

  it("loads an older profile without picks, and drops damaged picks", () => {
    localStorage.setItem("tcggym.profile.v1", JSON.stringify({ lastGame: null, decks: {}, matches: [] }));
    expect(createProfileStore().getState().picks).toEqual({});
    localStorage.setItem("tcggym.profile.v1", JSON.stringify({ picks: { onepiece: { format: 7, deckId: "local-a" }, bad: "x", empty: {} } }));
    const state = createProfileStore().getState();
    expect(state.picks).toEqual({ onepiece: { deckId: "local-a" } });
    expect(state.matches).toEqual([]);
    localStorage.setItem("tcggym.profile.v1", JSON.stringify({ picks: [1, 2] }));
    expect(createProfileStore().getState().picks).toEqual({});
  });
});

describe("deck edit time", () => {
  it("stamps a deck when it is saved, so the deck viewer can show it", () => {
    localStorage.clear();
    const profile = createProfileStore();
    const before = Date.now();
    profile.getState().putDeck("onepiece", { id: "local-a", name: "A", cards: [] });
    const saved = createProfileStore().getState().decks.onepiece![0]!;
    expect(saved.edited).toBeGreaterThanOrEqual(before);
    expect(saved).toMatchObject({ id: "local-a", name: "A", cards: [] });
  });
});
