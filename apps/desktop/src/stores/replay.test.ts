import { FAKE_PACK, FakeClient, type GameSnapshot, type ReplayFrame, type ReplayInfo } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { createReplayStore } from "./replay.ts";

async function fixture() {
  const client = new FakeClient();
  const start = await client.startGame({
    pack_id: FAKE_PACK.pack_id, human_seat: 1, decks: FAKE_PACK.decks.slice(0, 2).map(d => d.id),
  });
  const outcome = { winner: 1, turn: 1, decks: [], reason: { kind: "conceded" as const } };
  const snapshot: GameSnapshot = { ...start, game_id: 2 ** 32, status: "over", human_seat: 1, outcome,
    online: { revision: 2, programs: [{ program_name: "club", level: "test" }, null] } };
  const info: ReplayInfo = {
    replay_id: 0, onlineSeat: 1, fullRoom: true, pack_id: FAKE_PACK.pack_id, total_steps: 1,
    players: 2, decks: [], outcome,
  };
  const zones = {
    hand: ["in-hand"], life: ["life-top", "life-bottom"],
    deck: ["next-draw", "last-draw"], deck_list: ["original-copy"],
  };
  const frame = vi.spyOn(client, "replayFrame").mockImplementation(async (id, step, seat): Promise<ReplayFrame> => ({
    replay_id: id, total_steps: 1, step, observation: {
      ...start.observation, view: { ...start.observation.view, viewer: seat },
    },
    log: [], ...(step === 1 && id === 0 && { final_zones: [zones, zones] }),
  }));
  return { client, info, frame, snapshot, zones };
}

it("downloads a finished room once and keeps its original seat when disclosing the other side", async () => {
  const { client, info, frame, snapshot, zones } = await fixture();
  const downloaded: ReplayInfo["downloaded"] = {
    manifest: { protocol: 2, pack: FAKE_PACK.pack_id, pack_version: FAKE_PACK.pack_version,
      catalog: "test", engine: "test", ruleset: FAKE_PACK.ruleset_id, rules_version: FAKE_PACK.ruleset_version,
      format: null },
    finished_at: "2026-12-20T00:00:00Z", timer: { preset: "off" }, board: FAKE_PACK,
  };
  const openFinishedReplay = vi.fn(async () => ({ ...info, downloaded }));
  const store = createReplayStore(Object.assign(client, { openFinishedReplay }));
  expect(await store.getState().openRoom(snapshot, FAKE_PACK)).toBe(true);
  expect(openFinishedReplay).toHaveBeenCalledExactlyOnceWith(snapshot.game_id);
  await store.getState().goto(1);
  expect(frame.mock.calls).toEqual([[0, 0, 1], [0, 1, 1]]);
  await store.getState().setRevealed(true);
  expect(frame).toHaveBeenLastCalledWith(0, 1, 0);
  expect(store.getState().seat).toBe(1);
  expect(store.getState().frame?.final_zones?.[0]).toEqual(zones);
  await store.getState().setRevealed(false);
  expect(store.getState().otherFrame).toBeNull();
});

it("does not fetch while live and falls back to the original seat after a denied download", async () => {
  const { client, frame, snapshot } = await fixture();
  const openFinishedReplay = vi.fn(async () => { throw new Error("Denied"); });
  const openRoomRecord = vi.fn();
  const store = createReplayStore(Object.assign(client, { openFinishedReplay, openRoomRecord }));
  expect(await store.getState().openRoom({ ...snapshot, status: "your-move" }, FAKE_PACK)).toBe(false);
  expect(openFinishedReplay).not.toHaveBeenCalled();
  expect(await store.getState().openRoom(snapshot, FAKE_PACK)).toBe(true);
  await store.getState().setRevealed(true);
  await store.getState().setSeat(0);
  expect(openRoomRecord).not.toHaveBeenCalled();
  expect(frame.mock.calls).toEqual([[snapshot.game_id, 0, 1]]);
  expect(store.getState().revealed).toBe(false);
});

it("discards a late download when the signed-in account changes", async () => {
  const { client, info, frame, snapshot } = await fixture();
  let finish!: (value: ReplayInfo) => void;
  const openFinishedReplay = vi.fn(() => new Promise<ReplayInfo>(resolve => { finish = resolve; }));
  const store = createReplayStore(Object.assign(client, { openFinishedReplay }));
  const close = vi.spyOn(client, "closeReplay");
  const opening = store.getState().openRoom(snapshot, FAKE_PACK);
  await vi.waitFor(() => expect(openFinishedReplay).toHaveBeenCalledOnce());
  store.getState().accountChanged();
  finish(info);
  expect(await opening).toBe(false);
  expect(frame).not.toHaveBeenCalled();
  expect(close).toHaveBeenCalledWith(0);
  expect(store.getState().info).toBeNull();
});
