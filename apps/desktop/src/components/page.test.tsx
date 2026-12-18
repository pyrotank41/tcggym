import { PromptPanel } from "./PromptPanel.tsx";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FakeClient, FAKE_PACK, type BoardLayout, type CardView, type Choice, type PackInfo, type View } from "@tcggym/engine-client";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { LogPanel } from "./LogPanel.tsx";
import { TurnLine } from "./Banner.tsx";
import { Table } from "./Table.tsx";
import { unreachableChoices } from "../lib/reach.ts";
import { renderWith } from "../test/helpers.tsx";

const layout: BoardLayout = {
  layout_version: 1,
  sidebars: { left: ["opponent_hand", "log", "hand"], right: ["session", "preview", "prompt", "controls"] },
  columns: [1, 4, 1],
  rows: [1.4, 1],
  zones: [
    { zone: "field", col: 0, row: 0, col_span: 3, draw: "row", slots: 5, attached: "under", label: false },
    { zone: "graveyard", col: 2, row: 1, draw: "pile" },
    { zone: "deck", col: 0, row: 1, draw: "pile" },
  ],
};
const pack: PackInfo = { ...FAKE_PACK, layout };
const card = (handle: number, id: string, extra: Partial<CardView> = {}): CardView => ({ handle, id, rested: false, mods: [], ...extra });

async function position(legal: Choice[], own: CardView[] = [card(103, "F-002")]): Promise<View> {
  const c = new FakeClient();
  const s = await c.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, seed: "7" });
  const v = s.observation.view;
  const set = (seat: number, zone: string, cards: CardView[]) => {
    const z = v.players[seat]!.zones.find((x) => x.name === zone)!;
    z.cards = cards;
    z.count = cards.length;
  };
  set(0, "hand", [card(101, "F-001"), card(102, "F-002"), card(110, "F-001")]);
  set(0, "field", own);
  set(1, "field", [card(201, "F-001")]);
  return { ...v, prompt: null, legal_choices: legal };
}

beforeEach(() => localStorage.clear());

describe("the board page", () => {
  it("puts the opponent hand (with its exact count) and your hand in the left bar, not on the board", async () => {
    const view = await position([{ type: "end-phase" }]);
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} slots={{ log: <p>LOG</p>, controls: <p>CTRL</p> }} />);
    const left = screen.getByLabelText("Left bar");
    const n = view.players[1]!.zones.find((z) => z.name === "hand")!.count;
    expect(within(left).getByText(`Opponent hand · ${n}`)).toBeInTheDocument();
    expect(within(left).getAllByRole("img", { name: /Face-down card in hand/ })).toHaveLength(n);
    expect(within(left).getByRole("region", { name: "Your hand" })).toBeInTheDocument();
    // Left bar order: opponent hand, log, hand.
    const order = ["Opponent hand", "LOG", "Your hand"].map((t) => left.textContent!.indexOf(t.replace("Opponent hand", "Opponent hand")));
    expect(order[0]!).toBeLessThan(order[1]!);
    expect(order[1]!).toBeLessThan(order[2]!);
    expect(screen.getByLabelText("Right bar")).toHaveTextContent("CTRL");
    // No "all moves" list on the page unless the page is given one.
    expect(screen.queryByText(/All moves/)).toBeNull();
  });

  it("draws attached cards as narrower upright strips under their unit, plus a +N badge", async () => {
    const att = [card(300, "F-001"), card(301, "F-001")];
    const view = await position([{ type: "end-phase" }], [card(103, "F-002", { rested: true, attached: att })]);
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const field = within(screen.getByRole("region", { name: "Your side" })).getByRole("group", { name: "Your field" });
    const strips = field.querySelectorAll("[data-attached-under]");
    expect(strips).toHaveLength(2);
    const host = field.querySelector("[data-rested]") as HTMLElement;
    for (const s of strips) {
      expect(parseFloat((s as HTMLElement).style.width)).toBeLessThan(parseFloat((host.firstElementChild as HTMLElement).style.width));
      expect(parseFloat((s as HTMLElement).style.top)).toBeGreaterThanOrEqual(parseFloat(host.style.top));
    }
    expect(field).toHaveTextContent("+2");
  });

  it("shows the phase strip only when asked, highlighting the phase in the active player's half only", async () => {
    const view = { ...(await position([{ type: "end-phase" }])), phase: "main", active: 0 };
    const ui = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    expect(screen.queryByRole("list", { name: /phases/ })).toBeNull();
    ui.unmount();
    localStorage.setItem("tcggym.settings", JSON.stringify({ showPhaseStrip: true }));
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const mine = screen.getByRole("list", { name: "Your phases" });
    const theirs = screen.getByRole("list", { name: "Opponent's phases" });
    expect(mine.querySelector("[aria-current]")?.textContent).toBe("main");
    expect(theirs.querySelector("[aria-current]")).toBeNull();
  });

  it("the turn line carries the phase only when the setting is on", async () => {
    const view = await position([]);
    const a = renderWith(<TurnLine view={{ ...view, turn: 3, active: 0, phase: "main" }} pack={pack} status="Your move" />);
    expect(screen.getByText("Turn 3 · Your turn · main phase")).toBeInTheDocument();
    a.unmount();
    localStorage.setItem("tcggym.settings", JSON.stringify({ showPhaseInTurn: false }));
    renderWith(<TurnLine view={{ ...view, turn: 3, active: 0, phase: "main" }} pack={pack} status="Your move" />);
    expect(screen.getByText("Turn 3 · Your turn")).toBeInTheDocument();
  });
});

describe("the collapsible log", () => {
  const log = [{ seat: 0, text: "You play a card." }, { seat: 1, text: "Opponent attacks." }];
  it("starts expanded, folds on the header button, keeps the newest line and remembers the choice for the next game", async () => {
    const ui = renderWith(<LogPanel log={log} viewer={0} collapsible />);
    expect(screen.getByText("You play a card.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Collapse the log" }));
    expect(screen.queryByText("You play a card.")).toBeNull();
    expect(screen.getByText("Opponent attacks.")).toBeInTheDocument();
    expect(JSON.parse(localStorage.getItem("tcggym.settings")!).logExpanded).toBe(false);
    ui.unmount();
    // A new window (a new game) starts folded because the choice was kept.
    renderWith(<LogPanel log={log} viewer={0} collapsible />);
    expect(screen.getByRole("button", { name: "Expand the log" })).toBeInTheDocument();
  });
});

describe("every choice is reachable without the moves list", () => {
  it("lists nothing when the board offers each choice, and the choices it cannot draw otherwise", async () => {
    const play: Choice = { type: "play", action: 0, card: 101 };
    const attack: Choice = { type: "attack", action: 0, attacker: 103, target: { kind: "unit", card: 201 } };
    const ghost: Choice = { type: "play", action: 0, card: 999 }; // a card the page does not draw
    const noGive: Choice = { type: "activate", card: 103, effect: 0 };
    const view = await position([play, attack, { type: "end-phase" }, ghost, noGive]);
    expect(unreachableChoices(view, pack)).toEqual([ghost, noGive].filter((c) => c !== noGive)); // the field has `attached`, so activate has its button
    const flat: PackInfo = { ...pack, layout: { ...layout, zones: layout.zones.map((z) => ({ ...z, attached: undefined })) } };
    expect(unreachableChoices(view, flat)).toEqual([ghost, noGive]);
    // Yes/no, pass and others are reachable only when the open question lists them.
    const q: View = { ...view, prompt: { purpose: "pay-cost", options: [{ kind: "yes" }] }, legal_choices: [{ type: "answer", yes: true }, { type: "answer", yes: false }] };
    expect(unreachableChoices(q, pack)).toEqual([{ type: "answer", yes: false }]);
    // A pack without a layout has no page to audit: its moves list is always shown.
    expect(unreachableChoices(view, { ...pack, layout: null })).toEqual([]);
  });
});

it("picks the original positions of two hidden cards and keeps the first back selected", async () => {
  const choose = vi.fn();
  const view = await position([]);
  const hand = view.players[1]!.zones.find(z => z.name === "hand")!;
  hand.count = 7;
  hand.cards = null;
  hand.face_up = [{ pos: 5, card: card(900, "F-001") }];
  view.decision_maker = view.viewer;
  const show = (indices: number[]) => {
    const v = { ...view, prompt: { purpose: "blind-hand", options: indices.map(index => ({ kind: "mode" as const, index })) },
      legal_choices: indices.map(index => ({ type: "mode" as const, index })) };
    return renderWith(<><Table view={v} pack={pack} onChoose={choose} sharedPlaymat />
      <PromptPanel view={v} pack={pack} onChoose={choose} pending={[]} /></>);
  };
  const one = show([0,1,2,3,4,5,6]);
  const area = () => within(screen.getByRole("region", { name: "Opponent hand" }));
  expect(area().getAllByRole("button")).toHaveLength(7);
  expect(area().getAllByLabelText("Face-down card in hand")).toHaveLength(7);
  await userEvent.click(area().getByRole("button", { name: "Face-down card 3" }));
  expect(choose).toHaveBeenCalledWith({ type: "mode", index: 2 });
  one.unmount();
  show([0,1,3,4,5,6]);
  const picked = area().getByRole("button", { name: /card 3 selected/ });
  expect(picked).toBeDisabled();
  expect(picked).toHaveAttribute("aria-pressed", "true");
  expect(area().getAllByLabelText("Face-down card in hand")).toHaveLength(7);
  await userEvent.click(area().getByRole("button", { name: "Face-down card 7" }));
  expect(choose).toHaveBeenLastCalledWith({ type: "mode", index: 6 });
  const fallback = within(screen.getByRole("region", { name: "Question" }));
  await userEvent.click(fallback.getByText("Choose by number"));
  fallback.getByRole("button", { name: "Face-down card 6" }).focus();
  await userEvent.keyboard("{Enter}");
  expect(choose).toHaveBeenLastCalledWith({ type: "mode", index: 5 });
});
