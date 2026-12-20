import { FAKE_PACK, FakeClient } from "@tcggym/engine-client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createGameStore } from "./game.ts";
import { createLibraryStore } from "./library.ts";
import { createReplayStore } from "./replay.ts";
import { ANIM_MS, createSettingsStore } from "./settings.ts";

const req = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0 };
const tick = (ms = 5) => new Promise((r) => setTimeout(r, ms));

describe("game store", () => {
  it("clears expiry-only scheduling while preserving a mixed expiry and resolution choice", async () => {
    const c = new FakeClient();
    const base = await c.startGame(req);
    const withOrder = (process: "expire" | "resolve") => ({
      ...base,
      observation: { ...base.observation, view: { ...base.observation.view,
        prompt: { purpose: "end-phase-order", options: [
          { kind: "mode" as const, index: 0, process: "expire" as const },
          { kind: "mode" as const, index: 1, process },
        ] },
        legal_choices: [{ type: "mode" as const, index: 0 }, { type: "mode" as const, index: 1 }],
      } },
    });
    vi.spyOn(c, "choose").mockResolvedValueOnce(withOrder("expire")).mockResolvedValueOnce(withOrder("resolve"));
    const g = createGameStore(c, () => 0);
    await g.getState().start(req);
    await g.getState().choose({ type: "end-phase" });
    await vi.waitFor(() => expect(g.getState().busy).toBe(false));
    expect(c.choose).toHaveBeenCalledTimes(2);
    expect(c.choose).toHaveBeenLastCalledWith(expect.any(Number), { type: "mode", index: 0 });
    expect(g.getState().snapshot?.observation.view.prompt?.options[1]).toMatchObject({ process: "resolve" });
  });

  describe("giving several pool cards to one unit in one action", () => {
    /** A fake game with a pool of cards and one unit: each attach moves the offered pool card onto the unit. */
    async function poolGame(opts: { failOn?: number; lostReply?: number } = {}) {
      const c = new FakeClient();
      const base = await c.startGame(req);
      const make = (pool: number[], rested: number[] = []) => {
        const v = structuredClone(base.observation.view);
        const set = (zone: string, cards: unknown[]) => { const z = v.players[0]!.zones.find((x) => x.name === zone)!; z.cards = cards as never; z.count = cards.length; };
        set("graveyard", pool.map((h) => ({ handle: h, id: "F-001", rested: rested.includes(h), mods: [] })));
        set("field", [{ handle: 104, id: "F-002", rested: false, mods: [] }]);
        v.prompt = null;
        v.legal_choices = [...(pool.length ? [{ type: "attach", action: 0, card: pool[0]!, target: 104 } as const] : []), { type: "end-phase" } as const];
        return { ...base, ...(opts.lostReply && { online: { revision: 3 - pool.length } }), observation: { ...base.observation, view: v } };
      };
      let pool = [105, 106, 107];
      let calls = 0;
      vi.spyOn(c, "choose").mockImplementation(async () => {
        calls++;
        if (opts.failOn === calls) throw new Error("revision is stale");
        pool = pool.slice(1);
        if (opts.lostReply === calls) throw new Error("No receipt");
        return make(pool);
      });
      vi.spyOn(c, "snapshot").mockImplementation(async () => make(pool));
      const g = createGameStore(c, () => 0);
      await g.getState().start(req);
      g.setState({ snapshot: make(pool), pack: { ...g.getState().pack!, attach: { pool: "graveyard", stat: "power", bonus: 1000, max_per_unit: 5 } } });
      return { c, g, first: { type: "attach", action: 0, card: 105, target: 104 } as const };
    }
    const same = { id: "F-001", rested: false };

    it("sends one attach choice per card, in sequence, each from the fresh legal list", async () => {
      const { c, g, first } = await poolGame();
      await g.getState().chooseAttachRun(first, [same, same]);
      await vi.waitFor(() => expect(g.getState().busy).toBe(false));
      expect((c.choose as ReturnType<typeof vi.fn>).mock.calls.map((a) => (a[1] as { card: number }).card)).toEqual([105, 106, 107]);
      expect(g.getState().error).toBeNull();
    });

    it("stops and reports how far it got when a move fails, after reloading the real position", async () => {
      const { c, g, first } = await poolGame({ failOn: 2 });
      await g.getState().chooseAttachRun(first, [same, same]);
      expect(g.getState().busy).toBe(false);
      expect(g.getState().error).toMatch(/revision is stale.*1 of 3 attached/);
      expect(c.snapshot).toHaveBeenCalled();
      expect(c.choose).toHaveBeenCalledTimes(2);
    });

    it("reads the room after losing a second attachment reply without repeating the gesture", async () => {
      const { c, g, first } = await poolGame({ lostReply: 2 });
      await g.getState().chooseAttachRun(first, [same, same]);
      expect(c.choose).toHaveBeenCalledTimes(2);
      expect(c.choose).toHaveBeenLastCalledWith(expect.any(Number), { ...first, card: 106 }, 1);
      expect(c.snapshot).toHaveBeenCalledTimes(1);
      expect(g.getState().snapshot?.online?.revision).toBe(2);
      expect(g.getState().error).toContain("1 of 3 confirmed");
    });

    it("stops early if the wanted card is no longer offered", async () => {
      const { c, g, first } = await poolGame();
      await g.getState().chooseAttachRun(first, [{ id: "F-001", rested: true }]);
      await vi.waitFor(() => expect(g.getState().busy).toBe(false));
      expect(c.choose).toHaveBeenCalledTimes(1);
    });
  });

  it("runs the programs after a human move, one move at a time, until the human is asked again", async () => {
    const c = new FakeClient();
    const g = createGameStore(c, () => 0);
    expect(await g.getState().start(req)).toBe(true);
    await g.getState().choose({ type: "end-phase" });
    await tick(50);
    const s = g.getState();
    expect(s.busy).toBe(false);
    expect(s.snapshot!.status).toBe("your-move");
    expect(s.snapshot!.observation.view.turn).toBe(2);
    expect(s.log.length).toBeGreaterThanOrEqual(2);
    expect(s.log.some((l) => l.seat === 1)).toBe(true);
    expect(s.log[0]!.text).toBe("You end the main phase.");
  });

  it("does not accept a second action while one is running", async () => {
    const c = new FakeClient();
    const g = createGameStore(c, () => 0);
    await g.getState().start(req);
    const p1 = g.getState().choose({ type: "end-phase" });
    const p2 = g.getState().choose({ type: "end-phase" });
    await Promise.all([p1, p2]);
    await tick(50);
    expect(g.getState().snapshot!.observation.view.turn).toBe(2);
    expect(g.getState().error).toBeNull();
  });

  it("stops the program loop when the game is left", async () => {
    const c = new FakeClient();
    const g = createGameStore(c, () => 30);
    await g.getState().start(req);
    await g.getState().choose({ type: "end-phase" });
    await g.getState().leave();
    const before = g.getState().log.length;
    await tick(150);
    expect(g.getState().snapshot).toBeNull();
    expect(g.getState().log).toHaveLength(before);
    expect(g.getState().error).toBeNull();
  });

  it("a rematch keeps decks and seat but draws a new private seed", async () => {
    const c = new FakeClient();
    let n = 100;
    const orig = c.startGame.bind(c);
    c.startGame = (r) => orig({ ...r, seed: r.seed ?? String(n++) });
    const g = createGameStore(c, () => 0);
    await g.getState().start({ ...req, human_seat: 1 });
    await tick(50);
    await g.getState().concede();
    const first = g.getState().snapshot!;
    expect(first.outcome!.seed).toBe("100");
    await g.getState().rematch();
    const second = g.getState().snapshot!;
    expect(second.game_id).not.toBe(first.game_id);
    expect(second.human_seat).toBe(1);
    expect(second.observation.decks).toEqual(["ash", "moss"]);
    expect(second.outcome).toBeNull();
    expect(g.getState().log.every((l) => l.text !== "You concede.")).toBe(true);
  });

  it("reports an engine refusal and stays usable", async () => {
    const c = new FakeClient();
    const g = createGameStore(c, () => 0);
    await g.getState().start(req);
    await g.getState().choose({ type: "select", card: 9999 });
    expect(g.getState().error).toMatch(/legal/);
    expect(g.getState().busy).toBe(false);
    g.getState().clearError();
    await g.getState().choose({ type: "end-phase" });
    expect(g.getState().error).toBeNull();
    expect(await createGameStore(c, () => 0).getState().start({ ...req, decks: ["ash"] })).toBe(false);
  });

  it("refuses to export a replay while the game is running", async () => {
    const c = new FakeClient();
    const g = createGameStore(c, () => 0);
    await g.getState().start(req);
    expect(await g.getState().exportReplay()).toBeNull();
    expect(g.getState().error).toMatch(/over/);
  });
});

describe("library and replay stores", () => {
  it("keeps the selected game when another game finishes refreshing", async () => {
    const library = createLibraryStore(new FakeClient());
    library.getState().select({ ...FAKE_PACK, pack_id: "onepiece-ruleset" });
    const pending = library.getState().refreshIncluded();
    const other = { ...FAKE_PACK, pack_id: "other" };
    library.getState().select(other);
    expect(await pending).toBeNull();
    expect(library.getState().pack).toBe(other);
  });

  it("loads the pack and lists saves", async () => {
    const c = new FakeClient();
    const l = createLibraryStore(c);
    expect((await l.getState().loadIncluded())!.pack_id).toBe("fake-pack");
    expect(await l.getState().loadFolder("/x")).toBeNull();
    expect(l.getState().error).toMatch(/bundled/);
    await l.getState().refresh();
    expect(l.getState().saves).toEqual([]);
  });

  it("opens a replay, steps within bounds and switches seat", async () => {
    const c = new FakeClient();
    const g = createGameStore(c, () => 0);
    await g.getState().start(req);
    await g.getState().choose({ type: "end-phase" });
    await tick(50);
    await g.getState().concede();
    const file = (await g.getState().exportReplay())!;
    const r = createReplayStore(c);
    expect(await r.getState().open({ kind: "saved", id: file })).toBe(true);
    const total = r.getState().info!.total_steps;
    await r.getState().goto(9999);
    expect(r.getState().frame!.step).toBe(total);
    await r.getState().goto(-5);
    expect(r.getState().frame!.step).toBe(0);
    await r.getState().goto(2);
    await r.getState().setSeat(1);
    expect(r.getState().frame!.observation.view.viewer).toBe(1);
    expect(r.getState().frame!.step).toBe(2);
    // A late seek from the previous seat must never show that player's private cards.
    const previous = r.getState().frame!;
    let finish!: () => void;
    vi.spyOn(c, "replayFrame").mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve(previous);
    }));
    const delayed = r.getState().goto(1);
    await r.getState().setSeat(0);
    finish();
    await delayed;
    expect(r.getState().seat).toBe(0);
    expect(r.getState().frame!.observation.view.viewer).toBe(0);
    expect(await r.getState().open({ kind: "saved", id: "nope" })).toBe(false);
    expect(r.getState().error).toMatch(/no replay/);
  });
});

describe("settings store", () => {
  it("falls back to defaults from damaged storage", () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ theme: "purple", programDelayMs: -4, artFolder: 3 }));
    const s = createSettingsStore().getState();
    expect(s.theme).toBe("system");
    expect(s.programDelayMs).toBe(450);
    expect(s.artFolder).toBe("");
    localStorage.setItem("tcggym.settings", "{not json");
    expect(createSettingsStore().getState().theme).toBe("system");
  });
});

it("defaults effect confirmation off on new and upgraded profiles and remembers an explicit choice", () => {
  expect(createSettingsStore().getState().confirmEffectSkip).toBe(false);
  localStorage.setItem("tcggym.settings", JSON.stringify({ showAllMoves: true }));
  const store = createSettingsStore();
  expect(store.getState().confirmEffectSkip).toBe(false);
  store.getState().set({ confirmEffectSkip: true });
  expect(createSettingsStore().getState().confirmEffectSkip).toBe(true);
  store.getState().set({ confirmEffectSkip: false });
  expect(createSettingsStore().getState().confirmEffectSkip).toBe(false);
});

describe("update settings", () => {
  it("moves the previous development default to the public release channel", () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ updateServer: "http://localhost:8767/tcggym/latest.json" }));
    expect(createSettingsStore().getState().updateServer).toBe("https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json");
  });
  it.each([
    "http://mac-mini.local:8767/tcggym/latest.json",
    "https://mac-mini.local/tcggym/latest.json",
    "http://updates.example.org/latest.json",
    "https://192.168.1.20/latest.json",
    "https://10.0.0.5/latest.json",
    "https://172.20.1.1/latest.json",
    "https://127.0.0.1:8767/latest.json",
    "https://localhost/latest.json",
    "not an address",
    "",
  ])("returns a saved test-build or unusable address (%s) to the public release channel", (saved) => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ updateServer: saved }));
    expect(createSettingsStore().getState().updateServer).toBe("https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json");
  });
  it("keeps a deliberate https server on the internet", () => {
    for (const saved of ["https://updates.example.org/x/latest.json", "https://172.32.0.1/latest.json"]) {
      localStorage.setItem("tcggym.settings", JSON.stringify({ updateServer: saved }));
      expect(createSettingsStore().getState().updateServer).toBe(saved);
    }
  });
  it("default to the update server and a quiet start-up check, and keep what the player typed", () => {
    expect(createSettingsStore().getState().updateServer).toBe("https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json");
    expect(createSettingsStore().getState().autoCheckUpdates).toBe(true);
    const a = createSettingsStore();
    a.getState().set({ updateServer: "https://updates.example.org/x.json", autoCheckUpdates: false });
    const b = createSettingsStore().getState();
    expect(b.updateServer).toBe("https://updates.example.org/x.json");
    expect(b.autoCheckUpdates).toBe(false);
    localStorage.setItem("tcggym.settings", JSON.stringify({ updateServer: "  " }));
    expect(createSettingsStore().getState().updateServer).toBe("https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json");
  });
});

describe("board settings", () => {
  it("default to: moves list off, phase strip off, phase in the turn line on, log expanded", () => {
    localStorage.clear();
    const s = createSettingsStore().getState();
    expect([s.showAllMoves, s.showPhaseStrip, s.showPhaseInTurn, s.logExpanded]).toEqual([false, false, true, true]);
  });
  it("persist every toggle and reject junk values", () => {
    localStorage.clear();
    const a = createSettingsStore();
    a.getState().set({ showAllMoves: true, showPhaseStrip: true, showPhaseInTurn: false, logExpanded: false });
    const b = createSettingsStore().getState();
    expect([b.showAllMoves, b.showPhaseStrip, b.showPhaseInTurn, b.logExpanded]).toEqual([true, true, false, false]);
    localStorage.setItem("tcggym.settings", JSON.stringify({ showAllMoves: "yes", showPhaseInTurn: 0, logExpanded: null }));
    const c = createSettingsStore().getState();
    expect([c.showAllMoves, c.showPhaseInTurn, c.logExpanded]).toEqual([false, true, true]);
    localStorage.clear();
  });
});

describe("animation settings", () => {
  const reduce = (on: boolean) => vi.stubGlobal("matchMedia", (q: string) => ({ matches: on && q.includes("reduce"), media: q }));
  afterEach(() => {
    vi.unstubAllGlobals();
    localStorage.clear();
  });
  it("default to on at normal speed (0.8 s)", () => {
    localStorage.clear();
    reduce(false);
    const s = createSettingsStore().getState();
    expect([s.cardAnimations, s.animSpeed, ANIM_MS[s.animSpeed]]).toEqual([true, "normal", 800]);
    expect(ANIM_MS).toEqual({ slow: 1200, normal: 800, fast: 400 });
  });
  it("default to off when the system asks for reduced motion, but an explicit choice wins", () => {
    localStorage.clear();
    reduce(true);
    expect(createSettingsStore().getState().cardAnimations).toBe(false);
    createSettingsStore().getState().set({ cardAnimations: true });
    expect(createSettingsStore().getState().cardAnimations).toBe(true);
  });
  it("persist the speed and reject junk", () => {
    localStorage.clear();
    reduce(false);
    createSettingsStore().getState().set({ animSpeed: "fast", cardAnimations: false });
    const b = createSettingsStore().getState();
    expect([b.animSpeed, b.cardAnimations]).toEqual(["fast", false]);
    localStorage.setItem("tcggym.settings", JSON.stringify({ animSpeed: "warp", cardAnimations: "yes" }));
    const c = createSettingsStore().getState();
    expect([c.animSpeed, c.cardAnimations]).toEqual(["normal", true]);
  });
});

it("reads previous local settings once and writes only current keys", () => {
  const key = "tcggym.settings";
  const previous = JSON.stringify({ training: true, botDelayMs: 720, theme: "light" });
  localStorage.setItem(key, previous);
  const settings = createSettingsStore();
  expect(settings.getState()).toMatchObject({ allowUndo: true, programDelayMs: 720, theme: "light" });
  expect(localStorage.getItem(key)).toBe(previous);
  settings.getState().set({ theme: "dark" });
  const saved = JSON.parse(localStorage.getItem(key)!);
  expect(saved).toMatchObject({ allowUndo: true, programDelayMs: 720, theme: "dark" });
  expect(saved).not.toHaveProperty("training");
  expect(saved).not.toHaveProperty("botDelayMs");
});
