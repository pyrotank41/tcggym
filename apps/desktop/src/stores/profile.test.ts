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
