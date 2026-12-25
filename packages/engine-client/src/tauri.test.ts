import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: unknown[][] = [];
let reply: () => Promise<unknown> = async () => null;
// A plain function (not vi.fn) so a text rejection is not tracked as an unhandled error.
const invoke = Object.assign((...a: unknown[]) => (calls.push(a), reply()), {
  mockResolvedValue: (v: unknown) => void (reply = async () => v),
  mockRejectedText: (t: string) => void (reply = () => Promise.reject(t)),
  mockReset: () => void ((calls.length = 0), (reply = async () => null)),
  lastCall: () => calls[calls.length - 1],
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import { TauriClient } from "./tauri.ts";

describe("TauriClient", () => {
  beforeEach(() => invoke.mockReset());

  it("calls the Rust commands with the argument names they declare", async () => {
    invoke.mockResolvedValue(null);
    const c = new TauriClient();
    await c.choose(3, { type: "pass" });
    expect(invoke.lastCall()).toEqual(["choose", { gameId: 3, choice: { type: "pass" } }]);
    await c.startGame({ pack_id: "p", decks: ["a", "b"], human_seat: 0 });
    expect(invoke.lastCall()).toEqual(["start_game", { request: { pack_id: "p", decks: ["a", "b"], human_seat: 0 } }]);
    await c.loadPack({ kind: "onepiece" });
    expect(invoke.lastCall()).toEqual(["load_pack", { source: { kind: "onepiece" } }]);
    await c.exportReplay(2);
    expect(invoke.lastCall()).toEqual(["export_replay", { gameId: 2, dest: null }]);
    await c.replayFrame(1, 4, 1);
    expect(invoke.lastCall()).toEqual(["replay_frame", { replayId: 1, step: 4, seat: 1 }]);
    await c.cardArt("p", "/art", "X-1");
    expect(invoke.lastCall()).toEqual(["card_art", { packId: "p", folder: "/art", cardId: "X-1" }]);
    await c.programMove(9);
    expect(invoke.lastCall()).toEqual(["program_move", { gameId: 9 }]);
  });

  it("keeps practice bookmarks with the local referee", async () => {
    const c = new TauriClient();
    const key = "f".repeat(32);
    for (const type of ["checkpoint", "rewind"] as const) {
      await c[type](10, key);
      expect(invoke.lastCall()).toEqual([type, { gameId: 10, key }]);
    }
  });

  it("asks native code to reconnect without a player or a seat credential", async () => {
    await new TauriClient().restoreRoom();
    expect(invoke.lastCall()).toEqual(["online_room", { action: { type: "restore" } }]);
  });

  it("sends displayed room revisions without a viewer, seed or seat token", async () => {
    const c = new TauriClient();
    const id = 0x100000000;
    const selection = { version: "0.1.0", format: "cr-1.2.1" };
    await c.enterRoom("127.0.0.1:8787", "onepiece-ruleset", "test-red", undefined, false, selection);
    await c.enterRoom("127.0.0.1:8787", "onepiece-ruleset", "test-red", undefined, true);
    await c.roomPosition(id);
    await c.choose(id, { type: "pass" }, 7);
    await c.concede(id, 8);
    await c.replayFrame(id, 3, 1);
    await c.closeGame(id);
    expect(calls).toEqual([
      { type: "enter", address: "127.0.0.1:8787", pack: "onepiece-ruleset", deck: "test-red", code: null, selection, has_program_seat: false },
      { type: "enter", address: "127.0.0.1:8787", pack: "onepiece-ruleset", deck: "test-red", code: null, has_program_seat: true },
      { type: "read", id }, { type: "choose", id, revision: 7, choice: { type: "pass" } },
      { type: "concede", id, revision: 8 }, { type: "frame", id, step: 3 }, { type: "close", id },
    ].map(action => ["online_room", { action }]));
  });

  it("keeps a named ready choice and post-game frames separate from live play", async () => {
    const c = new TauriClient();
    const id = 0x100000000;
    await c.readyRoom(id, 3);
    await c.readyRoom(id, 3, "sample-4");
    await c.openRoomRecord(id);
    await c.roomRecordFrame(id, 7, 1);
    expect(calls).toEqual([
      { type: "ready", id, generation: 3 },
      { type: "choose_program", id, generation: 3, program: "sample-4" },
      { type: "open_record", id },
      { type: "record_frame", id, step: 7, seat: 1 },
    ].map(action => ["online_room", { action }]));
  });

  it("sends chat without passing a seat, account details or move revision", async () => {
    const id = 0x100000000;
    await new TauriClient().sendRoomMessage(id, 41, "Hello", "River");
    expect(invoke.lastCall()).toEqual(["online_room", {
      action: { type: "message", id, message_id: 41, text: "Hello", name: "River" },
    }]);
  });

  it("turns a text rejection into an Error", async () => {
    invoke.mockRejectedText("it is not your move");
    const err = await new TauriClient().programMove(1).then(() => null, (e: unknown) => e);
    expect(err).toBeInstanceOf(Error);
    expect((err as Error).message).toBe("it is not your move");
  });
});

it("scopes history to a pack and routes replay actions to the recorded channel", async () => {
  invoke.mockReset();
  const c = new TauriClient();
  await c.opponents("p");
  expect(invoke.lastCall()).toEqual(["head_to_head", { pack: "p", opponent: null, before: null }]);
  await c.headToHead("p","player","session");
  expect(invoke.lastCall()).toEqual(["head_to_head", { pack: "p", opponent: "player", before: "session" }]);
  await c.watchHistory("code",true);
  expect(invoke.lastCall()).toEqual(["online_room", { action: { type: "download", code: "code", beta: true, dest: null } }]);
  await c.openFinishedReplay(2 ** 32);
  expect(invoke.lastCall()).toEqual(["online_room", { action: { type: "open_finished", id: 2 ** 32 } }]);
  await c.finishedReplayCards(2 ** 32);
  expect(invoke.lastCall()).toEqual(["online_room", { action: { type: "open_finished", id: 2 ** 32, final_only: true } }]);
  await c.downloadReplay("code","path",false);
  expect(invoke.lastCall()).toEqual(["online_room", { action: { type: "download", code: "code", beta: false, dest: "path" } }]);
});

it("only retries delivery of a recorded leave on a timer and network return", async () => {
  invoke.mockReset();
  const events = new EventTarget();
  vi.stubGlobal("window", events);
  vi.useFakeTimers();
  try {
    reply = async () => {
      if (calls.length === 2 || calls.length === 3) throw new Error("Offline");
    };
    await new TauriClient().abandonRoom(0x100000000, 5);
    await vi.advanceTimersByTimeAsync(4000);
    events.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(8000);
    expect(calls).toEqual([
      ["online_room", { action: { type: "abandon", id: 0x100000000, revision: 5 } }],
      ...Array(3).fill(["online_room", { action: { type: "flush_leave" } }]),
    ]);
  } finally {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  }
});

it("shares one retry across startup and another leave, then stops when empty", async () => {
  invoke.mockReset();
  const events = new EventTarget();
  vi.stubGlobal("window", events);
  vi.useFakeTimers();
  try {
    let attempts = 0;
    reply = async () => {
      if ((calls.at(-1)?.[1] as { action: { type: string } }).action.type === "flush_leave" && ++attempts < 3) throw Error("Offline");
    };
    const client = new TauriClient();
    client.flushLeaves();
    await vi.advanceTimersByTimeAsync(0);
    await client.leaveLobby(0x100000000);
    await vi.advanceTimersByTimeAsync(12000);
    events.dispatchEvent(new Event("online"));
    expect(attempts).toBe(3);
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  }
});
