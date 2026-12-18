import { FAKE_PACK, FakeClient, type GameSnapshot } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { matchEntries } from "./matchLog.ts";

const pack = { ...FAKE_PACK, game: "onepiece" };
const { id, name } = pack.cards[0]!;
const generic = { seat: 1, text: "Opponent makes a choice." };
const mark = { kind: "revealed" as const, card: id, other: 1 };

async function fixture() {
  const c = new FakeClient();
  const before = await c.startGame({ pack_id: pack.pack_id, human_seat: 0, decks: ["ash", "moss"] });
  const next = structuredClone(before);
  next.log = [generic];
  const opponent = next.observation.view.players[1]!;
  const hand = opponent.zones.find(z => z.name === pack.roles.hand)!;
  const move = { from: { seat: 1, zone: pack.roles.library }, to: { seat: 1, zone: pack.roles.hand },
    handle: 43, face_from: false, face_to: true };
  return { before, next, opponent, hand, move };
}

describe("public opponent reveals", () => {
  it("keeps the printed name and number after an instant reveal and ignores subsequent private ordering", async () => {
    const { before, next, opponent } = await fixture();
    opponent.turn_log = [mark];
    const entries = matchEntries(pack, before, next);
    expect(entries).toEqual([{ seat: 1, text: expect.stringContaining(id), revealed: { id, name } }]);
    const later: GameSnapshot = structuredClone(next);
    expect(matchEntries(pack, next, later)).toEqual([]);
    expect(next.log).toEqual([generic]);
  });
  it("counts repeated prints once per reveal, across unrelated records and turn boundaries", async () => {
    const { before, next, opponent } = await fixture();
    before.observation.view.players[1]!.turn_log = [{ ...mark, kind: "battled" }, mark];
    opponent.turn_log = [mark, mark, mark];
    expect(matchEntries(pack, before, next)).toHaveLength(2);
    next.observation.view.turn++;
    expect(matchEntries(pack, before, next)).toHaveLength(3);
  });
  it("can use a visible deck arrival without counting a matching public mark twice", async () => {
    const { before, next, hand, move, opponent } = await fixture();
    next.moves = [move];
    hand.face_up = [{ pos: 1, card: { handle: 43, id, rested: false, mods: [] } }];
    expect(matchEntries(pack, before, next)[0]?.revealed?.id).toBe(id);
    opponent.turn_log = [mark];
    expect(matchEntries(pack, before, next)).toHaveLength(1);
  });
  it("ignores private picks, unrelated face-up cards and the final hand", async () => {
    const { before, next, hand, move } = await fixture();
    hand.face_up = [{ pos: 0, card: { handle: 44, id, rested: false, mods: [] } }];
    next.moves = [{ ...move, handle: null, face_to: false }];
    next.final_zones = [{ hand: [id], life: [], deck: [] }, { hand: [id], life: [], deck: [] }];
    const anonymous = [{ seat: 1, text: "Opponent adds a card from their deck to their hand." }];
    expect(matchEntries(pack, before, next)).toEqual(anonymous);
    next.moves = [move];
    expect(matchEntries(pack, before, next)).toEqual(anonymous);
  });
  it("never imports an earlier seat or game's reveal history", async () => {
    const { before, next, opponent } = await fixture();
    opponent.turn_log = [mark];
    expect(matchEntries(pack, null, next)).toEqual([generic]);
    expect(matchEntries(pack, { ...before, game_id: next.game_id + 1 }, next)).toEqual([generic]);
    before.observation.view.viewer = 1;
    expect(matchEntries(pack, before, next)).toEqual([generic]);
  });
});

describe("viewer-specific decision history", () => {
  const question = "Opponent answers a question.";
  for (const seat of [0, 1]) for (const pos of [0, 1]) {
    it(`reports both opening decisions for seat ${seat} answering in position ${pos}`, async () => {
      const { before, next } = await fixture();
      before.observation.view.viewer = next.observation.view.viewer = 1 - seat;
      before.observation.view.decision_maker = seat;
      before.observation.pending = [{ kind: "setup", step: 4, pos }];
      next.log = [{ seat, text: question }];
      if (pos === 0) {
        next.observation.pending = [{ kind: "setup", step: 4, pos: 1 }];
        next.observation.view.prompt = { purpose: "mulligan", options: [{ kind: "yes" }, { kind: "no" }] };
      } else {
        next.observation.pending = [];
        next.moves = [{ from: { seat, zone: pack.roles.library }, to: { seat, zone: "life" }, face_from: false, face_to: false }];
      }
      expect(matchEntries(pack, before, next)).toEqual([{ seat, text: "Opponent keeps their opening hand." }]);
      next.moves = [...next.moves ?? [], { from: { seat, zone: pack.roles.hand }, to: { seat, zone: pack.roles.library },
        face_from: false, face_to: false }];
      expect(matchEntries(pack, before, next)).toEqual([{ seat, text: "Opponent takes a mulligan." }]);
      next.log = [{ seat, text: "Opponent keeps their opening hand." }];
      expect(matchEntries(pack, before, next)).toEqual(next.log);
    });
  }
  it("never interprets an unrelated or unfinished question as a mulligan", async () => {
    const { before, next } = await fixture();
    next.log = [{ seat: 1, text: question }];
    before.observation.view.decision_maker = 1;
    expect(matchEntries(pack, before, next)).toEqual([]);
    before.observation.pending = next.observation.pending = [{ kind: "setup", step: 4, pos: 1 }];
    expect(matchEntries(pack, before, next)).toEqual([]);
  });
  it("shows the face in the public trash and never a private Life identity", async () => {
    const { before, next, opponent, move } = await fixture();
    const trash = opponent.zones.find(z => z.name === pack.roles.trash)!;
    trash.cards = [{ handle: 43, id, rested: false, mods: [] }];
    next.moves = [{ ...move, from: move.to, to: { seat: 1, zone: trash.name } }];
    expect(matchEntries(pack, before, next)).toEqual([{ seat: 1, text: `Opponent discards ${name}.` }]);
    before.observation.pending = [{ kind: "taken", player: 1, source: null, card: null }];
    next.log = [{ seat: 1, text: question }];
    const from = { seat: 1, zone: "damage-check" };
    next.moves = [{ ...move, from, to: { seat: 1, zone: trash.name } }];
    expect(matchEntries(pack, before, next)).toEqual([{ seat: 1, text: `Opponent uses the Trigger of ${name}.` }]);
    next.moves = [{ ...move, from, face_to: false, handle: null }];
    expect(matchEntries(pack, before, next)).toEqual([{ seat: 1, text: "Opponent adds a Life card to their hand." }]);
  });
  it("reports a public change to the viewer's own field", async () => {
    const { before, next } = await fixture();
    for (const s of [before, next]) {
      const field = s.observation.view.players[0]!.zones.find(z => z.name === pack.roles.board)!;
      field.cards = [{ handle: 44, id, rested: s === next, mods: [] }];
    }
    expect(matchEntries(pack, before, next)).toEqual([{ seat: 1, text: `${name} is rested.` }]);
  });
  it("keeps one clickable entry for a native game that already describes the reveal", async () => {
    const { before, next, opponent } = await fixture();
    opponent.turn_log = [mark];
    next.log = [{ seat: 1, text: `Opponent revealed ${name} (${id}).` }];
    expect(matchEntries(pack, before, next)).toEqual([{ ...next.log[0], revealed: { id, name } }]);
  });
});

it("only reports a newly visible target of the current effect", async () => {
  const { before, next } = await fixture();
  const effect = { kind: "effect" as const, player: 1, source: 11, detail: { effect: 1, card: id } };
  for (const s of [before, next]) {
    const board = s.observation.view.players[0]!.zones.find(z => z.name === pack.roles.board)!;
    board.cards = [{ handle: 22, id, rested: false, mods: [] }];
  }
  before.observation.pending = [effect];
  next.observation.pending = [{ ...effect, detail: { ...effect.detail, chosen: 22 } }];
  expect(matchEntries(pack, before, next)).toEqual([{ seat: 1, text: `Opponent chooses ${name}.` }]);
  next.observation.pending = [{ ...effect, detail: { ...effect.detail, chosen_hidden: true } }];
  expect(matchEntries(pack, before, next)).toEqual([]);
  next.observation.pending = [{ ...effect, source: null, detail: null }];
  expect(matchEntries(pack, before, next)).toEqual([]);
});
