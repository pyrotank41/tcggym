import { FakeClient, type GameSnapshot, type PackInfo } from "@tcggym/engine-client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { clockAt, defaultTimer, freshClock, restoreClock, saveClock } from "../lib/matchTimer.ts";
import { resultAtLimit, trackRound } from "../lib/round.ts";
import { createGameStore } from "./game.ts";

const req = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0,
  hub: { match_id: "round-qa", level: "regular" as const, mode: "program" as const, custom_decks: [] } };
const timer = { ...defaultTimer, mode: "tournament" as const };
const client = new FakeClient();
const initial = await client.startGame(req);
const pack: PackInfo = { ...await client.packInfo(req.pack_id), life_tiebreaks: true, game: "example", damage_zone: "life" };
function position(turn: number, a = [3, 20, 2], b = [3, 20, 2]): GameSnapshot {
  const snap = structuredClone(initial);
  const v = snap.observation.view;
  v.turn = turn;
  v.active = turn % 2;
  for (const p of v.players) {
    p.zones = ["life", pack.roles.library, pack.roles.board].map((name, i) => ({
      name, count: (p.seat === 0 ? a : b)[i]!, cards: null,
    }));
  }
  return snap;
}
const start = trackRound({ ...freshClock(timer), elapsed: 1800000 }, pack, position(7));
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); localStorage.clear(); });

describe("single game qualifying overtime", () => {
  it("finishes turn 0 and all three additional turns before applying tiebreakers", () => {
    let clock = start;
    for (const n of [7,8,9,10]) {
      const s = position(n);
      clock = trackRound(clock, pack, s);
      expect(clock.round?.zero).toBe(7);
      expect(resultAtLimit(clock, s)).toBeNull();
    }
    const end = position(11, [3,20,2], [3,19,2]);
    clock = trackRound(clock, pack, end);
    expect(resultAtLimit(clock, end)).toMatchObject({ winner: null, cutoff: "End of extra turn 3" });
  });

  it.each([
    [[4,1,0], [3,20,4], 0, "Life"],
    [[3,12,4], [3,20,1], 1, "cards in deck"],
    [[3,20,2], [3,20,1], 0, "Characters"],
  ] as const)("scores the public counts in order", (a,b,winner,reason) => {
    const s = position(8, [...a], [...b]);
    const clock = trackRound({ ...start, elapsed: 2100000 }, pack, s);
    const result = resultAtLimit(clock, s);
    expect(result?.winner).toBe(winner);
    expect(result?.reason).toContain(reason);
  });

  it("tracks the most recent Life removal before time and preserves it in saves", () => {
    const before = trackRound(freshClock(timer), pack, position(6, [4,20,2]));
    const after = trackRound({ ...before, elapsed: 1800000 }, pack, position(7));
    saveClock("test", req.pack_id, after);
    const restored = restoreClock("test", req.pack_id, defaultTimer);
    expect(restored.round).toEqual(after.round);
    expect(resultAtLimit({ ...restored, elapsed: 2100000 }, position(7))?.winner).toBe(0);
  });

  it("waits for the battle and subsequent effects at five minutes", () => {
    const s = position(7);
    const clock = { ...start, elapsed: 2100000 };
    s.observation.pending = [{ kind: "battle", action: 1, player: 0, source: 1, target: { kind: "player", seat: 1 } }];
    expect(resultAtLimit(clock, s)).toBeNull();
    s.observation.pending = [{ kind: "effect", source: null, player: 1, detail: null }];
    expect(resultAtLimit(clock, s)).toBeNull();
    s.observation.pending = [];
    expect(resultAtLimit(clock, s)?.cutoff).toBe("Five minutes elapsed");
    expect(resultAtLimit(clock, { ...s, status: "over" })).toBeNull();
  });

  it("ends idle games on time, excludes pauses, blocks more moves and never concedes", async () => {
    vi.useFakeTimers();
    const c = new FakeClient();
    vi.spyOn(c, "packInfo").mockResolvedValue(pack);
    const zones = [{ hand: [], life: [], deck: ["A"], deck_list: ["A"] }, { hand: ["B"], life: [], deck: [], deck_list: ["B"] }];
    const finishLocalRound = vi.fn(async () => zones);
    Object.assign(c, { finishLocalRound });
    const choose = vi.spyOn(c, "chooseHub"), concede = vi.spyOn(c, "concede");
    const read = createGameStore(c, () => 0, undefined, undefined, () => timer).getState;
    await read().startHub(req);
    expect(read().visibleFrames()).toEqual([]);
    await vi.advanceTimersByTimeAsync(1800000);
    expect(read().clock?.round?.zero).toBe(1);
    read().pause();
    await vi.advanceTimersByTimeAsync(400000);
    read().continuePlay();
    await vi.advanceTimersByTimeAsync(299999);
    expect(read().roundResult).toBeNull();
    await vi.advanceTimersByTimeAsync(1);
    expect(read().snapshot?.status).toBe("over");
    expect(read().roundResult?.cutoff).toBe("Five minutes elapsed");
    expect(finishLocalRound).toHaveBeenCalledWith(read().snapshot!.game_id, false);
    expect(read().snapshot?.final_zones).toEqual(zones);
    const frames = read().visibleFrames();
    expect(frames.at(-1)?.final_zones).toEqual(zones);
    expect(frames.at(-1)?.observation).toBe(read().snapshot!.observation);
    expect(frames.every(frame => frame.observation.view.viewer === read().snapshot!.human_seat)).toBe(true);
    expect(clockAt(read().clock!, performance.now()).elapsed).toBe(2100000);
    await read().choose({ type: "end-phase" });
    expect(choose).not.toHaveBeenCalled();
    expect(concede).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });
});

it("does not let the host's automatic draw break a tie after an effect finishes in overtime", () => {
  const last = position(7);
  last.observation.pending = [{ kind: "effect", source: null, player: 1, detail: null }];
  const late = trackRound({ ...start, elapsed: 2100100 }, pack, last);
  expect(resultAtLimit(late, last)).toBeNull();
  const next = position(8, [3,19,2]);
  next.moves = [{ from: { seat: 0, zone: pack.roles.library }, to: { seat: 0, zone: pack.roles.hand }, face_from: false, face_to: true }];
  const resolved = trackRound(late, pack, next);
  expect(resultAtLimit(trackRound(resolved, pack, next), next)?.winner).toBeNull();
});
