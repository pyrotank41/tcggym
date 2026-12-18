import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FakeClient, FAKE_PACK, type BoardLayout, type CardView, type Choice, type PackInfo, type View } from "@tcggym/engine-client";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { Table } from "./Table.tsx";
import { unreachableChoices } from "../lib/reach.ts";
import { renderWith } from "../test/helpers.tsx";

// The fake pack's graveyard stands in for the attach pool (the active resources of a seat), drawn as a row.
const layout: BoardLayout = {
  layout_version: 1,
  sidebars: { left: ["hand"], right: ["session", "preview", "prompt", "controls"] },
  columns: [1],
  rows: [1.4, 1],
  zones: [
    { zone: "field", col: 0, row: 0, draw: "row", slots: 5, attached: "under", label: false },
    { zone: "graveyard", col: 0, row: 1, draw: "row", slots: 6, label: false },
  ],
};
const pack: PackInfo = { ...FAKE_PACK, layout, attach: { pool: "graveyard", stat: "power", bonus: 1, max_per_unit: 3 } };
const card = (handle: number, id: string, extra: Partial<CardView> = {}): CardView => ({ handle, id, rested: false, mods: [], ...extra });

/** Own units 103 and 104, an opponent unit 201, and three pool cards: 105 and 106 are identical, 107 is another card. */
async function position(legal: Choice[]): Promise<View> {
  const c = new FakeClient();
  const s = await c.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, seed: "7" });
  const v = s.observation.view;
  const set = (seat: number, zone: string, cards: CardView[]) => {
    const z = v.players[seat]!.zones.find((x) => x.name === zone)!;
    z.cards = cards;
    z.count = cards.length;
  };
  set(0, "hand", [card(101, "F-001")]);
  set(0, "field", [card(103, "F-002"), card(104, "F-001")]);
  set(1, "field", [card(201, "F-001")]);
  set(0, "graveyard", [card(105, "F-001"), card(106, "F-001"), card(107, "F-002")]);
  return { ...v, prompt: null, legal_choices: legal };
}

const give103: Choice = { type: "attach", action: 0, card: 105, target: 103 };
const mineField = () => within(screen.getByRole("group", { name: "Your field" }));
/** The unit's card as a button (not the fallback button under it). */
const unitCard = () => mineField().getAllByRole("button", { name: /Attach/ }).find((b) => !b.closest(".unit-buttons"))!;
const myPool = () => within(screen.getByRole("group", { name: "Your graveyard" }));
const dt = () => ({ dataTransfer: { setData: vi.fn(), effectAllowed: "", dropEffect: "" } });

beforeEach(() => localStorage.clear());

describe("giving a pool card to a unit by clicking or dragging", () => {
  it("makes the pool cards clickable (identical ones too), and a chosen one lights up only the units that can take it", async () => {
    const view = await position([give103, { type: "end-phase" }]);
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    // 105 is offered by the engine, 106 is identical to it; 107 is a different card with no attach choice.
    const buttons = myPool().getAllByRole("button");
    expect(buttons).toHaveLength(2);
    await userEvent.click(buttons[1]!);
    expect(screen.getByRole("status")).toHaveTextContent(/Choose a unit to give this .* to/);
    expect(buttons[1]).toHaveAttribute("aria-pressed", "true");
    expect(buttons[1]!.className).toMatch(/outline-accent/);
    const target = unitCard();
    expect(target.className).toMatch(/outline-bad/);
    // The other unit cannot take it: it is dimmed and is not a button; the opponent's unit fades too.
    const dimmed = mineField().getAllByRole("group").filter((g) => g.hasAttribute("data-dimmed"));
    expect(dimmed).toHaveLength(1);
    expect(within(screen.getByRole("group", { name: "Opponent's field" })).getAllByRole("group").some((g) => g.hasAttribute("data-dimmed"))).toBe(true);
  });

  it("sends the exact legal attach choice when the unit is clicked, even from an identical pool card", async () => {
    const view = await position([give103]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await userEvent.click(myPool().getAllByRole("button")[1]!);
    await userEvent.click(unitCard());
    expect(onChoose).toHaveBeenCalledOnce();
    expect(onChoose).toHaveBeenCalledWith(give103);
  });

  it("cancels with a second click on the pool card or with Escape, and sends nothing", async () => {
    const view = await position([give103]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const first = myPool().getAllByRole("button")[0]!;
    await userEvent.click(first);
    expect(screen.queryByRole("status")).not.toBeNull();
    await userEvent.click(first);
    expect(screen.queryByRole("status")).toBeNull();
    await userEvent.click(first);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("status")).toBeNull();
    expect(onChoose).not.toHaveBeenCalled();
  });

  it("choosing a pool card clears a chosen attacker, and choosing an attacker clears a chosen pool card", async () => {
    const atk: Choice = { type: "attack", action: 0, attacker: 103, target: { kind: "unit", card: 201 } };
    const view = await position([give103, atk]);
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    await userEvent.click(mineField().getByRole("button", { name: /Attack with/ }));
    expect(screen.getByText("choose a target")).toBeInTheDocument();
    await userEvent.click(myPool().getAllByRole("button")[0]!);
    expect(screen.queryByText("choose a target")).toBeNull();
    expect(screen.queryByRole("status")).not.toBeNull();
    await userEvent.keyboard("{Escape}");
    await userEvent.click(myPool().getAllByRole("button")[0]!);
    // While a pool card is chosen the unit gives, it does not attack.
    expect(mineField().queryByRole("button", { name: /Attack with/ })).toBeNull();
  });

  it("works by dragging a pool card onto a unit with a legal attach, and ignores a drop on any other unit", async () => {
    const view = await position([give103]);
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    fireEvent.dragStart(myPool().getAllByRole("button")[0]!, dt());
    const unit = (h: number) => container.querySelector(`.z-item[data-anchor="c${h}"]`) as HTMLElement;
    fireEvent.drop(unit(104), dt());
    expect(onChoose).not.toHaveBeenCalled();
    fireEvent.drop(unit(103), dt());
    expect(onChoose).toHaveBeenCalledOnce();
    expect(onChoose).toHaveBeenCalledWith(give103);
  });

  it("does nothing when the table is read-only or busy, or when no attach is legal", async () => {
    const view = await position([give103]);
    const a = renderWith(<Table view={view} pack={pack} />);
    expect(myPool().queryAllByRole("button")).toHaveLength(0);
    a.unmount();
    const b = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} busy />);
    expect(myPool().queryAllByRole("button")).toHaveLength(0);
    b.unmount();
    const none = await position([{ type: "end-phase" }]);
    renderWith(<Table view={none} pack={pack} onChoose={vi.fn()} />);
    expect(myPool().queryAllByRole("button")).toHaveLength(0);
    expect(mineField().queryAllByRole("button")).toHaveLength(0);
  });

  it("keeps a clear fallback button on the unit (11 px text), and the audit still counts attach as represented", async () => {
    const view = await position([give103]);
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const btn = (container.querySelector('[data-unit-buttons="103"]') as HTMLElement).querySelector("button")!;
    expect(btn.className).toMatch(/text-\[11px\]/);
    expect(btn.textContent).toMatch(/^\+ /);
    await userEvent.click(btn);
    expect(onChoose).toHaveBeenCalledWith(give103);
    expect(unreachableChoices(view, pack)).toEqual([]);
  });
});
