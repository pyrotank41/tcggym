import { useState } from "react";
import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FakeClient, FAKE_PACK, type BoardLayout, type CardView, type Choice, type PackInfo, type View } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { Table } from "./Table.tsx";
import { PreviewContext, PreviewPanel, type Previewed } from "./Preview.tsx";
import { renderWith } from "../test/helpers.tsx";
import { ServicesProvider } from "../app/context.tsx";
import { unreachableChoices } from "../lib/reach.ts";

const layout: BoardLayout = {
  layout_version: 1,
  fit: "natural",
  hand_style: "row",
  sidebars: { left: ["opponent_hand", "log", "hand"], right: ["session", "preview", "prompt", "controls"] },
  columns: [1, 1.15, 1.15, 1.15],
  rows: [1, 1, 1],
  zones: [
    { zone: "field", col: 1, row: 0, col_span: 3, draw: "row", slots: 3, overlap: 0.25, attached: "behind", label: false },
    { zone: "graveyard", col: 3, row: 1, draw: "pile", rest: "fade", label: false },
    { zone: "deck", col: 0, row: 2, draw: "pile", rest: "fade", label: false },
  ],
};
const pack: PackInfo = { ...FAKE_PACK, layout };
const card = (handle: number, id: string, extra: Partial<CardView> = {}): CardView => ({ handle, id, rested: false, mods: [], ...extra });

async function position(legal: Choice[], handSize = 20): Promise<View> {
  const c = new FakeClient();
  const s = await c.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, seed: "7" });
  const v = s.observation.view;
  const set = (seat: number, zone: string, cards: CardView[] | null, count = cards?.length ?? 0) => {
    const z = v.players[seat]!.zones.find((x) => x.name === zone)!;
    z.cards = cards;
    z.count = count;
  };
  set(0, "hand", Array.from({ length: handSize }, (_, i) => card(100 + i, i % 2 ? "F-001" : "F-002")));
  set(1, "hand", null, handSize);
  set(0, "field", [card(300, "F-001", { attached: [card(900, "F-002")] }), card(301, "F-002", { rested: true })]);
  set(1, "field", [card(400, "F-001")]);
  set(1, "deck", null, 30);
  return { ...v, prompt: null, legal_choices: legal };
}

describe("the signed-off play screen", () => {
  it("draws your hand and the opponent's as ONE row each, labelled with the counts", async () => {
    const view = await position([{ type: "end-phase" }]);
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    expect(screen.getByText("Opponent hand · 20")).toBeInTheDocument();
    expect(screen.getByText(/^Your hand · 20/)).toBeInTheDocument();
    for (const name of ["Opponent hand", "Your hand"]) {
      const sec = screen.getByRole("region", { name });
      const cards = sec.querySelectorAll("[data-hand-index]");
      expect(cards).toHaveLength(20);
      const row = sec.querySelector("[data-hand-row]") as HTMLElement;
      const w = Number(row.style.height.replace("px", ""));
      expect(w).toBeGreaterThan(0);
      // One row: the same top for every card, left steps increase, and the last card ends inside the row's width.
      const lefts = [...cards].map((c) => parseFloat((c as HTMLElement).style.left));
      const tops = new Set([...cards].map((c) => (c as HTMLElement).style.top));
      expect(tops.size).toBe(1);
      for (let i = 1; i < lefts.length; i++) expect(lefts[i]!).toBeGreaterThan(lefts[i - 1]!);
      const pitch = Number(row.dataset["pitch"]);
      const cw = parseFloat((cards[0] as HTMLElement).style.width);
      expect(19 * pitch + cw).toBeLessThanOrEqual(360.5); // the fallback width of an unmeasured row
    }
  });

  it("pops your card up larger and on top under the pointer or focus, never the opponent's backs; click still plays", async () => {
    const play: Choice = { type: "play", action: 0, card: 105 };
    const view = await position([play, { type: "end-phase" }], 8);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const mine = screen.getByRole("region", { name: "Your hand" });
    const pops = mine.querySelectorAll(".hand-pop");
    expect([...pops].every((p) => p.classList.contains("can-pop"))).toBe(true);
    expect(screen.getByRole("region", { name: "Opponent hand" }).querySelector(".can-pop")).toBeNull();
    await userEvent.click(within(mine).getByRole("button", { name: /Play/ }));
    expect(onChoose).toHaveBeenCalledWith(play);
    // Cards without an action can still be reached with the keyboard.
    expect(mine.querySelectorAll("[tabindex='0']").length).toBeGreaterThan(0);
  });

  it("shows the pointed-at card in the preview: face, stats and full text; with nothing under the pointer it gives a hint", async () => {
    const view = await position([{ type: "end-phase" }], 5);
    function Page() {
      const [p, setP] = useState<Previewed | null>(null);
      return (
        <PreviewContext.Provider value={setP}>
          <Table view={view} pack={pack} onChoose={vi.fn()} slots={{ preview: <PreviewPanel key="preview" card={p} pack={pack} stacked /> }} />
        </PreviewContext.Provider>
      );
    }
    renderWith(<Page />);
    const prev = screen.getByRole("region", { name: "Card preview" });
    expect(prev).toHaveTextContent("Point at a card to read it.");
    const mine = screen.getByRole("region", { name: "Your hand" });
    fireEvent.mouseEnter(mine.querySelector("[data-card-handle]") as HTMLElement);
    expect(prev.querySelector(".pv-card")).not.toBeNull();
    expect(prev.querySelector(".pv-stats h2")).toBeInTheDocument();
    expect(prev.querySelector("[aria-label='Card text']")).toBeInTheDocument();
    // Pointing at a card on the board works too, with focus as well.
    fireEvent.mouseLeave(mine.querySelector("[data-card-handle]") as HTMLElement);
    expect(prev).toHaveTextContent("Point at a card to read it.");
    const unit = screen.getByRole("region", { name: "Your side" }).querySelector("[data-card-handle='301']") as HTMLElement;
    fireEvent.focus(unit);
    expect(prev.querySelector(".pv-card")).not.toBeNull();
  });

  it("draws one attached card behind its unit with a count, and the opponent's hidden cards expose no card ids anywhere", async () => {
    const view = await position([{ type: "end-phase" }], 6);
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const don = container.querySelectorAll("[data-attached-under='300']");
    expect(don).toHaveLength(1);
    const badge = container.querySelector(".z-badge") as HTMLElement;
    expect(badge).toHaveTextContent("1");
    // Hidden information: the opponent's hand and deck are backs only (no card handle, no id text, no name).
    const opp = screen.getByRole("region", { name: "Opponent hand" });
    expect(opp.querySelectorAll("[data-card-handle]")).toHaveLength(0);
    expect(opp.querySelectorAll("[role='img']")).toHaveLength(6);
    expect(opp.innerHTML).not.toMatch(/F-00\d/);
    const theirs = screen.getByRole("region", { name: "Opponent's side" });
    const deck = within(theirs).getByRole("group", { name: /Opponent's deck: 30 cards/ });
    expect(deck.querySelectorAll("[data-card-handle]")).toHaveLength(0);
    expect(deck.innerHTML).not.toMatch(/F-00\d/);
  });

  it("keeps the reach audit: giving a resource to a unit with an attached card behind is reachable by clicking the resource then the unit", async () => {
    const view = await position([{ type: "end-phase" }], 3);
    const withPool: PackInfo = { ...pack, attach: { pool: "graveyard", stat: "power", bonus: 1000 } as PackInfo["attach"] };
    const give: Choice = { type: "attach", card: 500, target: 300 } as Choice;
    const v2 = { ...view, legal_choices: [{ type: "end-phase" } as Choice, give] };
    const gy = v2.players[0]!.zones.find((z) => z.name === "graveyard")!;
    gy.cards = [card(500, "F-001"), card(501, "F-001")];
    gy.count = 2;
    // the resource is buried in a pile (only the top card is drawn and clickable): it is offered under "Other moves"
    expect(unreachableChoices(v2, withPool)).toContainEqual(give);
    // on top of its pile it is drawn, and the unit is in a zone that draws attached cards: reachable
    gy.cards = [card(501, "F-001"), card(500, "F-001")];
    expect(unreachableChoices(v2, withPool)).not.toContainEqual(give);
  });

  it("opens the 'Choose how' menu outside the scaled hand card, anchored to its un-scaled slot, and keeps that card popped while the menu is open", async () => {
    const view = await position(
      [
        { type: "play", action: 0, card: 103 },
        { type: "play", action: 1, card: 103 },
        { type: "end-phase" },
      ],
      6,
    );
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const mine = screen.getByRole("region", { name: "Your hand" });
    await userEvent.click(within(mine).getAllByRole("button", { name: /Play/ })[0]!);
    const menu = screen.getByRole("menu", { name: "Choose how" });
    expect(menu.closest(".hand-pop")).toBeNull();
    expect(menu.parentElement).toBe(document.body);
    const slot = mine.querySelector(".hand-slot.is-open") as HTMLElement;
    expect(slot).not.toBeNull();
    expect(slot.dataset["anchor"]).toBe("c103");
    expect(slot.querySelector(".hand-pop")).not.toBeNull();
    // only one card is open
    expect(mine.querySelectorAll(".hand-slot.is-open")).toHaveLength(1);
  });

  it("keys hand cards by handle: playing an earlier card never moves a marker or node to a different card", async () => {
    const view = await position([{ type: "end-phase" }], 5);
    const { rerender, services } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const mine = () => screen.getByRole("region", { name: "Your hand" });
    const node = (h: number) => mine().querySelector(`[data-card-handle='${h}']`) as HTMLElement;
    const last = node(104);
    last.setAttribute("data-moving", "");
    // the card at position 1 leaves the hand: the others keep their own element (and so their own marker)
    const hand = view.players[0]!.zones.find((z) => z.name === "hand")!;
    const next: View = { ...view, players: view.players.map((p, i) => (i === 0 ? { ...p, zones: p.zones.map((z) => (z === hand ? { ...z, cards: z.cards!.filter((c) => c.handle !== 101), count: z.count - 1 } : z)) } : p)) };
    rerender(
      <ServicesProvider services={services}>
        <Table view={next} pack={pack} onChoose={vi.fn()} />
      </ServicesProvider>,
    );
    expect(node(104)).toBe(last);
    expect(node(104).hasAttribute("data-moving")).toBe(true);
    expect(node(102).hasAttribute("data-moving")).toBe(false);
    expect(node(101)).toBeNull();
  });

  it("shows the attached count once (the round badge), keeps the pill of abilities clickable above the lifted unit, and gives long status text a tooltip", async () => {
    const act: Choice = { type: "activate", card: 300, effect: 0 };
    const atk: Choice = { type: "attack", action: 0, attacker: 300, target: { kind: "unit", card: 400 } };
    const view = await position([act, atk, { type: "end-phase" }], 3);
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    expect(container.querySelectorAll("[aria-label='1 attached']")).toHaveLength(1);
    expect(container.querySelector(".z-card .cf-attached")).toBeNull();
    const pill = container.querySelector(".unit-buttons.is-behind") as HTMLElement;
    expect(pill).not.toBeNull();
    expect(pill.querySelector("button")?.getAttribute("title")).toBeTruthy();
    await userEvent.click(within(screen.getByRole("region", { name: "Your side" })).getByRole("button", { name: /Attack with/ }));
    const chip = screen.getByRole("status");
    expect(chip.getAttribute("title")).toMatch(/^Choose a target for /);
  });
});
