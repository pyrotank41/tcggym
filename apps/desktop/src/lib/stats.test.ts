import { describe, expect, it } from "vitest";
import type { MatchEntry } from "../stores/profile.ts";
import { applyFilter, countedGame, countedGames, DAY_MS, DEFAULT_FILTER, lastPlayedText, onlineGame, summarize } from "./stats.ts";

const NOW = new Date(2026, 11, 18, 15, 0).getTime();
let n = 0;
function entry(over: Partial<MatchEntry> = {}): MatchEntry {
  n += 1;
  return {
    id: `m${n}`, game: "onepiece", packId: "onepiece", date: NOW - n * 1000, mode: "program", level: "regular",
    leaders: ["Zoro", "Lucci"], result: "Win", score: 1, change: 0, bounty: 1000, replayId: null,
    format: "standard-2026-11-01", humanSeat: 0, firstSeat: 0, ...over,
  };
}

describe("which games count", () => {
  it("leaves out Solo practice and games for two on one computer", () => {
    expect(countedGame(entry({ mode: "solo" }))).toBeNull();
    expect(countedGame(entry({ mode: "friend" }))).toBeNull();
    expect(countedGame(entry({ mode: "program" }))?.mode).toBe("apps");
  });

  it("keeps the retired Ranked vs computer games as games against an app", () => {
    expect(countedGame(entry({ mode: "ranked" }))?.mode).toBe("apps");
  });

  it("reads old saves without a mode, seats or format", () => {
    const old = { ...entry(), mode: undefined, humanSeat: undefined, firstSeat: undefined, format: undefined } as unknown as MatchEntry;
    const g = countedGame(old)!;
    expect(g.mode).toBe("apps");
    expect(g.format).toBeUndefined();
    // Without the player's seat we can't tell which leader was theirs or who went first.
    expect(g.myLeader).toBeUndefined();
    expect(g.wentFirst).toBeUndefined();
    const s = summarize([g]);
    expect(s.games).toBe(1);
    expect(s.winRate).toBe(100);
    expect(s.first).toBeNull();
    expect(s.leaders).toEqual([]);
  });

  it("only counts the chosen game", () => {
    expect(countedGames([entry(), entry({ game: "gin" })], "onepiece")).toHaveLength(1);
  });

  it("reads the player's leader from their seat", () => {
    const g = countedGame(entry({ humanSeat: 1, firstSeat: 0, leaders: ["Zoro", "Lucci"] }))!;
    expect(g.myLeader).toBe("Lucci");
    expect(g.theirLeader).toBe("Zoro");
    expect(g.wentFirst).toBe(false);
  });
});

describe("filters", () => {
  const games = countedGames([
    entry({ date: NOW - DAY_MS }),
    entry({ date: NOW - 30 * DAY_MS }),
    entry({ date: NOW - 30 * DAY_MS - 1 }),
    entry({ date: NOW - 100 * DAY_MS, format: "extra-2026-06-01" }),
  ]);

  it("time range: the 30-day boundary is inclusive", () => {
    expect(applyFilter(games, { ...DEFAULT_FILTER, range: "30d" }, NOW)).toHaveLength(2);
    expect(applyFilter(games, { ...DEFAULT_FILTER, range: "all" }, NOW)).toHaveLength(4);
  });

  it("this season has no games until seasons exist", () => {
    expect(applyFilter(games, { ...DEFAULT_FILTER, range: "season" }, NOW)).toEqual([]);
  });

  it("format", () => {
    expect(applyFilter(games, { ...DEFAULT_FILTER, format: "extra-2026-06-01" }, NOW)).toHaveLength(1);
    expect(applyFilter(games, { ...DEFAULT_FILTER, format: "standard-2026-11-01" }, NOW)).toHaveLength(3);
  });

  it("mode", () => {
    expect(applyFilter(games, { ...DEFAULT_FILTER, mode: "apps" }, NOW)).toHaveLength(4);
    expect(applyFilter(games, { ...DEFAULT_FILTER, mode: "friends" }, NOW)).toHaveLength(0);
    expect(applyFilter(games, { ...DEFAULT_FILTER, mode: "bounty" }, NOW)).toHaveLength(0);
    expect(applyFilter(games, { ...DEFAULT_FILTER, mode: "quick" }, NOW)).toHaveLength(0);
  });
});

describe("summary", () => {
  it("is empty with no games", () => {
    expect(summarize([])).toEqual({
      games: 0, wins: 0, losses: 0, draws: 0, winRate: null, first: null, second: null,
      best: null, hardest: null, longestStreak: 0, leaders: [],
    });
  });

  it("counts draws as games, not wins, and draws break a streak", () => {
    const at = (d: number, score: number) => entry({ date: NOW - d * DAY_MS, score });
    // Oldest first: W W D W W W L
    const s = summarize(countedGames([at(7, 1), at(6, 1), at(5, 0.5), at(4, 1), at(3, 1), at(2, 1), at(1, 0)]));
    expect(s.games).toBe(7);
    expect([s.wins, s.losses, s.draws]).toEqual([5, 1, 1]);
    expect(s.winRate).toBe(71);
    expect(s.longestStreak).toBe(3);
  });

  it("going first and going second", () => {
    const s = summarize(countedGames([
      entry({ firstSeat: 0, score: 1 }), entry({ firstSeat: 0, score: 0 }),
      entry({ firstSeat: 1, score: 0 }), entry({ firstSeat: 1, score: 0 }),
    ]));
    expect(s.first).toBe(50);
    expect(s.second).toBe(0);
  });

  it("best leader and hardest matchup need enough games", () => {
    const games = countedGames([
      // Robin: 1 game, 100% — too few to be best.
      entry({ leaders: ["Robin", "Nami"], score: 1 }),
      // Zoro: 3 games, 67%.
      entry({ leaders: ["Zoro", "Lucci"], score: 1 }),
      entry({ leaders: ["Zoro", "Lucci"], score: 0 }),
      entry({ leaders: ["Zoro", "Nami"], score: 1 }),
      // Luffy: 3 games, 33%.
      entry({ leaders: ["Luffy", "Lucci"], score: 0 }),
      entry({ leaders: ["Luffy", "Lucci"], score: 0 }),
      entry({ leaders: ["Luffy", "Nami"], score: 1 }),
    ]);
    const s = summarize(games);
    expect(s.best).toEqual({ leader: "Zoro", games: 3, winRate: 67 });
    // vs Lucci 1 of 4, vs Nami 3 of 3.
    expect(s.hardest).toEqual({ leader: "Lucci", games: 4, winRate: 25 });
    expect(s.leaders.map(l => [l.leader, l.games])).toEqual([["Zoro", 3], ["Luffy", 3], ["Robin", 1]]);
  });

  it("no best leader below the minimum", () => {
    const s = summarize(countedGames([entry(), entry()]));
    expect(s.best).toBeNull();
    expect(s.hardest).toBeNull();
  });

  it("the leaders table splits going first and second, and keeps the last game's date", () => {
    const s = summarize(countedGames([
      entry({ date: NOW - DAY_MS, firstSeat: 0, score: 1 }),
      entry({ date: NOW - 5 * DAY_MS, firstSeat: 1, score: 0 }),
      entry({ date: NOW - 9 * DAY_MS, firstSeat: undefined, score: 1 }),
    ]));
    expect(s.leaders).toEqual([{ leader: "Zoro", games: 3, winRate: 67, first: 100, second: 0, lastPlayed: NOW - DAY_MS }]);
  });
});

describe("last played", () => {
  it("reads like a person would say it", () => {
    expect(lastPlayedText(NOW - 1000, NOW)).toBe("today");
    expect(lastPlayedText(NOW - DAY_MS, NOW)).toBe("yesterday");
    expect(lastPlayedText(NOW - 3 * DAY_MS, NOW)).toBe("3 days ago");
    expect(lastPlayedText(NOW - 8 * DAY_MS, NOW)).toBe("last week");
    expect(lastPlayedText(NOW - 15 * DAY_MS, NOW)).toBe("2 weeks ago");
  });
});

describe("online games", () => {
  const row = (over = {}) => ({
    code: "ABCD", pack: "onepiece-ruleset", finished_at: new Date(NOW - DAY_MS).toISOString(), seat: 1,
    has_program_seat: false, replay_available: true, result: { winner: 1, reason: "damage-out" }, ...over,
  });

  it("a game against a person is a Friends game, against an app an Apps game", () => {
    expect(onlineGame(row(), "onepiece-ruleset")).toEqual({ id: "online:ABCD", date: NOW - DAY_MS, mode: "friends", score: 1 });
    expect(onlineGame(row({ has_program_seat: true, result: { winner: 0, reason: "conceded" } }), "onepiece-ruleset"))
      .toMatchObject({ mode: "apps", score: 0 });
    expect(onlineGame(row({ result: { winner: null, reason: "turn-limit" } }), "onepiece-ruleset")?.score).toBe(0.5);
  });

  it("only counts the chosen game's rooms", () => {
    expect(onlineGame(row({ pack: "gin" }), "onepiece-ruleset")).toBeNull();
    expect(onlineGame(row({ pack: null }), "onepiece-ruleset")).toBeNull();
  });

  it("has no format, so a format filter leaves it out", () => {
    const g = onlineGame(row(), "onepiece-ruleset")!;
    expect(applyFilter([g], { ...DEFAULT_FILTER, mode: "friends" }, NOW)).toHaveLength(1);
    expect(applyFilter([g], { ...DEFAULT_FILTER, format: "standard-2026-11-01" }, NOW)).toHaveLength(0);
  });
});
