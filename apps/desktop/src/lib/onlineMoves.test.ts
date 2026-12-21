import { FAKE_PACK, FakeClient, type CardView, type GameSnapshot, type PackInfo, type PendingObs, type ZoneView } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { createGameStore } from "../stores/game.ts";
import { localCounter, onlineMoves } from "./onlineMoves.ts";

const pack: PackInfo = {
  ...FAKE_PACK,
  game: "onepiece",
  kinds: [{ name: "character", play_to: "field" }],
  cards: FAKE_PACK.cards.map(card => ({ ...card, kind: "character", stats: { ...card.stats, counter: 1000 } })),
};
const card = (handle: number, id = "F-001"): CardView => ({ handle, id, rested: false, mods: [] });
const zone = (name: string, cards: CardView[] | null, count = cards?.length ?? 0): ZoneView => ({ name, cards, count });
const field = (...cards: CardView[]) => zone("field", cards);
const hand = (count: number) => zone("hand", null, count);
const trash = (...cards: CardView[]) => zone("graveyard", cards);
const battle: PendingObs = { kind: "battle", player: 0, source: 1, target: { kind: "unit", card: 2 }, action: 3 };
const counterText = "Opponent discards Ember Pup as a counter.";
const counterMove = {
  from: { seat: 1, zone: "hand" }, to: { seat: 1, zone: "graveyard" }, handle: 30, face_from: false, face_to: true, counterValue: 2000,
};

async function room() {
  const client = new FakeClient();
  const base = await client.startGame({ pack_id: pack.pack_id, decks: ["ash", "moss"], human_seat: 0 });
  function snapshot(revision: number, zones: ZoneView[], caption?: string, pending: PendingObs[] = [battle]): GameSnapshot {
    return {
      ...base, status: "waiting-for-opponent", online: { revision },
      log: caption ? [{ revision, seat: 1, text: caption }] : [],
      observation: { ...base.observation, pending, view: { ...base.observation.view, prompt: null, players: [
        { seat: 0, alive: true, counters: [], zones: [field(card(1))] },
        { seat: 1, alive: true, counters: [], zones },
      ] } },
    };
  }
  return { client, snapshot };
}

it("flies a hidden hand counter to public trash with the referee's actual battle bonus", async () => {
  const { snapshot } = await room();
  const before = snapshot(2, [field(card(2)), hand(5), trash()]);
  const boosted = { ...card(2), mods: [{ stat: "power", amount: 2000, until_battle: true }] };
  const after = snapshot(3, [field(boosted), hand(4), trash(card(30))], counterText);
  expect(onlineMoves(pack, before, after)).toEqual([counterMove]);
  const { counterValue: _value, ...path } = counterMove;
  expect(localCounter(pack, before, { ...after, moves: [path] }).moves).toEqual([counterMove]);
});

it("shows ordinary discards, public knockouts and named opponent plays without tagging them as counters", async () => {
  const { snapshot } = await room();
  const before = snapshot(2, [field(card(2), card(11, "F-002")), hand(5), trash()]);
  const afterDiscard = snapshot(3, [field(card(2)), hand(4), trash(card(11, "F-002"), card(30))], "Opponent discards Ember Pup.");
  expect(onlineMoves(pack, before, afterDiscard)).toEqual([
    { from: { seat: 1, zone: "field" }, to: { seat: 1, zone: "graveyard" }, handle: 11, face_from: true, face_to: true },
    { from: counterMove.from, to: counterMove.to, handle: 30, face_from: false, face_to: true },
  ]);
  const afterPlay = snapshot(3, [field(card(2), card(11, "F-002"), card(30)), hand(4), trash()], "Opponent plays Ember Pup.");
  expect(onlineMoves(pack, before, afterPlay)).toEqual([
    { from: counterMove.from, to: { seat: 1, zone: "field" }, handle: 30, face_from: false, face_to: true },
  ]);
});

it("does not identify an unexplained arrival, guess among identical arrivals, or expose an unseen destination", async () => {
  const { snapshot } = await room();
  const before = snapshot(2, [field(card(2), card(11)), hand(5), trash()]);
  expect(onlineMoves(pack, before, snapshot(3, [field(card(2), card(11)), hand(4), trash(card(30))]))).toBeUndefined();
  expect(onlineMoves(pack, before, snapshot(3, [field(card(2), card(11)), hand(3), trash(card(30), card(31))], counterText))).toBeUndefined();
  expect(onlineMoves(pack, before, snapshot(3, [field(card(2)), hand(6), trash()]))).toBeUndefined();
});

it("ignores unexplained revision gaps, repeated positions and accepted rewinds", async () => {
  const { snapshot } = await room();
  const before = snapshot(2, [field(card(2), card(11)), hand(5), trash()]);
  const restored = [field(card(2)), hand(5), trash(card(11))];
  expect(onlineMoves(pack, before, snapshot(2, restored))).toBeUndefined();
  expect(onlineMoves(pack, before, snapshot(4, restored))).toBeUndefined();
  expect(onlineMoves(pack, before, snapshot(3, restored, "Rewind accepted. Returned to the agreed position."))).toBeUndefined();
  const newRefs = snapshot(3, [field(card(22)), hand(4), trash(card(30))], counterText);
  newRefs.observation.view.players[0]!.zones = [field(card(21))];
  expect(onlineMoves(pack, before, newRefs)).toBeUndefined();
});

it("flies uniquely named public discards across skipped positions without assigning a counter amount", async () => {
  const { snapshot } = await room();
  const before = snapshot(2, [field(card(2), card(11, "F-002")), hand(5), trash()]);
  const after = snapshot(5, [field(card(2)), hand(4), trash(card(11, "F-002"), card(30))]);
  after.log = [{ revision: 3, seat: 1, text: counterText }];
  expect(onlineMoves(pack, before, after)).toEqual([
    { from: counterMove.from, to: counterMove.to, handle: 30, face_from: false, face_to: true },
  ]);
  after.log.push({ revision: 4, seat: 1, text: counterText });
  expect(onlineMoves(pack, before, after)).toBeUndefined();
  after.log[1] = { revision: 4, seat: 1, text: "Rewind accepted. Returned to the agreed position." };
  expect(onlineMoves(pack, before, after)).toBeUndefined();
});

it("publishes moves on a live room poll and suppresses old moves on reconnect", async () => {
  const { client, snapshot } = await room();
  const before = snapshot(2, [field(card(2)), hand(5), trash()]);
  const boosted = { ...card(2), mods: [{ stat: "power", amount: 2000, until_battle: true }] };
  const after = snapshot(3, [field(boosted), hand(4), trash(card(30))], counterText);
  const store = createGameStore(client, () => 0);
  await store.getState().openRoom(before, pack);
  expect(store.getState().snapshot?.moves).toBeUndefined();
  await store.getState().pollRoom(after);
  expect(store.getState().snapshot?.moves).toEqual([counterMove]);
  const live = store.getState().snapshot;
  await store.getState().pollRoom(after);
  expect(store.getState().snapshot).toBe(live);
  vi.spyOn(client, "snapshot").mockResolvedValue(snapshot(4, [field(boosted), hand(3), trash(card(30), card(31))], counterText));
  await store.getState().reconnect();
  expect(store.getState().snapshot?.online?.revision).toBe(4);
  expect(store.getState().snapshot?.moves).toBeUndefined();
});
