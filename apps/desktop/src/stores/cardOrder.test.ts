import { FAKE_PACK, FakeClient, type GameSnapshot } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { createGameStore } from "./game.ts";

const request = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0 };
const pack = { ...FAKE_PACK, game: "onepiece" };
const select = (card: number) => ({ type: "select", card } as const);

function position(base: GameSnapshot, purpose: string, cards: number[]) {
  const snap = structuredClone(base);
  const { view } = snap.observation;
  view.prompt = { purpose, options: cards.map(card => ({ kind: "card", card, id: null, seat: 0, zone: "deck" })) };
  view.legal_choices = cards.map(select);
  return snap;
}

it.each(["top-order", "bottom-order"])("submits a confirmed %s in draw order and leaves the next choice alone", async purpose => {
  const client = new FakeClient();
  const base = await client.startGame(request);
  const game = createGameStore(client, () => 0);
  const choose = vi.spyOn(client, "choose")
    .mockResolvedValueOnce(position(base, purpose, [10, 11, 12]))
    .mockResolvedValueOnce(position(base, purpose, [10, 12]))
    // The engine can place the final card itself and continue to a new question.
    .mockResolvedValueOnce(position(base, "take-top", [12, 20]));
  game.setState({ pack, snapshot: position(base, purpose, [10, 11, 12, 13]) });

  await game.getState().choose(select(13), undefined, [11, 11, 12]);
  expect(choose).not.toHaveBeenCalled();
  await game.getState().choose(select(13), undefined, [11, 10, 12]);
  expect(choose.mock.calls.map(([, choice]) => choice)).toEqual([select(13), select(11), select(10)]);
  expect(game.getState().snapshot?.observation.view.prompt?.purpose).toBe("take-top");
});

it("stops on a new same-purpose group even when it offers one of the previous handles", async () => {
  const client = new FakeClient();
  const base = await client.startGame(request);
  const game = createGameStore(client, () => 0);
  const next = position(base, "bottom-order", [10, 14]);
  const choose = vi.spyOn(client, "choose").mockResolvedValueOnce(next);
  game.setState({ pack, snapshot: position(base, "bottom-order", [10, 11]) });
  await game.getState().choose(select(11), undefined, [10]);
  expect(choose).toHaveBeenCalledExactlyOnceWith(base.game_id, select(11));
  expect(game.getState().snapshot).toBe(next);
});

it("submits the final card too when the referee still requires it", async () => {
  const client = new FakeClient();
  const base = await client.startGame(request);
  const game = createGameStore(client, () => 0);
  const choose = vi.spyOn(client, "choose")
    .mockResolvedValueOnce(position(base, "bottom-order", [10])).mockResolvedValueOnce(base);
  game.setState({ pack, snapshot: position(base, "bottom-order", [10, 11]) });
  await game.getState().choose(select(11), undefined, [10]);
  expect(choose.mock.calls.map(([, choice]) => choice)).toEqual([select(11), select(10)]);
});

it("keeps the last accepted order position when a later selection fails", async () => {
  const client = new FakeClient();
  const base = await client.startGame(request);
  const game = createGameStore(client, () => 0);
  const afterFirst = position(base, "top-order", [10, 11]);
  const choose = vi.spyOn(client, "choose")
    .mockResolvedValueOnce(afterFirst).mockRejectedValueOnce(new Error("Selection interrupted"));
  game.setState({ pack, snapshot: position(base, "top-order", [10, 11, 12]) });

  await game.getState().choose(select(12), undefined, [11, 10]);
  expect(choose.mock.calls.map(([, choice]) => choice)).toEqual([select(12), select(11)]);
  expect(game.getState()).toMatchObject({ snapshot: afterFirst, busy: false, error: "Selection interrupted" });
});
