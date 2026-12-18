import { beforeEach, describe, expect, it } from "vitest";
import { WasmClient, type PackFiles, type WasmBackend } from "./wasm.ts";
import type { GameSnapshot } from "./types.ts";

const calls: [string, Record<string, unknown>][] = [];
let replies: Record<string, (a: Record<string, unknown>) => unknown> = {};
const backend: WasmBackend = {
  call(cmd, json) {
    const args = JSON.parse(json) as Record<string, unknown>;
    calls.push([cmd, args]);
    const f = replies[cmd];
    if (!f) throw "no such command in the test";
    return JSON.stringify(f(args));
  },
};
const files: PackFiles = {
  list: async () => [{ name: "op", game: "onepiece" }],
  files: async (name) => [[`${name}/manifest.json`, "{}"]],
};
const snap = (over: Partial<GameSnapshot> = {}) => ({ game_id: 1, pack_id: "p", human_seat: 0, status: "your-move", log: [], outcome: null, ...over }) as unknown as GameSnapshot;
const store = new Map<string, string>();

beforeEach(() => {
  calls.length = 0;
  replies = {};
  store.clear();
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k) },
  });
});

describe("WasmClient", () => {
  it("passes the same command names and argument names the Tauri commands use", async () => {
    replies = { choose: () => snap(), program_move: () => snap(), game_snapshot: () => snap(), replay_frame: () => ({}) };
    const c = new WasmClient(backend, files);
    await c.choose(3, { type: "pass" } as never);
    await c.programMove(4);
    await c.snapshot(5);
    await c.replayFrame(1, 2, 0);
    expect(calls).toEqual([
      ["choose", { gameId: 3, choice: { type: "pass" } }],
      ["program_move", { gameId: 4 }],
      ["game_snapshot", { gameId: 5 }],
      ["replay_frame", { replayId: 1, step: 2, seat: 0 }],
    ]);
  });

  it("loads a private pack from the files the dev server gives, and bundled ones by name", async () => {
    replies = { load_pack_files: () => ({ pack_id: "op-pack" }), load_pack: () => ({ pack_id: "fixture" }) };
    const c = new WasmClient(backend, files);
    expect(await c.listPrivatePacks()).toEqual([{ name: "op", game: "onepiece" }]);
    await c.loadPack({ kind: "private", name: "op" });
    await c.loadPack({ kind: "onepiece" });
    expect(calls).toEqual([
      ["load_pack_files", { files: [["op/manifest.json", "{}"]] }],
      ["load_pack", { source: { kind: "onepiece" } }],
    ]);
    await expect(c.loadPack({ kind: "folder", path: "/x" })).rejects.toThrow(/desktop app/);
  });

  it("gives every game a fresh private seed unless one is asked for, and turns text errors into Errors", async () => {
    replies = { start_game: () => snap() };
    let n = 0;
    const c = new WasmClient(backend, files, () => String(++n));
    await c.startGame({ pack_id: "p", decks: ["a", "b"], human_seat: 0 });
    await c.startGame({ pack_id: "p", decks: ["a", "b"], human_seat: 0, seed: "42" });
    expect(calls.map(([, a]) => (a.request as { seed: string }).seed)).toEqual(["1", "42"]);
    replies = {};
    const err = await c.programMove(1).then(() => null, (e: unknown) => e);
    expect(err).toBeInstanceOf(Error);
    expect((err as Error).message).toBe("no such command in the test");
  });

  it("keeps saves in the browser, reloads the pack for them, and drops them when the game ends", async () => {
    const blob = '{"app_save_format":4,"state":{"seed":777,"decks":["a","b"]}}';
    replies = {
      load_pack_files: () => ({ pack_id: "op-pack" }),
      save_game_json: () => ({ blob, info: { id: "", pack_id: "op-pack", decks: ["a", "b"], human_seat: 0, turn: 2, modified: null } }),
      pack_info: () => {
        throw "not loaded";
      },
      load_game_json: () => snap({ game_id: 9 }),
      choose: () => snap({ outcome: { winner: 0, reason: { kind: "damage-out" }, turn: 5, seed: "777", decks: ["a", "b"] } as never }),
    };
    const c = new WasmClient(backend, files);
    await c.loadPack({ kind: "private", name: "op" });
    const s1 = await c.saveGame(1);
    const s2 = await c.saveGame(1);
    expect([s1.id, s2.id]).toEqual(["save-1", "save-2"]);
    expect((await c.listSaves()).map((s) => s.id).sort()).toEqual(["save-1", "save-2"]);
    calls.length = 0;
    await c.loadGame("save-1");
    expect(calls.map(([k]) => k)).toEqual(["pack_info", "load_pack_files", "load_game_json"]);
    await c.deleteSave("save-2");
    await expect(c.deleteSave("save-2")).rejects.toThrow(/no save/);
    // The game ends: its remaining save goes, as in the app.
    await c.choose(9, { type: "pass" } as never);
    expect(await c.listSaves()).toEqual([]);
  });

  it("refuses a replay while a save of that game exists", async () => {
    const blob = '{"state":{"seed":5,"decks":["a","b"]}}';
    const replay = '{\n  "seed": 5\n}';
    replies = {
      save_game_json: () => ({ blob, info: { id: "", pack_id: "p", decks: ["a", "b"], human_seat: 0, turn: 1, modified: null } }),
      replay_json: () => ({ blob: replay, listing: { id: "", pack_id: "p", decks: ["a", "b"], steps: 3, modified: null } }),
    };
    const c = new WasmClient(backend, files);
    await c.saveGame(1);
    await expect(c.exportReplay(1)).rejects.toThrow(/resumable save/);
    await c.deleteSave("save-1");
    expect(await c.exportReplay(1)).toBe("replay-1");
    expect((await c.listReplays()).map((r) => r.id)).toEqual(["replay-1"]);
  });
});
