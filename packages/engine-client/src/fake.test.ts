import { describe, expect, it } from "vitest";
import { FakeClient } from "./fake.ts";
import type { GameSnapshot } from "./types.ts";

const req = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0 };

async function playOut(c: FakeClient, first: GameSnapshot, each?: (s: GameSnapshot) => void) {
  let s = first;
  let n = 0;
  each?.(s);
  while (s.status !== "over") {
    if (s.status === "waiting-for-opponent") s = await c.programMove(s.game_id);
    else {
      const l = s.observation.view.legal_choices;
      s = await c.choose(s.game_id, l[(n++ * 5) % l.length]!);
    }
    each?.(s);
    if (n > 5000) throw new Error("no end");
  }
  return s;
}

describe("FakeClient follows the engine-client contract", () => {
  it("only accepts legal choices, in the human's turn", async () => {
    const c = new FakeClient();
    const s = await c.startGame(req);
    expect(s.status).toBe("your-move");
    await expect(c.programMove(s.game_id)).rejects.toThrow();
    await expect(c.choose(s.game_id, { type: "select", card: 9999 })).rejects.toThrow(/legal/);
    const s2 = await c.choose(s.game_id, { type: "end-phase" });
    expect(s2.status).toBe("waiting-for-opponent");
    await expect(c.choose(s.game_id, { type: "end-phase" })).rejects.toThrow(/not your move/);
  });

  it("keeps the seed private until the game ends", async () => {
    const c = new FakeClient();
    c.defaultSeed = 987654321;
    const first = await c.startGame(req);
    let during = 0;
    const end = await playOut(c, first, (s) => {
      if (s.status !== "over") {
        during++;
        expect(s.outcome).toBeNull();
      }
    });
    expect(during).toBeGreaterThan(3);
    expect(end.outcome?.seed).toBe("987654321");
    expect(c.handedOut.slice(0, -1).some((t) => t.includes("987654321"))).toBe(false);
  });

  it("never hands out an opponent's hidden card", async () => {
    for (const seed of [1, 2, 3, 4, 5]) {
      const c = new FakeClient();
      const first = await c.startGame({ ...req, seed: String(seed) });
      const id = first.game_id;
      let checked = 0;
      await playOut(c, first, (s) => {
        const known = new Set<string>();
        for (const p of s.observation.view.players) for (const z of p.zones) for (const cd of z.cards ?? []) known.add(cd.id);
        const secret = c.secrets(id);
        const json = JSON.stringify(s);
        for (const cid of [...secret.hand, ...secret.deck]) {
          checked++;
          if (!known.has(cid)) expect(json).not.toContain(`"${cid}"`);
        }
        const opp = s.observation.view.players[1]!;
        expect(opp.zones.find((z) => z.name === "hand")!.cards).toBeNull();
        expect(opp.zones.find((z) => z.name === "deck")!.cards).toBeNull();
        if (s.status !== "over") expect(json).not.toContain('"seed"');
      });
      expect(checked).toBeGreaterThan(100);
    }
  });

  it("saves, resumes, concedes and exports replays like the native backend", async () => {
    const c = new FakeClient();
    const s = await c.startGame(req);
    await expect(c.exportReplay(s.game_id)).rejects.toThrow(/over/);
    const moved = await c.choose(s.game_id, { type: "end-phase" });
    const info = await c.saveGame(s.game_id);
    const resumed = await c.loadGame(info.id);
    expect(resumed.observation.view).toEqual(moved.observation.view);
    expect((await c.listSaves()).map((x) => x.id)).toEqual([info.id]);
    const over = await c.concede(s.game_id);
    expect(over.status).toBe("over");
    expect(over.outcome?.reason.kind).toBe("conceded");
    await expect(c.saveGame(s.game_id)).rejects.toThrow();
    const file = await c.exportReplay(s.game_id);
    const r = await c.openReplay({ kind: "saved", id: file });
    const f = await c.replayFrame(r.replay_id, r.total_steps, 0);
    expect(f.log).toHaveLength(r.total_steps);
    await expect(c.replayFrame(r.replay_id, r.total_steps + 1, 0)).rejects.toThrow();
    await c.deleteSave(info.id);
    expect(await c.listSaves()).toEqual([]);
  });
});
