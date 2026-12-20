import { FakeClient } from "@tcggym/engine-client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { clockAt, clockText, defaultTimer, readTimer, roundSetup, roundSettings, restoreClock, urgency } from "../lib/matchTimer.ts";
import { createGameStore } from "./game.ts";

const req = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0 };
beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); localStorage.clear(); });

it("charges a response on the other player's turn and excludes program pacing", async () => {
  const c = new FakeClient();
  const base = await c.startGame(req);
  const reply = { ...base, observation: { ...base.observation,
    view: { ...base.observation.view, active: 1, decision_maker: 0 } } };
  vi.spyOn(c, "startGame").mockResolvedValue(reply);
  vi.spyOn(c, "choose").mockResolvedValueOnce({ ...base, status: "waiting-for-opponent",
    observation: { ...base.observation, view: { ...base.observation.view, active: 0, decision_maker: 1 } } });
  vi.spyOn(c, "programMove").mockImplementation(async () => {
    await new Promise(resolve => setTimeout(resolve, 1770));
    return reply;
  });
  const g = createGameStore(c, () => 450);
  await g.getState().start(req);
  await vi.advanceTimersByTimeAsync(2000);
  await g.getState().choose({ type: "end-phase" });
  expect(g.getState().clock?.seat).toBeNull();
  await vi.advanceTimersByTimeAsync(450);
  expect(g.getState().clock?.seat).toBe(1);
  await vi.advanceTimersByTimeAsync(1770);
  expect(g.getState().clock).toMatchObject({ seat: 0, elapsed: 4220, spent: [2000, 1770] });
  await g.getState().concede();
  await vi.advanceTimersByTimeAsync(9000);
  expect(clockAt(g.getState().clock!, performance.now())).toMatchObject({ elapsed: 4220, spent: [2000, 1770] });
});

it("pauses both seats and the round while passing the laptop", async () => {
  const g = createGameStore(new FakeClient(), () => 0);
  await g.getState().startHub({ ...req, hub: { match_id: "test", mode: "friend", level: "regular", custom_decks: [] } });
  await vi.advanceTimersByTimeAsync(3000);
  await g.getState().revealSeat();
  await vi.advanceTimersByTimeAsync(4500);
  await g.getState().choose({ type: "end-phase" });
  expect(g.getState().handover?.handover).toBe(1);
  await vi.advanceTimersByTimeAsync(3900);
  await g.getState().revealSeat();
  expect(g.getState().clock).toMatchObject({ elapsed: 4500, spent: [4500, 0], seat: 1 });
});

it("restores the saved clock and limits, then resets on rematch", async () => {
  const c = new FakeClient();
  const g = createGameStore(c, () => 0, undefined, undefined, () => ({ ...defaultTimer, mode: "chess", playerMinutes: 1 }));
  await g.getState().start(req);
  await vi.advanceTimersByTimeAsync(61123);
  expect(g.getState().snapshot?.status).toBe("your-move");
  await g.getState().save();
  const id = g.getState().savedAs!;
  await g.getState().leave();
  await vi.advanceTimersByTimeAsync(999999);
  const again = createGameStore(c, () => 0);
  expect(await again.getState().resume(id)).toBe(true);
  expect(again.getState().clock).toMatchObject({ elapsed: 61123, spent: [61123, 0], settings: { mode: "chess", playerMinutes: 1 } });
  await again.getState().concede();
  expect(await again.getState().rematch()).toBe(true);
  expect(again.getState().clock).toMatchObject({ elapsed: 0, spent: [0, 0], settings: defaultTimer });
});

it("handles malformed and missing saved data", () => {
  expect(readTimer({ roundMinutes: 0, playerMinutes: 181 })).toEqual(defaultTimer);
  localStorage.setItem("tcggym.timer.save.x", '{"pack":"p","elapsed":1,"spent":[0,2]}');
  for (const id of ["x", "absent"]) expect(restoreClock(id, "p", defaultTimer).elapsed).toBe(0);
});

it("rounds countdowns up and stops displaying negative time", () => {
  expect(clockText(999)).toBe("00:00");
  expect(clockText(1, true)).toBe("00:01");
  expect(clockText(-1001, true)).toBe("00:00");
  expect([300001,300000,60001,60000,1,0].map(urgency)).toEqual([undefined,"warning","warning","critical","critical","expired"]);
});

it("shares Store time through handovers and only charges a seat when it can act", async () => {
  const c = new FakeClient();
  const pack = await c.packInfo(req.pack_id);
  vi.spyOn(c, "packInfo").mockResolvedValue({ ...pack, life_tiebreaks: true, game: "onepiece" });
  const g = createGameStore(c, () => 0);
  await g.getState().startHub({ ...req, hub: { match_id: "store", mode: "friend", level: "regular", custom_decks: [] } },
    roundSettings(roundSetup(true))!);
  await vi.advanceTimersByTimeAsync(3000);
  await g.getState().revealSeat();
  await vi.advanceTimersByTimeAsync(4500);
  await g.getState().choose({ type: "end-phase" });
  expect(g.getState().handover?.handover).toBe(1);
  await vi.advanceTimersByTimeAsync(3900);
  await g.getState().revealSeat();
  expect(g.getState().clock).toMatchObject({ elapsed: 11400, spent: [4500, 0], seat: 1 });
  await vi.advanceTimersByTimeAsync(35 * 60000 - 11400);
  expect(g.getState().clock?.round?.zero).toBe(g.getState().snapshot?.observation.view.turn);
  expect(g.getState().roundResult).toBeNull();
  await vi.advanceTimersByTimeAsync(5 * 60000);
  expect(g.getState().roundResult?.cutoff).toBe("Five minutes elapsed");
});
