import { FAKE_PACK, FakeClient, type GameSnapshot, type PendingObs, type TriggerObs } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { automaticPromptChoice } from "../lib/choices.ts";
import { createGameStore } from "./game.ts";

const req = { pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0 };
const pack = structuredClone(FAKE_PACK);
const source = pack.cards[0]!;
source.effects = [
  { trigger: "on-play", cost: null, optional: false },
  { trigger: "on-opponent-attack", cost: { kind: "discard", counter: pack.roles.hand, amount: 1 }, optional: false },
];
const reaction = { source: 101, detail: { card: source.id, effect: 1 } };
const effect = { kind: "effect", player: 0, ...reaction } as const;

function cost(base: GameSnapshot, count: number) {
  const snapshot = structuredClone(base);
  const { view } = snapshot.observation;
  snapshot.observation.pending = [effect];
  const hand = view.players[0]!.zones.find(z => z.name === pack.roles.hand)!;
  hand.count = count;
  hand.cards = null; // The count alone suffices.
  view.prompt = { purpose: "pay-cost", options: [{ kind: "yes" }, { kind: "no" }] };
  view.legal_choices = [{ type: "answer", yes: true }, { type: "answer", yes: false }];
  return snapshot;
}

it("records a decline for an empty hand and stops for the next payable attack reaction", async () => {
  const c = new FakeClient();
  const base = await c.startGame(req);
  vi.spyOn(c, "packInfo").mockResolvedValue(pack);
  vi.spyOn(c, "choose").mockResolvedValueOnce(cost(base, 0)).mockResolvedValueOnce(cost(base, 1));
  const g = createGameStore(c, () => 0);
  await g.getState().start(req);
  await g.getState().choose({ type: "end-phase" });
  await vi.waitFor(() => expect(g.getState().busy).toBe(false));
  expect(c.choose).toHaveBeenCalledTimes(2);
  expect(c.choose).toHaveBeenLastCalledWith(expect.any(Number), { type: "answer", yes: false });
  expect(g.getState().snapshot?.observation.view.legal_choices).toEqual([
    { type: "answer", yes: true }, { type: "answer", yes: false },
  ]);
});

it("keeps private, unrelated and other players' questions and never invents a decline", async () => {
  const { view } = cost(await new FakeClient().startGame(req), 0).observation;
  const auto = (top: PendingObs) => automaticPromptChoice(view, [effect, top], pack);
  expect(auto({ ...effect, detail: null })).toBeUndefined();
  expect(auto({ ...effect, detail: { card: source.id, effect: 0 } })).toBeUndefined();
  expect(auto({ ...effect, player: 1 })).toBeUndefined();
  view.prompt!.purpose = "may";
  expect(auto(effect)).toBeUndefined();
  view.prompt!.purpose = "pay-cost";
  view.legal_choices = [{ type: "answer", yes: true }];
  expect(auto(effect)).toBeUndefined();
});

it("only orders a group when every discard is impossible and no earlier choice could fund one", async () => {
  const { view } = cost(await new FakeClient().startGame(req), 0).observation;
  const rest = [reaction, { ...reaction, source: 102 }];
  view.prompt = { purpose: "order", options: rest.map(t => ({ kind: "trigger", card: t.source, effect: 1, id: source.id })) };
  view.legal_choices = rest.map(t => ({ type: "trigger", card: t.source, effect: 1 }));
  const order = (chosen: TriggerObs[], remaining: TriggerObs[]) =>
    automaticPromptChoice(view, [{ kind: "order", player: 0, chosen, rest: remaining }], pack);
  const draw = { source: 103, detail: { card: source.id, effect: 0 } };
  expect(order([], rest)).toEqual(view.legal_choices[0]);
  expect(order([draw], rest)).toBeUndefined();
  expect(order([], [draw, reaction])).toBeUndefined();
  expect(order([], [reaction, { source: null, detail: null }])).toBeUndefined();
});
