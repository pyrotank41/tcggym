import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { FakeClient, type GameSnapshot, type HubUpdate, type PackInfo, type SaveInfo, type View } from "@tcggym/engine-client";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { defaultTimer, freshClock, saveClock } from "../lib/matchTimer.ts";
import { interrupted, recoverySlot } from "../lib/recovery.ts";
import fixture from "../test/fixtures/engine-play.json";
import { createGameStore } from "./game.ts";
import { renderApp } from "../test/helpers.tsx";

const { pack, attack } = fixture as unknown as { pack: PackInfo; attack: View };
const key = "tcggym.interrupted.v1";

beforeAll(() => {
  Object.defineProperties(HTMLDialogElement.prototype, {
    showModal: { configurable: true, value(this: HTMLDialogElement) { this.open = true; } },
    close: { configurable: true, value(this: HTMLDialogElement) { this.open = false; } },
  });
});
afterAll(() => {
  Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
  Reflect.deleteProperty(HTMLDialogElement.prototype, "close");
});

async function table(friend = false) {
  const c = new FakeClient();
  const base = await c.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0 });
  const info: SaveInfo = { id: "auto-hub-test", pack_id: pack.pack_id,
    decks: [], turn: attack.turn, human_seat: attack.viewer, modified: null };
  const snap: GameSnapshot = { ...base, game_id: 2, pack_id: pack.pack_id,
    hub: { match_id: "test", mode: "program", level: "regular" },
    status: "your-move", human_seat: attack.viewer, observation: { ...base.observation, view: attack, pending: [] } };
  const update: HubUpdate = friend ? { game_id: 42, pack_id: pack.pack_id, handover: 1 } : snap;
  const client = Object.assign(c, {
    packInfo: vi.fn(async () => pack), listSaves: vi.fn(async () => [info]),
    loadHub: vi.fn(async (_id: string) => update), saveRecovery: vi.fn(async (_id: number) => info),
    closeGame: vi.fn(async () => {}), deleteSave: vi.fn(async (_id: string) => {}),
  });
  return { client, info, update };
}

it("retries a failed load and waits for Resume with the previous clocks and undo setting", async () => {
  const { client, info } = await table();
  localStorage.setItem(key, info.id);
  saveClock(info.id, pack.pack_id, { ...freshClock({ ...defaultTimer, mode: "tournament" }),
    elapsed: 12340, spent: [8000, 4000], steps: [500, 9000] }, true);
  client.loadHub.mockRejectedValueOnce(new Error("Offline"));
  const { services } = renderApp({ client });
  await screen.findByRole("button", { name: "Retry" });
  expect(interrupted()).toBe(info.id);
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByRole("dialog", { name: "Match recovered" }, { timeout: 10_000 }); // the first test also loads the game screen
  expect(client.loadHub).toHaveBeenCalledTimes(2);
  expect(client.loadHub).toHaveBeenCalledWith(info.id);
  const state = services.game.getState;
  expect(state()).toMatchObject({ paused: true, allowUndo: true, historyLength: 0,
    clock: { elapsed: 12340, spent: [8000, 4000], since: null, steps: [500, 9000] } });
  fireEvent.click(screen.getByRole("button", { name: "Resume match" }));
  await waitFor(() => expect(state().paused).toBe(false));
  await act(async () => state().leave());
  expect(interrupted()).toBeNull();
});

it("keeps a shared laptop behind the seat handover screen", async () => {
  const { client, info } = await table(true);
  localStorage.setItem(key, info.id);
  const { services } = renderApp({ client });
  await screen.findByRole("button", { name: "Player 2 is ready" });
  expect(services.game.getState().snapshot).toBeNull();
  await act(async () => services.game.getState().leave());
  expect(interrupted()).toBeNull();
  // Leaving keeps the stored position: it is how the player gets back into this game.
  expect(client.deleteSave).not.toHaveBeenCalled();
});

it("lets the player go home offline without deleting the save or retrying again", async () => {
  const { client, info } = await table();
  localStorage.setItem(key, info.id);
  client.loadHub.mockRejectedValue(new Error("Offline"));
  const { router } = renderApp({ client });
  fireEvent.click(await screen.findByRole("button", { name: "Go to Home" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Retry" })).toBeNull());
  expect(interrupted()).toBeNull();
  expect(router.state.location.pathname).toBe("/");
  expect(client.loadHub).toHaveBeenCalledTimes(1);
  expect(client.deleteSave).not.toHaveBeenCalled();
});

it("never picks another save if the interrupted game already ended", async () => {
  const { client } = await table();
  localStorage.setItem(key, "auto-hub-gone");
  renderApp({ client });
  await waitFor(() => expect(interrupted()).toBeNull());
  expect(client.loadHub).not.toHaveBeenCalled();
});

it("arms only after a successful save, ignores late completions and stores no board in web storage", async () => {
  const { client, update, info } = await table();
  const warn = vi.fn();
  const slot = recoverySlot(client, () => ({ snapshot: update, clock: freshClock(defaultTimer), allowUndo: false }), warn);
  client.saveRecovery.mockRejectedValueOnce(new Error("Disk full"));
  await slot.persist(update);
  expect(warn).toHaveBeenCalledOnce();
  expect(interrupted()).toBeNull();
  const late = slot.persist(update);
  slot.stop();
  await late;
  expect(interrupted()).toBeNull();
  await slot.persist(update);
  await slot.persist(update);
  expect(client.saveRecovery).toHaveBeenCalledTimes(3);
  expect(interrupted()).toBe(info.id);
  expect(JSON.stringify(localStorage)).not.toMatch(/observation|legal_choices|human_seat|sha256/);
  slot.stop();
});

it("saves successive decisions, keeps the automatic save on leave and disarms on completion", async () => {
  const hub = { match_id: "round", mode: "program" as const, level: "regular" as const, custom_decks: [] };
  const req = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, hub };
  class Local extends FakeClient {
    override async packInfo(id: string) {
      return { ...await super.packInfo(id), life_tiebreaks: true, game: "onepiece" };
    }
    saveRecovery = vi.fn(async (id: number) => {
      const snap = await this.snapshot(id);
      return { id: "auto-hub-round", pack_id: req.pack_id, human_seat: 0, decks: req.decks,
        turn: snap.observation.view.turn, modified: null };
    });
  }
  const c = new Local();
  const deleted = vi.spyOn(c, "deleteSave");
  const state = createGameStore(c, () => 0).getState;
  await state().startHub(req);
  await waitFor(() => expect(state().busy).toBe(false));
  expect(interrupted()).toBe("auto-hub-round");
  await state().choose({ type: "end-phase" });
  await waitFor(() => expect(state().busy).toBe(false));
  expect(c.saveRecovery.mock.calls.length).toBeGreaterThan(1);
  expect(await state().save()).toBe(true);
  await state().leave();
  expect(interrupted()).toBeNull();
  expect(deleted).not.toHaveBeenCalled();
  expect(await c.listSaves()).toHaveLength(1);
  await state().startHub(req);
  await waitFor(() => expect(state().busy).toBe(false));
  expect(interrupted()).toBe("auto-hub-round");
  await state().concede();
  expect(interrupted()).toBeNull();
});

describe("leaving a table", () => {
  const hub = { match_id: "round", mode: "program" as const, level: "regular" as const, custom_decks: [] };
  const req = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, hub };
  const stored = (c: FakeClient) => ({ id: "auto-hub-round", pack_id: req.pack_id, human_seat: 0, decks: req.decks, turn: 1, modified: null as number | null, c });
  class Local extends FakeClient {
    constructor(private readonly kind: string) { super(); }
    override async packInfo(id: string) { return { ...await super.packInfo(id), game: this.kind }; }
    saveRecovery = vi.fn(async (_id: number) => { const { c: _c, ...info } = stored(this); return info; });
  }

  it("stores every game after each action and leaves without asking or discarding", async () => {
    const c = new Local("gin-rummy");
    const deleted = vi.spyOn(c, "deleteSave");
    const state = createGameStore(c, () => 0).getState;
    await state().startHub(req);
    await waitFor(() => expect(state().busy).toBe(false));
    const first = c.saveRecovery.mock.calls.length;
    expect(first).toBeGreaterThan(0);
    expect(state().autosave).toBe("saved");
    await state().choose({ type: "end-phase" });
    await waitFor(() => expect(state().busy).toBe(false));
    expect(c.saveRecovery.mock.calls.length).toBeGreaterThan(first);
    expect(await state().tryLeave()).toBe("left");
    expect(state().confirmLeave).toBe(false);
    expect(deleted).not.toHaveBeenCalled();
    expect(interrupted()).toBeNull();
  });

  it("asks only when the latest position could not be stored, and then retires the stale save", async () => {
    const c = new Local("gin-rummy");
    const deleted = vi.spyOn(c, "deleteSave");
    const state = createGameStore(c, () => 0).getState;
    await state().startHub(req);
    await waitFor(() => expect(state().busy).toBe(false));
    c.saveRecovery.mockRejectedValue(new Error("Disk full"));
    await state().choose({ type: "end-phase" });
    await waitFor(() => expect(state().busy).toBe(false));
    expect(state().autosave).toBe("failed");
    expect(await state().tryLeave()).toBe("asked");
    expect(state().confirmLeave).toBe(true);
    expect(state().snapshot).not.toBeNull();
    state().dismissLeave();
    expect(state().confirmLeave).toBe(false);
    // Once the disk works again, leaving needs no question.
    c.saveRecovery.mockImplementation(async () => { const { c: _c, ...info } = stored(c); return info; });
    expect(await state().tryLeave()).toBe("left");
    expect(deleted).not.toHaveBeenCalled();
  });

  it("asks on a host that cannot store the game, and not after a manual save of this position", async () => {
    const c = new FakeClient();
    const state = createGameStore(c, () => 0).getState;
    await state().startHub(req);
    await waitFor(() => expect(state().busy).toBe(false));
    expect(state().autosave).toBe("unavailable");
    expect(await state().tryLeave()).toBe("asked");
    expect(await state().save()).toBe(true);
    expect(state().autosave).toBe("saved");
    expect(await state().tryLeave()).toBe("left");
  });

  it("leaving after a failed update removes the older automatic save so a resume cannot go back", async () => {
    const c = new Local("gin-rummy");
    const deleted = vi.spyOn(c, "deleteSave");
    const state = createGameStore(c, () => 0).getState;
    await state().startHub(req);
    await waitFor(() => expect(state().busy).toBe(false));
    c.saveRecovery.mockRejectedValue(new Error("Disk full"));
    await state().choose({ type: "end-phase" });
    await waitFor(() => expect(state().busy).toBe(false));
    await state().leave();
    expect(deleted).toHaveBeenCalledExactlyOnceWith("auto-hub-round");
    expect(interrupted()).toBeNull();
  });
});

it("leaves a hidden private autosave on disk instead of opening it at launch", async () => {
  const { client, info } = await table();
  info.pack_id = "my-private-game";
  client.listPrivatePacks = async () => [{ name: "folder", game: "custom", pack_id: info.pack_id }];
  localStorage.setItem(key, info.id);
  const { services } = renderApp({ client });
  await screen.findByRole("button", { name: "Saved games" });
  expect(client.loadHub).not.toHaveBeenCalled();
  expect(client.deleteSave).not.toHaveBeenCalled();
  expect(interrupted()).toBe(info.id);
  act(() => services.settings.getState().set({ advanced: true }));
  await screen.findByRole("button", { name: "Saved games · 1" });
});
