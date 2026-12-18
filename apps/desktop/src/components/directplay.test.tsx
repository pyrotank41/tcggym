import { useState } from "react";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FakeClient, FAKE_PACK, type CardView, type Choice, type PackInfo, type View } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { MovesList } from "./MovesList.tsx";
import { PreviewContext, PreviewPanel, type Previewed } from "./Preview.tsx";
import { Table } from "./Table.tsx";
import { renderWith } from "../test/helpers.tsx";

const pack: PackInfo = FAKE_PACK;
const card = (handle: number, id: string, extra: Partial<CardView> = {}): CardView => ({ handle, id, rested: false, mods: [], ...extra });

/** A small hand-made position: two cards in hand, one own creature, two opponent creatures. */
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
  set(0, "field", [card(103, "F-002")]);
  set(1, "field", [card(201, "F-001"), card(202, "F-002")]);
  return { ...v, prompt: null, legal_choices: legal };
}

describe("playing directly on the board", () => {
  it("plays a hand card with one click when the engine offers one way", async () => {
    const play: Choice = { type: "play", action: 0, card: 101 };
    const view = await position([play, { type: "end-phase" }]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const hand = screen.getByRole("region", { name: "Your hand" });
    await userEvent.click(within(hand).getByRole("button", { name: /Play/ }));
    expect(onChoose).toHaveBeenCalledOnce();
    expect(onChoose).toHaveBeenCalledWith(play);
    // The card with no legal choice is not a button.
    expect(within(hand).getAllByRole("button")).toHaveLength(1);
  });

  it("asks next to the card when there are several ways to play it, listing only those", async () => {
    const a: Choice = { type: "play", action: 0, card: 101 };
    const b: Choice = { type: "play", action: 1, card: 101 };
    const view = await position([a, b, { type: "end-phase" }]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await userEvent.click(within(screen.getByRole("region", { name: "Your hand" })).getByRole("button", { name: /several ways/ }));
    expect(onChoose).not.toHaveBeenCalled();
    const menu = screen.getByRole("menu", { name: "Choose how" });
    const items = within(menu).getAllByRole("menuitem");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent("way 1");
    await userEvent.click(items[1]!);
    expect(onChoose).toHaveBeenCalledWith(b);
  });

  it("attacks by clicking your creature, then a highlighted target; cards that are not targets fade back", async () => {
    const atk: Choice = { type: "attack", action: 0, attacker: 103, target: { kind: "unit", card: 202 } };
    const view = await position([atk, { type: "end-phase" }]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const mine = within(screen.getByRole("group", { name: "Your field" }));
    await userEvent.click(mine.getByRole("button", { name: /Attack with/ }));
    expect(screen.getByText("choose a target")).toBeInTheDocument();
    const theirs = within(screen.getByRole("group", { name: "Opponent's field" }));
    const legal = theirs.getByRole("button", { name: /Attack/ });
    expect(legal.className).toMatch(/outline-bad/);
    // The other opponent creature is not a legal target: no button, and it is dimmed.
    const dimmed = theirs.getAllByRole("group").filter((g) => g.hasAttribute("data-dimmed"));
    expect(dimmed).toHaveLength(1);
    await userEvent.click(legal);
    expect(onChoose).toHaveBeenCalledWith(atk);
  });

  it("escape cancels a chosen attacker", async () => {
    const atk: Choice = { type: "attack", action: 0, attacker: 103, target: { kind: "unit", card: 202 } };
    const view = await position([atk]);
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    await userEvent.click(within(screen.getByRole("group", { name: "Your field" })).getByRole("button", { name: /Attack with/ }));
    expect(screen.getByText("choose a target")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByText("choose a target")).toBeNull();
  });

  it("gives a resource from a button on the card, with a menu when there are several to give", async () => {
    const one: Choice = { type: "attach", action: 0, card: 301, target: 103 };
    const view = await position([one]);
    const onChoose = vi.fn();
    const { unmount } = renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await userEvent.click(within(screen.getByRole("group", { name: "Your field" })).getByRole("button", { name: /Attach/ }));
    expect(onChoose).toHaveBeenCalledWith(one);
    unmount();
    const two: Choice = { type: "attach", action: 0, card: 302, target: 103 };
    onChoose.mockClear();
    renderWith(<Table view={{ ...view, legal_choices: [one, two] }} pack={pack} onChoose={onChoose} />);
    await userEvent.click(within(screen.getByRole("group", { name: "Your field" })).getByRole("button", { name: /choose which/ }));
    expect(within(screen.getByRole("menu")).getAllByRole("menuitem")).toHaveLength(2);
    await userEvent.click(within(screen.getByRole("menu")).getAllByRole("menuitem")[1]!);
    expect(onChoose).toHaveBeenCalledWith(two);
  });

  it("a chosen opponent card on the board answers a select question", async () => {
    const pick: Choice = { type: "select", card: 201 };
    const view = await position([pick]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await userEvent.click(within(screen.getByRole("group", { name: "Opponent's field" })).getByRole("button", { name: /Choose/ }));
    expect(onChoose).toHaveBeenCalledWith(pick);
  });

  it("never sends anything when the table is read-only or busy", async () => {
    const view = await position([{ type: "play", action: 0, card: 101 }]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} busy />);
    expect(within(screen.getByRole("region", { name: "Your hand" })).queryAllByRole("button")).toHaveLength(0);
  });
});

describe("the moves list and the preview", () => {
  it("keeps every legal move reachable in a list that starts collapsed", async () => {
    const legal: Choice[] = [{ type: "play", action: 0, card: 101 }, { type: "select", card: 201 }, { type: "end-phase" }];
    const view = await position(legal);
    renderWith(<MovesList view={view} pack={pack} onChoose={vi.fn()} />);
    const details = screen.getByText(/All moves/).closest("details")!;
    expect(details.open).toBe(false);
    expect(within(screen.getByRole("region", { name: "Your options" })).getAllByRole("button")).toHaveLength(legal.length);
  });

  it("shows a hovered card large, with its full text in its own area", async () => {
    const view = await position([{ type: "play", action: 0, card: 102 }]);
    function Harness() {
      const [p, setP] = useState<Previewed | null>(null);
      return (
        <PreviewContext.Provider value={setP}>
          <Table view={view} pack={pack} onChoose={vi.fn()} />
          <PreviewPanel card={p} pack={pack} />
        </PreviewContext.Provider>
      );
    }
    renderWith(<Harness />);
    expect(screen.getByText(/Point at a card/)).toBeInTheDocument();
    await userEvent.hover(within(screen.getByRole("region", { name: "Your hand" })).getByRole("button", { name: /Play/ }));
    const panel = screen.getByRole("region", { name: "Card preview" });
    expect(within(panel).getByLabelText("Card text")).toHaveTextContent("Heavy and slow.");
    await userEvent.unhover(within(screen.getByRole("region", { name: "Your hand" })).getByRole("button", { name: /Play/ }));
    expect(screen.getByText(/Point at a card/)).toBeInTheDocument();
  });

  it("card names are never cut off: they wrap and carry the full name as a tooltip", async () => {
    const view = await position([]);
    renderWith(<Table view={view} pack={pack} />);
    const name = screen.getAllByText("Stone Warden")[0]!;
    expect(name.className).toMatch(/break-words/);
    expect(name.className).not.toMatch(/truncate/);
    expect(name).toHaveAttribute("title", "Stone Warden");
  });
});
