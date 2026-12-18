import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FakeClient, FAKE_PACK, type BoardLayout, type CardView, type Choice, type PackInfo, type View } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { Table } from "./Table.tsx";
import { renderWith } from "../test/helpers.tsx";

const layout: BoardLayout = {
  layout_version: 1,
  columns: [1, 1, 1, 1],
  rows: [1, 1, 1],
  zones: [
    { zone: "field", col: 0, row: 0, col_span: 4, draw: "row", slots: 4 },
    { zone: "graveyard", col: 3, row: 1, draw: "pile" },
    { zone: "deck", col: 2, row: 1, draw: "pile", label: false },
    { zone: "hand", col: 0, row: 2, col_span: 4, draw: "fan" },
  ],
};
const withLayout: PackInfo = { ...FAKE_PACK, layout };
const card = (handle: number, id: string, extra: Partial<CardView> = {}): CardView => ({ handle, id, rested: false, mods: [], ...extra });

async function position(legal: Choice[]): Promise<View> {
  const c = new FakeClient();
  const s = await c.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, seed: "7" });
  const v = s.observation.view;
  const set = (seat: number, zone: string, cards: CardView[]) => {
    const z = v.players[seat]!.zones.find((x) => x.name === zone)!;
    z.cards = cards;
    z.count = cards.length;
  };
  set(0, "hand", [card(101, "F-001"), card(102, "F-002")]);
  set(0, "field", [card(103, "F-002", { rested: true }), card(104, "F-001")]);
  set(1, "field", [card(201, "F-001"), card(202, "F-002")]);
  set(0, "graveyard", [card(105, "F-001"), card(106, "F-002")]);
  return { ...v, prompt: null, legal_choices: legal };
}

describe("a pack with a board layout", () => {
  it("draws both halves from the one layout: the far half mirrored, the hand of the opponent face down", async () => {
    const view = await position([{ type: "end-phase" }]);
    const { container } = renderWith(<Table view={view} pack={withLayout} onChoose={vi.fn()} />);
    expect(container.querySelector("[data-layout]")).not.toBeNull();
    const mine = screen.getByRole("region", { name: "Your side" });
    const theirs = screen.getByRole("region", { name: "Opponent's side" });
    expect(theirs.compareDocumentPosition(mine) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const box = (el: HTMLElement) => ({ l: parseFloat(el.style.left), t: parseFloat(el.style.top), w: parseFloat(el.style.width), h: parseFloat(el.style.height) });
    const my = box(within(mine).getByRole("group", { name: /Your graveyard/ }));
    const their = box(within(theirs).getByRole("group", { name: /Opponent's graveyard/ }));
    const inner = mine.querySelector(".half-inner") as HTMLElement;
    const [W, H] = [parseFloat(inner.style.width), parseFloat(inner.style.height)];
    expect(their.w).toBeCloseTo(my.w);
    expect(their.l).toBeCloseTo(W - my.l - my.w);
    expect(their.t).toBeCloseTo(H - my.t - my.h);
    const oppHand = within(theirs).getByRole("group", { name: "Opponent's hand" });
    expect(within(oppHand).getAllByRole("img", { name: /face down/ }).length).toBe(view.players[1]!.zones.find((z) => z.name === "hand")!.count);
    expect(within(theirs).getByRole("group", { name: /Opponent's deck: \d+ cards/ })).toBeInTheDocument();
  });

  it("turns rested cards a quarter turn; an idle row draws no empty-slot outlines (only its two cards)", async () => {
    const view = await position([{ type: "end-phase" }]);
    renderWith(<Table view={view} pack={withLayout} onChoose={vi.fn()} />);
    const mine = screen.getByRole("region", { name: "Your side" });
    const field = within(mine).getByRole("group", { name: "Your field" });
    expect(field.querySelectorAll(".z-item")).toHaveLength(2);
    expect(field.querySelectorAll(".z-empty")).toHaveLength(0);
    const rested = field.querySelector("[data-rested]") as HTMLElement;
    expect((rested.firstElementChild as HTMLElement).style.transform).toBe("rotate(90deg)");
    expect(field.querySelectorAll("[data-rested]")).toHaveLength(1);
    const grave = within(mine).getByRole("group", { name: /Your graveyard: 2 cards/ });
    expect(grave).toHaveTextContent("2");
  });

  it("keeps click-to-play, click-to-attack and the dimming of other cards inside the layout", async () => {
    const play: Choice = { type: "play", action: 0, card: 101 };
    const atk: Choice = { type: "attack", action: 0, attacker: 104, target: { kind: "unit", card: 201 } };
    const view = await position([play, atk, { type: "end-phase" }]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={withLayout} onChoose={onChoose} />);
    const mine = screen.getByRole("region", { name: "Your side" });
    await userEvent.click(within(within(mine).getByRole("group", { name: "Your hand" })).getAllByRole("button", { name: /Play/ })[0]!);
    expect(onChoose).toHaveBeenCalledWith(play);
    onChoose.mockClear();
    await userEvent.click(within(mine).getByRole("button", { name: /Attack with/ }));
    const theirs = screen.getByRole("region", { name: "Opponent's side" });
    // The opponent unit that can be hit is a button; the other one is not.
    const targets = within(theirs).getAllByRole("button", { name: /Attack/ });
    expect(targets).toHaveLength(1);
    await userEvent.click(targets[0]!);
    expect(onChoose).toHaveBeenCalledWith(atk);
  });

  it("falls back to the generic board when the pack has no layout", async () => {
    const view = await position([{ type: "end-phase" }]);
    const { container } = renderWith(<Table view={view} pack={FAKE_PACK} onChoose={vi.fn()} />);
    expect(container.querySelector("[data-layout]")).toBeNull();
    expect(screen.getByRole("region", { name: "Your hand" })).toBeInTheDocument();
  });
});
