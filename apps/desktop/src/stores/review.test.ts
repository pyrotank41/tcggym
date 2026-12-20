import { FakeClient, type GameMode } from "@tcggym/engine-client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { clockAt } from "../lib/matchTimer.ts";
import { replayTimes } from "../lib/matchTimer.ts";
import { createGameStore } from "./game.ts";

const hub = { match_id: "train-123", mode: "program" as GameMode, level: "regular" as const, custom_decks: [] };
const req = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, hub };
class ReviewClient extends FakeClient {
  override async packInfo(id: string) {
    return { ...await super.packInfo(id), life_tiebreaks: true, game: "onepiece" };
  }
  override async concede(id: number) {
    return { ...await super.concede(id), hub };
  }
  async loadHub(id: string) {
    return { ...await this.loadGame(id), hub };
  }
}
async function start(mode: GameMode = "program", enabled = true) {
  const c = new ReviewClient();
  const game = createGameStore(c, () => 400, undefined, undefined, undefined, () => enabled);
  await game.getState().startHub({ ...req, hub: { ...hub, mode } });
  return { c, read: game.getState };
}
beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); localStorage.clear(); });

it("pauses the player, locks input and continues exactly where the clock stopped", async () => {
  const { c, read } = await start("program", false);
  const first = read().snapshot;
  vi.advanceTimersByTime(1200);
  read().pause();
  vi.advanceTimersByTime(23000);
  await read().choose({ type: "end-phase" });
  await read().concede();
  expect(read().snapshot).toBe(first);
  expect(read().clock).toMatchObject({ since: null, elapsed: 1200 });
  read().continuePlay();
  vi.advanceTimersByTime(500);
  expect(clockAt(read().clock!, performance.now())).toMatchObject({ elapsed: 1700, spent: [1700, 0] });
  await read().choose({ type: "end-phase" });
  expect(await c.listSaves()).toHaveLength(0);
});

it("stops before the next Program request and can undo even after the program's reply", async () => {
  const { c, read } = await start();
  const program = vi.spyOn(c, "programMove");
  const first = read().snapshot!;
  await vi.advanceTimersByTimeAsync(11000);
  await read().choose({ type: "end-phase" });
  read().pause();
  await vi.advanceTimersByTimeAsync(4000);
  expect(read().undoAt).toBe(11000);
  expect(program).not.toHaveBeenCalled();
  read().continuePlay();
  await vi.advanceTimersByTimeAsync(8000);
  expect(program).toHaveBeenCalled();
  expect(read().snapshot!.observation.view.turn).toBeGreaterThan(1);
  expect(await c.listSaves()).toHaveLength(1);
  expect(read().log.length).toBeGreaterThan(0);
  read().pause();
  await read().undoAction();
  expect(read().snapshot!.observation).toEqual(first.observation);
  expect(read().snapshot!.game_id).not.toBe(first.game_id);
  expect(read().log).toEqual([]);
  expect(read().clock).toMatchObject({ elapsed: 11000, spent: [11000, 0], seat: 0, steps: [] });
  expect(read().paused).toBe(false);
  expect(read().undoAt).toBeNull();
  await read().choose({ type: "end-phase" });
  expect(read().undoAt).toBe(11000);
});

it("lets an in-flight program response settle once while paused", async () => {
  const { c, read } = await start();
  const base = read().snapshot!;
  const program = vi.spyOn(c, "programMove").mockImplementation(async () => {
    await new Promise(resolve => setTimeout(resolve, 750));
    return { ...base, status: "waiting-for-opponent" };
  });
  await read().choose({ type: "end-phase" });
  await vi.advanceTimersByTimeAsync(500);
  read().pause();
  await vi.advanceTimersByTimeAsync(8000);
  expect(program).toHaveBeenCalledTimes(1);
  expect(read().clock).toMatchObject({ elapsed: 500, spent: [0, 100], since: null });
  expect(read().busy).toBe(false);
});

it("preserves the live seat if the autosave has disappeared", async () => {
  const { c, read } = await start();
  const close = vi.spyOn(c, "closeGame");
  await read().choose({ type: "end-phase" });
  read().pause();
  await vi.advanceTimersByTimeAsync(500);
  await c.deleteSave("save-1");
  await read().undoAction();
  expect(read().error).toMatch(/missing/);
  expect(close).not.toHaveBeenCalled();
  expect(read().recovering).toBe(false);
});

it("keeps a failed restore locked and retries from the same turn", async () => {
  const { c, read } = await start();
  const first = read().snapshot!.observation;
  vi.spyOn(c, "loadHub").mockRejectedValueOnce(new Error("Offline"));
  await read().choose({ type: "end-phase" });
  read().pause();
  await vi.advanceTimersByTimeAsync(500);
  await read().undoAction();
  read().continuePlay();
  expect(read()).toMatchObject({ paused: true, recovering: true, error: "Offline" });
  await read().undoAction();
  expect(read().snapshot!.observation).toEqual(first);
  expect(read().recovering).toBe(false);
});

it("keeps playing when a checkpoint cannot be saved", async () => {
  const { c, read } = await start();
  vi.spyOn(c, "saveGame").mockRejectedValueOnce(new Error("Storage unavailable"));
  await read().choose({ type: "end-phase" });
  expect(read().error).toMatch(/Undo unavailable/);
  expect(read().snapshot!.status).toBe("waiting-for-opponent");
  expect(read().undoAt).toBeNull();
});

it("undoes only the last input and retains the earlier action and its time", async () => {
  const { c, read } = await start();
  const first = read().snapshot!;
  const play = first.observation.view.legal_choices.find(choice => choice.type === "play");
  expect(play).toBeDefined();
  vi.advanceTimersByTime(2300);
  await read().choose(play!);
  const prior = read().snapshot!;
  expect(read().log.at(-1)?.elapsed).toBe(2300);
  vi.advanceTimersByTime(1700);
  await read().choose({ type: "end-phase" });
  expect(read().undoAt).toBe(4000);
  expect(read().clock?.steps).toEqual([2300, 4000]);
  read().pause();
  await vi.advanceTimersByTimeAsync(3000);
  await read().undoAction();
  expect(read().snapshot!.observation).toEqual(prior.observation);
  expect(read().log.map(l => l.elapsed)).toEqual([2300]);
  expect(read().clock).toMatchObject({ elapsed: 4000, steps: [2300] });
  await read().concede();
  const id = read().replayId!;
  expect(replayTimes(id, first.pack_id, 1)).toEqual([2300]);
  expect(replayTimes(id, first.pack_id, 2)).toEqual([]);
  expect(await c.listReplays()).toHaveLength(1);
});

it.each(["friend", "ranked"] as const)("never enables pause or takebacks in %s", async mode => {
  const { read } = await start(mode);
  if (mode === "friend") await read().revealSeat();
  read().pause();
  expect(read()).toMatchObject({ allowUndo: false, paused: false, undoAt: null });
});

it("keeps a review save and its frozen times across a long break", async () => {
  const { c, read } = await start();
  vi.advanceTimersByTime(12000);
  read().pause();
  vi.advanceTimersByTime(3600000);
  expect(await read().save()).toBe(true);
  const id = read().savedAs!;
  await read().leave();
  vi.advanceTimersByTime(900000);
  const again = createGameStore(c, () => 0);
  vi.spyOn(c, "loadGame").mockResolvedValueOnce({ ...await c.loadGame(id), hub });
  expect(await again.getState().resume(id)).toBe(true);
  expect(again.getState()).toMatchObject({ allowUndo: true, paused: false, clock: { elapsed: 12000, spent: [12000, 0] } });
});

it("does not accept a different position from the same turn", async () => {
  const { c, read } = await start();
  const base = read().snapshot!;
  vi.spyOn(c, "loadHub").mockResolvedValueOnce({ ...base, hub, observation: { ...base.observation,
    view: { ...base.observation.view, legal_choices: [] } } });
  await read().choose({ type: "end-phase" });
  read().pause();
  await vi.advanceTimersByTimeAsync(500);
  await read().undoAction();
  expect(read()).toMatchObject({ paused: true, recovering: true, error: "Could not verify the restored position." });
});

it("browses without requests, freezes both clocks, then branches from a chosen decision", async () => {
  const { c, read } = await start();
  const first = read().snapshot!;
  const play = first.observation.view.legal_choices.find(c => c.type === "play")!;
  vi.advanceTimersByTime(1100);
  await read().choose(play);
  const afterPlay = read().snapshot!;
  vi.advanceTimersByTime(1500);
  await read().choose({ type: "end-phase" });
  await vi.advanceTimersByTimeAsync(5000);
  const latest = read().snapshot;
  const restore = vi.spyOn(c, "loadHub");
  const program = vi.spyOn(c, "programMove");
  expect(read().historyLength).toBe(2);
  read().seek(1);
  expect(read().paused).toBe(true);
  expect(read().review).toMatchObject({ snapshot: afterPlay, clock: { elapsed: 2600 }, index: 1 });
  const frozen = read().clock;
  read().seek(0);
  expect(read().review?.snapshot).toBe(first);
  expect(read().review?.logLength).toBe(0);
  await read().choose(play);
  expect(await read().save()).toBe(false);
  read().continuePlay();
  await vi.advanceTimersByTimeAsync(45000);
  read().seek(2);
  expect(read().review?.snapshot).toBe(latest);
  expect(read().clock).toEqual(frozen);
  expect(read().paused).toBe(true);
  expect(program).not.toHaveBeenCalled();
  expect(restore).not.toHaveBeenCalled();
  read().returnLive();
  expect(read()).toMatchObject({ paused: false, review: null, historyLength: 2 });
  expect(read().snapshot).toBe(latest);
  read().seek(1);
  await read().undoAction();
  expect(read().snapshot?.observation).toEqual(afterPlay.observation);
  expect(read().historyLength).toBe(1);
  expect(read().clock).toMatchObject({ elapsed: 2600, steps: [1100] });
  expect(read().review).toBeNull();
  read().seek(2);
  expect(read().paused).toBe(false);
  read().seek(0);
  await read().undoAction();
  expect(read().snapshot?.observation).toEqual(first.observation);
  expect(read().historyLength).toBe(0);
  expect(read().clock?.elapsed).toBe(1100);
});

it("starts reviewing during Program pacing and makes no request until returning to live", async () => {
  const { c, read } = await start();
  const program = vi.spyOn(c, "programMove");
  await read().choose({ type: "end-phase" });
  read().seek(0);
  await vi.advanceTimersByTimeAsync(8000);
  expect(read()).toMatchObject({ busy: false, paused: true, review: { index: 0 } });
  expect(program).not.toHaveBeenCalled();
  read().returnLive();
  await vi.advanceTimersByTimeAsync(5000);
  expect(program).toHaveBeenCalled();
});

it("ignores rejected actions and keeps the earlier timeline available", async () => {
  const { read } = await start();
  await read().choose({ type: "play", card: -1, action: 0 });
  expect(read().error).toBeTruthy();
  expect(read().historyLength).toBe(0);
  read().seek(0);
  expect(read().paused).toBe(false);
});
