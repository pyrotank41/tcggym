import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import userEvent from "@testing-library/user-event";
import { FakeClient, FAKE_PACK, type BoardLayout, type CardView, type Choice, type PackInfo, type View } from "@tcggym/engine-client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Table } from "./Table.tsx";
import { renderWith } from "../test/helpers.tsx";
import { COARSE_QUERY } from "../lib/viewport.ts";
import { computeHalf, donSlots, pageGeometry, visualRect } from "../lib/board.ts";
import { SHARED_HALF_PAD, SHARED_HAND_GAP, SHARED_HAND_LIFT, SHARED_PLAYMAT, sharedDonSlots, sharedPlaymatGeometry, widenDonRow } from "../lib/shared-playmat.ts";
import { counterBonuses, counterOutcome, handResponses } from "../lib/counters.ts";

const real = JSON.parse(readFileSync(resolve(__dirname, "../../../../tests/fixtures/onepiece/ruleset/layout.json"), "utf8")) as BoardLayout;
const layout: BoardLayout = {
  layout_version: 1,
  hand_style: "row",
  sidebars: { left: ["opponent_hand", "hand"], right: ["preview", "prompt", "controls"] },
  columns: [1, 1, 1, 1],
  rows: [1, 1, 1],
  zones: [
    { zone: "field", col: 0, row: 0, col_span: 4, draw: "row", slots: 4 },
    { zone: "graveyard", col: 3, row: 1, draw: "pile" },
    { zone: "deck", col: 2, row: 1, draw: "pile", label: false },
  ],
};
const pack: PackInfo = { ...FAKE_PACK, layout };
const card = (handle: number, id: string): CardView => ({ handle, id, rested: false, mods: [] });

async function position(legal: Choice[], prompt: View["prompt"] = null): Promise<View> {
  const c = new FakeClient();
  const s = await c.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, seed: "7" });
  const v = s.observation.view;
  const z = v.players[0]!.zones.find((x) => x.name === "hand")!;
  z.cards = [card(101, "F-001"), card(102, "F-002")];
  z.count = 2;
  return { ...v, prompt, legal_choices: legal };
}
function mockPointer(coarse = true) {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: coarse && query === COARSE_QUERY,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
}
afterEach(() => vi.unstubAllGlobals());

it.each([[640, 280], [820, 330], [1280, 740]])("fits the shared board and sidebars in %ix%i", (w, h) => {
  const g = pageGeometry(real, w, h, { character: 5, "cost-area": 10 });
  expect(g.matW + g.left + g.right + 2 * g.gap).toBeLessThanOrEqual(w);
  expect(g.matH).toBeLessThanOrEqual(h);
  expect(g.ch).toBeGreaterThanOrEqual(30);
  expect(g.left).toBe(g.right);
});

it("balances the preview and action rails without stretching the mat across an ultrawide", () => {
  const laptop = sharedPlaymatGeometry(1420, 828);
  for (const width of [1024, 1268, 1420, 1980, 3420]) {
    const g = sharedPlaymatGeometry(width, 828);
    expect(g.left).toBe(g.right);
    expect(g.left).toBeLessThanOrEqual(Math.min(300, width * 0.16));
  }
  expect(laptop.ch).toBeGreaterThanOrEqual(116);
  expect(laptop.matW + laptop.left + laptop.right + 2 * laptop.gap).toBe(1420);
  for (const height of [480, 1008, 1368]) {
    const wide = sharedPlaymatGeometry(3420, height);
    const wider = sharedPlaymatGeometry(5100, height);
    expect(wide.matW).toBeLessThanOrEqual(1700);
    expect(wide.matW).toBe(wider.matW);
    expect(wide.left).toBe(wide.right);
    expect(wide.matW + wide.left + wide.right + 2 * wide.gap).toBeLessThan(3420);
    expect(wide.matH + 2 * wide.ch + SHARED_HAND_LIFT + 2 * SHARED_HAND_GAP).toBeLessThanOrEqual(height);
  }
});

it.each([[628, 348, 40], [708, 393, 48], [832, 378, 45], [1268, 745, 104], [1420, 823, 116], [1260, 723, 100]])("fits Shared Playmat with full zones in %ix%i", (w, h, minCardHeight) => {
  const page = sharedPlaymatGeometry(w, h);
  expect(page.ch).toBeGreaterThanOrEqual(minCardHeight);
  expect(page.matW + page.left + page.right + 2 * page.gap).toBe(w);
  expect(page.matH + 2 * page.ch + SHARED_HAND_LIFT + 2 * SHARED_HAND_GAP).toBeLessThanOrEqual(h);
  for (const flip of [false, true]) {
    const { zones } = computeHalf(SHARED_PLAYMAT, page.halfW - 2 * SHARED_HALF_PAD - 2, page.halfH - 2 * SHARED_HALF_PAD - 2, flip, { life: 5, "cost-area": 10, character: 5 });
    const life = zones.get("life")!;
    const don = zones.get("cost-area")!;
    const characters = zones.get("character")!;
    expect(life.slots).toHaveLength(5);
    expect(life.card.w).toBeCloseTo(page.ch);
    expect(life.card.h).toBeCloseTo(page.cw);
    expect(don.slots).toHaveLength(10);
    expect(don.card.h).toBeCloseTo(page.ch);
    expect(don.card.w).toBeCloseTo(page.cw);
    widenDonRow(zones);
    for (const zone of zones.values()) {
      for (const { box } of zone.slots) {
        expect(box.w).toBeCloseTo(zone.spec.sideways ? page.ch : page.cw);
        expect(box.h).toBeCloseTo(zone.spec.sideways ? page.cw : page.ch);
      }
    }
    for (let n = 1; n <= 10; n++) {
      const cards = Array.from({ length: n }, (_, i) => ({ rested: i % 2 === 0 }));
      const slots = sharedDonSlots(don, cards);
      expect(slots).toHaveLength(n);
      slots.forEach((slot, i) => {
        expect(slot.box.w).toBeCloseTo(page.cw);
        expect(slot.box.h).toBeCloseTo(page.ch);
        const r = visualRect(slot, cards[i]!.rested, true);
        expect(r.x).toBeGreaterThanOrEqual(0);
        expect(r.x + r.w).toBeLessThanOrEqual(don.rect.w);
        expect(r.y).toBeGreaterThanOrEqual(0);
        expect(r.y + r.h).toBeLessThanOrEqual(don.rect.h);
      });
    }
    const sideways = characters.slots.map((slot) => visualRect(slot, true, true)).sort((a, b) => a.x - b.x);
    for (let i = 1; i < sideways.length; i++) {
      expect(sideways[i]!.x - sideways[i - 1]!.x - sideways[i - 1]!.w).toBeGreaterThanOrEqual(2.99);
    }
  }
});

it.each([true, false])("draws the same board and hand sidebars with coarse pointer %s", async (coarse) => {
  mockPointer(coarse);
  const view = await position([{ type: "end-phase" }]);
  const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
  const page = container.querySelector(".page");
  expect(page).toBeInTheDocument();
  expect(page?.hasAttribute("data-touch-table")).toBe(coarse);
  const left = screen.getByRole("complementary", { name: "Left bar" });
  expect(left).toContainElement(screen.getByRole("group", { name: /Your hand: \d+ cards/ }));
  const opponent = within(left).getByRole("group", { name: /Opponent hand/ });
  expect(within(opponent).queryAllByRole("button")).toHaveLength(0);
  expect(page).toContainElement(screen.getByRole("region", { name: "Opponent's side" }));
  expect(page).toContainElement(screen.getByRole("region", { name: "Your side" }));
});

it("overlays the left column at each adjustable height without creating a preview spot", async () => {
  mockPointer(false);
  const view = await position([{ type: "end-phase" }]);
  const { services } = renderWith(<Table sharedPlaymat hoveredCard={{ info: pack.cards[0], id: "F-001" }} view={view} pack={pack} onChoose={vi.fn()} />);
  const left = screen.getByRole("complementary", { name: "Left bar" });
  for (const logHeight of ["full", "three-quarters", "half"] as const) {
    act(() => { services.settings.getState().set({ logLayout: "adjustable", logHeight }); });
    expect(left).toHaveAttribute("data-adjustable");
    expect(left.getAttribute("data-log")).toBe(logHeight === "full" ? null : logHeight);
    expect(left.querySelector(".preview-plate")).toBeTruthy();
  }
  act(() => { services.settings.getState().set({ logLayout: "full" }); });
  expect(left).not.toHaveAttribute("data-log");
  expect(left).not.toHaveAttribute("data-adjustable");
});

const sidebar = () => screen.getByRole("complementary", { name: "Right bar" });

const touch = () => userEvent.setup();
/** A real tap: pointerdown, pointerup and the click the browser sends after them, all with pointerType "touch". */
async function tapOn(el: Element) {
  await touch().pointer({ keys: "[TouchA]", target: el });
}
const handCard = (name: RegExp) => within(screen.getByRole("group", { name: /Your hand: \d+ cards/ })).getByRole("button", { name });

describe("touch: play and select from the cards (coarse pointer)", () => {
  const play: Choice = { type: "play", action: 0, card: 101 };
  const coarse = () => mockPointer();
  it("keeps the shared log in place while tapping a hand card opens controls on the right", async () => {
    coarse();
    const view = await position([play, { ...play, action: 1 }, { type: "end-phase" }]);
    const { container } = renderWith(<Table sharedPlaymat view={view} pack={{ ...pack, game: "onepiece" }}
      onChoose={vi.fn()} slots={{ log: <span>Match log</span> }} />);
    const log = screen.getByText("Match log");
    await tapOn(container.querySelector('[data-card-handle="101"]')!);
    expect(sidebar().querySelector("[data-card-panel]")).toBeInTheDocument();
    expect(screen.getByRole("complementary", { name: "Left bar" })).toContainElement(log);
    await tapOn(container.querySelector(".board")!);
    expect(sidebar().querySelector("[data-card-panel]")).toBeNull();
    expect(log).toBeInTheDocument();
  });
  it("keeps a selected card below the short log until the selection is cleared", async () => {
    coarse();
    const view = await position([play, { ...play, action: 1 }, { type: "end-phase" }]);
    const { container, services } = renderWith(<Table sharedPlaymat view={view} pack={pack} onChoose={vi.fn()} />);
    act(() => { services.settings.getState().set({ logLayout: "split" }); });
    const left = screen.getByRole("complementary", { name: "Left bar" });
    expect(left).toHaveAttribute("data-log", "split");
    expect(left.querySelector(".empty-preview")).toBeTruthy();
    await tapOn(container.querySelector('[data-card-handle="101"]')!);
    expect(left.querySelector(".preview-plate")).toBeTruthy();
    await tapOn(container.querySelector(".board")!);
    expect(left.querySelector(".empty-preview")).toBeTruthy();
  });

  it("plays a card in one tap when the engine offers one way", async () => {
    coarse();
    const view = await position([play, { type: "end-phase" }]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await tapOn(handCard(/Play/));
    expect(onChoose).toHaveBeenCalledExactlyOnceWith(play);
  });
  it("a card with multiple plays opens a choice which a tap on the bare board clears", async () => {
    coarse();
    const view = await position([play, { ...play, action: 1 }, { type: "end-phase" }]);
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await tapOn(handCard(/Play/));
    expect(onChoose).not.toHaveBeenCalled();
    expect(sidebar().querySelector("[data-card-panel]")).not.toBeNull();
    await tapOn(container.querySelector(".board")!);
    expect(sidebar().querySelector("[data-card-panel]")).toBeNull();
  });
  it("a card with no legal move still shows its preview, with no buttons", async () => {
    coarse();
    const view = await position([{ type: "end-phase" }]);
    renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const hand = within(screen.getByRole("group", { name: /Your hand: \d+ cards/ }));
    await tapOn(hand.getAllByRole("group")[0]!);
    const sheet = sidebar();
    expect(sheet.querySelector("[data-card-panel]")).not.toBeNull();
    expect(within(sheet).queryAllByRole("button")).toHaveLength(0);
  });
  it("attack: Attack enters target mode; a tap on the highlighted target fires at once; Cancel leaves it", async () => {
    coarse();
    const atk: Choice = { type: "attack", action: 0, attacker: 104, target: { kind: "unit", card: 201 } };
    const view = await position([atk, { type: "end-phase" }]);
    // put units on the field
    view.players[0]!.zones.find((z) => z.name === "field")!.cards = [card(104, "F-001")];
    view.players[0]!.zones.find((z) => z.name === "field")!.count = 1;
    view.players[1]!.zones.find((z) => z.name === "field")!.cards = [card(201, "F-001")];
    view.players[1]!.zones.find((z) => z.name === "field")!.count = 1;
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await tapOn(container.querySelector("[data-card-handle='104']")!);
    expect(onChoose).not.toHaveBeenCalled();
    const panel = sidebar().querySelector("[data-target-panel]");
    expect(panel).not.toBeNull();
    expect(panel!.textContent).toMatch(/Tap a highlighted target/);
    expect(within(panel as HTMLElement).getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    // the fallback list names the target; the card itself fires on one tap
    await tapOn(container.querySelector("[data-card-handle='201']")!);
    expect(onChoose).toHaveBeenCalledWith(atk);
  });
  it("attack: Cancel clears target mode", async () => {
    coarse();
    const atk: Choice = { type: "attack", action: 0, attacker: 104, target: { kind: "unit", card: 201 } };
    const view = await position([atk, { type: "end-phase" }]);
    view.players[0]!.zones.find((z) => z.name === "field")!.cards = [card(104, "F-001")];
    view.players[1]!.zones.find((z) => z.name === "field")!.cards = [card(201, "F-001")];
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await tapOn(container.querySelector("[data-card-handle='104']")!);
    await tapOn(within(sidebar()).getByRole("button", { name: "Cancel" }));
    expect(sidebar().querySelector("[data-target-panel]")).toBeNull();
    expect(onChoose).not.toHaveBeenCalled();
  });
  it("without a coarse pointer (a narrow window with a mouse) one click acts, as before", async () => {
    mockPointer(false);
    const view = await position([play, { type: "end-phase" }]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await userEvent.click(handCard(/Play/));
    expect(onChoose).toHaveBeenCalledWith(play);
  });
  it("accepts a mouse click when the device also has a coarse pointer", async () => {
    coarse();
    const view = await position([play, { type: "end-phase" }]);
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    await userEvent.click(screen.getAllByRole("button", { name: /Play/ })[0]!);
    expect(onChoose).toHaveBeenCalledWith(play);
  });
});

describe("touch: giving a resource", () => {
  const withPool: PackInfo = { ...pack, attach: { pool: "graveyard", stat: "power", bonus: 1000, max_per_unit: 5 } };
  const give: Choice = { type: "attach", action: 0, card: 106, target: 104 };
  async function board() {
    mockPointer();
    const view = await position([give, { type: "end-phase" }]);
    view.players[0]!.zones.find((z) => z.name === "field")!.cards = [card(104, "F-001")];
    view.players[0]!.zones.find((z) => z.name === "field")!.count = 1;
    const g = view.players[0]!.zones.find((z) => z.name === "graveyard")!;
    g.cards = [card(105, "F-001"), card(106, "F-002")];
    g.count = 2;
    return view;
  }
  it("a unit with a resource available has a direct Give button", async () => {
    const view = await board();
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={withPool} onChoose={onChoose} />);
    await tapOn(container.querySelector("[data-card-handle='104']")!);
    expect(onChoose).not.toHaveBeenCalled();
    await tapOn(within(sidebar()).getByRole("button", { name: /Give/ }));
    expect(onChoose).toHaveBeenCalledWith(give);
  });
  it("a resource card: tap it, press Give 1 to…, then one tap on the unit gives (single flow unchanged)", async () => {
    const view = await board();
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={withPool} onChoose={onChoose} />);
    await tapOn(container.querySelector("[data-card-handle='106']")!);
    expect(onChoose).not.toHaveBeenCalled();
    await tapOn(within(sidebar()).getByRole("button", { name: /Give 1 .*to…/ }));
    expect(sidebar().querySelector("[data-target-panel]")).not.toBeNull();
    await tapOn(container.querySelector("[data-card-handle='104']")!);
    expect(onChoose).toHaveBeenCalledTimes(1);
    expect(onChoose).toHaveBeenCalledWith(give);
  });
});

// ---- several resources to one unit ----
const rowLayout: BoardLayout = { ...layout, zones: layout.zones.map((z) => (z.zone === "graveyard" ? { ...z, col: 0, col_span: 4, draw: "row" as const, slots: 4 } : z)) };
const multiPack: PackInfo = { ...FAKE_PACK, layout: rowLayout, attach: { pool: "graveyard", stat: "power", bonus: 1000, max_per_unit: 5 } };

it.each([1, 2])("lets a touch player give up to %i rested resources by tapping the board", async (max) => {
  mockPointer();
  const view = await position(Array.from({ length: max + 1 }, (_, index) => ({ type: "mode", index })), {
    purpose: "how-many",
    options: Array.from({ length: max + 1 }, (_, index) => ({ kind: "mode", index })),
    give_rested: { target: 104, cards: [105, 106], max },
  });
  const zones = view.players[0]!.zones;
  Object.assign(zones.find((z) => z.name === "field")!, { cards: [card(104, "F-002")], count: 1 });
  Object.assign(zones.find((z) => z.name === "graveyard")!, {
    cards: [105, 106, 107].map((h) => ({ ...card(h, "F-001"), rested: h !== 107 })), count: 3,
  });
  const onGiveRested = vi.fn();
  const { container } = renderWith(<Table view={view} pack={multiPack} onChoose={vi.fn()} onGiveRested={onGiveRested} />);
  const at = (h: number) => container.querySelector(`[data-card-handle='${h}']`)!;
  expect(at(107).tagName).not.toBe("BUTTON");
  await tapOn(at(106));
  if (max === 2) {
    expect(onGiveRested).not.toHaveBeenCalled();
    await tapOn(at(105));
    await tapOn(at(104));
  }
  expect(onGiveRested).toHaveBeenCalledExactlyOnceWith(max === 1 ? [106] : [106, 105]);
});

it("lets a touch player keep a single selection and add another before attaching", async () => {
  mockPointer();
  const v = await position([0, 1, 2].map(index => ({ type: "mode", index })), {
    purpose: "how-many", options: [0, 1, 2].map(index => ({ kind: "mode", index })),
    give_rested: { target: 104, cards: [105, 106], max: 2 },
  });
  const zones = v.players[0]!.zones;
  Object.assign(zones.find(z => z.name === "field")!, { cards: [card(104, "F-002")], count: 1 });
  Object.assign(zones.find(z => z.name === "graveyard")!, {
    cards: [105, 106].map(h => ({ ...card(h, "F-001"), rested: true })), count: 2,
  });
  const onGiveRested = vi.fn();
  const { container } = renderWith(<Table view={v} pack={{ ...multiPack, game: "onepiece" }} onChoose={vi.fn()} onGiveRested={onGiveRested} />);
  const at = (h: number) => container.querySelector(`[data-card-handle='${h}']`)!;
  await tapOn(at(106));
  await tapOn(at(104));
  expect(onGiveRested).not.toHaveBeenCalled();
  await tapOn(screen.getByRole("button", { name: "Choose another" }));
  await tapOn(at(105));
  await tapOn(at(104));
  expect(onGiveRested).toHaveBeenCalledExactlyOnceWith([106, 105]);
});

/** A tiny live game: three identical resources in the pool, one unit; each attach moves one resource onto the unit and the legal list is rebuilt. */
async function multiGame(opts: { promptAfter?: number } = {}) {
  const base = await position([]);
  const fired: Choice[] = [];
  const legalFor = (pool: number[], prompt: boolean): Choice[] =>
    prompt ? [{ type: "pass" }] : [...(pool.length ? [{ type: "attach", action: 0, card: pool[0]!, target: 104 } as Choice] : []), { type: "end-phase" }];
  const make = (pool: number[], attached: number, prompt: boolean): View => {
    const v: View = structuredClone(base);
    v.players[0]!.zones.find((z) => z.name === "graveyard")!.cards = pool.map((h) => card(h, "F-001"));
    v.players[0]!.zones.find((z) => z.name === "graveyard")!.count = pool.length;
    v.players[0]!.zones.find((z) => z.name === "field")!.cards = [{ ...card(104, "F-002"), attached: Array.from({ length: attached }, (_, i) => card(900 + i, "F-001")) }];
    v.players[0]!.zones.find((z) => z.name === "field")!.count = 1;
    v.prompt = prompt ? { purpose: "respond", options: [{ kind: "pass" }] } : null;
    v.legal_choices = legalFor(pool, prompt);
    return v;
  };
  let state = { pool: [105, 106, 107], attached: 0 };
  const Harness = () => {
    const [v, setV] = useState(() => make(state.pool, state.attached, false));
    const onChoose = (c: Choice) => {
      fired.push(c);
      // a later view arrives after a tick, like the real engine
      setTimeout(() => {
        state = { pool: state.pool.slice(1), attached: state.attached + 1 };
        setV(make(state.pool, state.attached, opts.promptAfter !== undefined && fired.length >= opts.promptAfter));
      }, 0);
    };
    return <Table view={v} pack={multiPack} onChoose={onChoose} />;
  };
  return { Harness, fired };
}

describe("several resources to one unit", () => {
  const poolCard = (container: HTMLElement, h: number) => container.querySelector(`[data-card-handle='${h}']`)!;
  it("touch: tap three, then Give 3 to…, then one tap on the unit fires three attach choices in order, each from a fresh legal list", async () => {
    mockPointer();
    const { Harness, fired } = await multiGame();
    const { container } = renderWith(<Harness />);
    for (const h of [105, 106, 107]) await tapOn(poolCard(container, h));
    const sheet = () => sidebar();
    expect(sheet().querySelector("[data-pool-panel]")).not.toBeNull();
    expect(within(sheet()).getByText(/3 ×/)).toBeInTheDocument();
    await tapOn(within(sheet()).getByRole("button", { name: /Give 3 .*to…/ }));
    expect(fired).toHaveLength(0);
    await tapOn(container.querySelector("[data-card-handle='104']")!);
    await waitFor(() => expect(fired).toHaveLength(3));
    expect(fired.map((c) => (c.type === "attach" ? [c.card, c.target] : null))).toEqual([[105, 104], [106, 104], [107, 104]]);
  });
  it("touch: tapping a chosen one removes it; the stepper is bounded by 1 and the giveable count; Select all", async () => {
    mockPointer();
    const { Harness } = await multiGame();
    const { container } = renderWith(<Harness />);
    await tapOn(poolCard(container, 105));
    await tapOn(poolCard(container, 106));
    const sheet = () => sidebar();
    expect(within(sheet()).getByText(/2 ×/)).toBeInTheDocument();
    await tapOn(poolCard(container, 106));
    expect(within(sheet()).getByText(/1 ×/)).toBeInTheDocument();
    expect(within(sheet()).getByRole("button", { name: "Fewer" })).toBeDisabled();
    await tapOn(within(sheet()).getByRole("button", { name: "More" }));
    await tapOn(within(sheet()).getByRole("button", { name: "More" }));
    expect(within(sheet()).getByText(/3 ×/)).toBeInTheDocument();
    expect(within(sheet()).getByRole("button", { name: "More" })).toBeDisabled();
    await tapOn(within(sheet()).getByRole("button", { name: "Fewer" }));
    await tapOn(within(sheet()).getByRole("button", { name: /Select all/ }));
    expect(within(sheet()).getByText(/3 ×/)).toBeInTheDocument();
  });
  it("touch: from the unit's side, a stepper gives 2 in one action", async () => {
    mockPointer();
    const { Harness, fired } = await multiGame();
    const { container } = renderWith(<Harness />);
    await tapOn(container.querySelector("[data-card-handle='104']")!);
    await tapOn(within(sidebar()).getByRole("button", { name: "More" }));
    await tapOn(within(sidebar()).getByRole("button", { name: /Give 2 .*\+2000/ }));
    await waitFor(() => expect(fired).toHaveLength(2));
  });
  it("stops early when a question opens between two gives", async () => {
    mockPointer();
    const { Harness, fired } = await multiGame({ promptAfter: 1 });
    const { container } = renderWith(<Harness />);
    for (const h of [105, 106, 107]) await tapOn(poolCard(container, h));
    await tapOn(within(sidebar()).getByRole("button", { name: /Give 3 .*to…/ }));
    await tapOn(container.querySelector("[data-card-handle='104']")!);
    await waitFor(() => expect(fired).toHaveLength(1));
    await new Promise((r) => setTimeout(r, 100));
    expect(fired).toHaveLength(1);
  });
  it("desktop: shift-click adds to the selection, a click on the unit then gives all; a plain click still gives one", async () => {
    const { Harness, fired } = await multiGame();
    const { container, unmount } = renderWith(<Harness />);
    const user = userEvent.setup();
    await user.click(poolCard(container, 105));
    await user.keyboard("{Shift>}");
    await user.click(poolCard(container, 106));
    await user.keyboard("{/Shift}");
    await user.click(container.querySelector("[data-card-handle='104']")!);
    await waitFor(() => expect(fired).toHaveLength(2));
    unmount();
    const g2 = await multiGame();
    const r2 = renderWith(<g2.Harness />);
    await user.click(poolCard(r2.container, 105));
    await user.click(r2.container.querySelector("[data-card-handle='104']")!);
    await new Promise((r) => setTimeout(r, 100));
    expect(g2.fired).toHaveLength(1);
  });
});

describe("desktop: several DON!! with plain clicks, and which DON!! are lit", () => {
  const opPack: PackInfo = { ...multiPack, game: "onepiece" };
  const poolCard = (container: HTMLElement, h: number) => container.querySelector(`[data-card-handle='${h}']`)!;
  it("plain clicks add and remove DON!! with a count, then one click on the unit sends them as one run", async () => {
    const view = await position([{ type: "attach", action: 0, card: 105, target: 104 }, { type: "end-phase" }]);
    const zones = view.players[0]!.zones;
    Object.assign(zones.find((z) => z.name === "field")!, { cards: [card(104, "F-002")], count: 1 });
    Object.assign(zones.find((z) => z.name === "graveyard")!, { cards: [105, 106, 107].map((h) => card(h, "F-001")), count: 3 });
    const onChoose = vi.fn();
    const onGiveMany = vi.fn();
    const { container } = renderWith(<Table view={view} pack={opPack} onChoose={onChoose} onGiveMany={onGiveMany} />);
    const user = userEvent.setup();
    await user.click(poolCard(container, 105));
    await user.click(poolCard(container, 106));
    await user.click(poolCard(container, 107));
    expect(poolCard(container, 107)).toHaveAttribute("aria-pressed", "true");
    expect(container.querySelector(".don-selected")).toHaveTextContent("3 selected");
    expect(screen.getByRole("status")).toHaveTextContent(/3 .* selected/);
    await user.click(poolCard(container, 106));
    expect(poolCard(container, 106)).toHaveAttribute("aria-pressed", "false");
    expect(container.querySelector(".don-selected")).toHaveTextContent("2 selected");
    await user.click(container.querySelector("[data-card-handle='104']")!);
    expect(onChoose).not.toHaveBeenCalled();
    expect(onGiveMany).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ type: "attach", card: 105, target: 104 }), [{ id: "F-001", rested: false }]);
  });
  it("Escape clears the DON!! selection", async () => {
    const view = await position([{ type: "attach", action: 0, card: 105, target: 104 }, { type: "end-phase" }]);
    const zones = view.players[0]!.zones;
    Object.assign(zones.find((z) => z.name === "field")!, { cards: [card(104, "F-002")], count: 1 });
    Object.assign(zones.find((z) => z.name === "graveyard")!, { cards: [105, 106].map((h) => card(h, "F-001")), count: 2 });
    const { container } = renderWith(<Table view={view} pack={opPack} onChoose={vi.fn()} />);
    const user = userEvent.setup();
    await user.click(poolCard(container, 105));
    expect(container.querySelector(".don-selected")).not.toBeNull();
    await user.keyboard("{Escape}");
    expect(container.querySelector(".don-selected")).toBeNull();
  });
  it("a give-rested question lights the rested DON!! and dims the active ones", async () => {
    const view = await position([{ type: "mode", index: 0 }, { type: "mode", index: 1 }], {
      purpose: "how-many",
      options: [{ kind: "mode", index: 0 }, { kind: "mode", index: 1 }],
      give_rested: { target: 104, cards: [105, 106], max: 1 },
    });
    const zones = view.players[0]!.zones;
    Object.assign(zones.find((z) => z.name === "field")!, { cards: [card(104, "F-002")], count: 1 });
    Object.assign(zones.find((z) => z.name === "graveyard")!, {
      cards: [105, 106, 107].map((h) => ({ ...card(h, "F-001"), rested: h !== 107 })), count: 3,
    });
    const { container } = renderWith(<Table view={view} pack={opPack} onChoose={vi.fn()} onGiveRested={vi.fn()} />);
    const face = (h: number) => poolCard(container, h).querySelector(".card-face")!;
    expect(face(105)).toHaveClass("cf-offered");
    expect(face(105)).not.toHaveClass("cf-muted");
    expect(face(106)).toHaveClass("cf-offered");
    expect(face(107)).toHaveClass("cf-muted");
    expect(poolCard(container, 107)).toHaveAttribute("data-dimmed", "true");
  });
  it("a normal give dims the DON!! that cannot be given once one is chosen", async () => {
    const view = await position([{ type: "attach", action: 0, card: 105, target: 104 }, { type: "end-phase" }]);
    const zones = view.players[0]!.zones;
    Object.assign(zones.find((z) => z.name === "field")!, { cards: [card(104, "F-002")], count: 1 });
    Object.assign(zones.find((z) => z.name === "graveyard")!, {
      cards: [105, 106, 107].map((h) => ({ ...card(h, h === 107 ? "F-002" : "F-001"), rested: h === 107 })), count: 3,
    });
    const { container } = renderWith(<Table view={view} pack={opPack} onChoose={vi.fn()} />);
    await userEvent.click(poolCard(container, 105));
    expect(poolCard(container, 107).querySelector(".card-face")).toHaveClass("cf-muted");
    expect(poolCard(container, 106).querySelector(".card-face")).toHaveClass("cf-offered");
  });
});

describe("the counter window in the hand", () => {
  const counter: Choice = { type: "counter", card: 101 };
  const prompt: View["prompt"] = { purpose: "respond", options: [{ kind: "pass" }, { kind: "counter", card: 101, seat: 0, zone: "hand", id: "F-001", bonus: 1000 }] };
  it("shows the counter bonus, dims other hand cards, and uses the counter in one tap", async () => {
    mockPointer();
    const view = await position([{ type: "pass" }, counter], prompt);
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const badges = container.querySelectorAll("[data-counter-badge]");
    expect(badges).toHaveLength(1);
    expect(badges[0]).toHaveTextContent("+1000");
    expect(container.querySelectorAll("[data-respond]")).toHaveLength(1);
    expect(within(screen.getByRole("group", { name: /Your hand: \d+ cards/ })).getByRole("group", { name: /F-002|Ash|,/ })).toHaveAttribute("data-dimmed");
    await tapOn(container.querySelector("[data-card-handle='101']")!);
    expect(onChoose).toHaveBeenCalledExactlyOnceWith(counter);
    expect(sidebar().querySelector("[data-card-panel]")).toBeNull();
  });
  it("keeps the question available while a card is selected in the sidebar", async () => {
    mockPointer();
    const view = await position([{ type: "pass" }, counter], prompt);
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} slots={{ prompt: <div data-testid="prompt" /> }} />);
    await tapOn(container.querySelector("[data-card-handle='102']")!);
    const sheet = sidebar();
    expect(sheet.querySelector("[data-card-panel]")).toBeInTheDocument();
    expect(sheet).toContainElement(screen.getByTestId("prompt"));
  });
  it("the desktop page marks the Counter and sends it on click", async () => {
    const view = await position([{ type: "pass" }, counter], prompt);
    const onChoose = vi.fn();
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    expect(container.querySelector("[data-counter-badge]")).toHaveTextContent("+1000");
    await userEvent.click(container.querySelector("[data-card-handle='101']")!);
    expect(onChoose).toHaveBeenCalledExactlyOnceWith(counter);
  });
  it("pure helpers read the question, never a constant", async () => {
    const view = await position([{ type: "pass" }, counter], prompt);
    expect(counterBonuses(view).get(101)).toBe(1000);
    expect([...handResponses(view, pack)]).toEqual([101]);
    expect(counterOutcome(view, pack, [], 101)).toEqual({ bonus: 1000, before: null, after: null, attack: null });
    expect(counterOutcome(view, pack, [], 102)).toBeNull();
  });
});

it.each([false, true])("turns the opposing hand face up only on finished boards (shared %s)", async shared => {
  const view = await position([]);
  const piles = [
    { hand: ["F-001", "F-002"], life: [], deck: ["F-001"] },
    { hand: ["F-002", "F-001", "F-002"], life: ["F-001", "F-002"], deck: ["F-002", "F-001"] },
  ];
  const foe = view.players[1]!;
  foe.zones.find(z => z.name === "hand")!.count = 3;
  foe.zones.find(z => z.name === "deck")!.count = 2;
  foe.zones.push({ name: "life", count: 2, cards: null });
  const data = { ...pack, game: "onepiece", damage_zone: "life" };
  const base = { pack: data, view, sharedPlaymat: shared };
  const live = renderWith(<Table {...base} finalZones={piles} />);
  expect(live.container.querySelector("[data-review-id]")).toBeNull();
  if (shared) {
    const life = live.container.querySelector<HTMLElement>('[data-zone-box="1:life"] .z-card')!;
    expect(life.style.transform).toBe("rotate(90deg)");
    expect(parseFloat(life.style.height)).toBeGreaterThan(parseFloat(life.style.width));
    expect(life.querySelector(".cb")).not.toBeNull();
    expect(live.container.querySelector<HTMLElement>('[data-zone-box="1:deck"] .z-card')!.style.transform).toBe("");
  }
  live.unmount();
  for (const mode of ["finished", "replay"] as const) {
    const result = renderWith(<Table {...base} mode={mode} finalZones={piles} />);
    const hand = screen.getByRole("region", { name: "Opponent hand" });
    expect(Array.from(hand.querySelectorAll("[data-review-id]"), el => el.getAttribute("data-review-id"))).toEqual(piles[1]!.hand);
    expect(within(hand).queryByRole("img", { name: /Face-down/ })).toBeNull();
    expect(result.container.querySelector('[data-zone-box="1:deck"] [data-review-id]')).toHaveAttribute("data-review-id", "F-002");
    if (shared) expect(result.container.querySelectorAll('[data-zone-box="1:life"] [data-review-id]')[1]).toHaveAttribute("data-review-id", "F-001");
    if (shared) {
      const item = result.container.querySelector('[data-zone-box="1:life"] .review-pile')!;
      expect(item.closest<HTMLElement>(".z-card")!.style.transform).toBe("rotate(90deg)");
      expect(item.querySelector<HTMLElement>("div")!.style.transform).toBe("");
    }
    result.unmount();
  }
  const earlier = renderWith(<Table {...base} mode="replay" />);
  expect(earlier.container.querySelector("[data-review-id]")).toBeNull();
  expect(within(screen.getByRole("region", { name: "Opponent hand" })).getAllByRole("img", { name: /Face-down/ })).toHaveLength(3);
});

it("opens online Life and the original deck list only for the finished opponent", async () => {
  const view = await position([]);
  const foe = view.players[1]!;
  foe.zones.push({ name: "life", count: 2, cards: null });
  const reveal = { hand: ["F-001"], life: ["F-001", "F-002"], deck: ["F-002", "F-001"] };
  const base = { pack: { ...pack, game: "onepiece", damage_zone: "life" }, view, sharedPlaymat: true };
  for (const mode of ["live", "rewind", "replay", "finished"] as const) {
    const hidden = renderWith(<Table {...base} mode={mode} opponentReveal={mode === "finished" ? undefined : reveal} />);
    expect(hidden.container.querySelector(".review-deck-list, [data-review-id]")).toBeNull();
    hidden.unmount();
  }
  const show = vi.fn(function(this: HTMLDialogElement) { this.open = true; });
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: show });
  try {
    for (const zone of ["life", "deck"]) {
      const board = renderWith(<Table {...base} mode="finished" opponentReveal={reveal} />);
      expect(board.container.querySelector('[data-zone-box="0:deck"] button.review-deck-list')).toBeNull();
      expect(board.container.querySelector('[data-zone-box="1:deck"] [data-review-id]')).toBeNull();
      const life = board.container.querySelectorAll('[data-zone-box="1:life"] [data-review-id]');
      expect(life).toHaveLength(2);
      await userEvent.click(zone === "life" ? life[1]!.querySelector("button")! :
        screen.getByRole("button", { name: "View opponent’s deck list" }));
      const dialog = within(screen.getByRole("dialog", { name: "Opponent’s cards" }));
      expect(dialog.getByRole("button", { name: zone === "life" ? /Life.*2/ : /Deck list.*2/ })).toHaveAttribute("aria-pressed", "true");
      expect(dialog.queryByText("Top card first")).toBeNull();
      board.unmount();
    }
  } finally {
    Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
  }
});

it("pads only the perimeter and preserves the space between opposing rows", () => {
  const desktop = sharedPlaymatGeometry(1420, 830);
  const edge = (desktop.matW - desktop.halfW) / 2;
  expect(edge).toBe(5);
  expect(desktop.matH - 2 * desktop.halfH - 2 * edge).toBe(2);
  const compact = sharedPlaymatGeometry(740, 360);
  expect(compact.halfW).toBe(compact.matW);
});

it.each([false, true])("widens a full DON!! row without moving adjacent piles (flipped %s)", flip => {
  const { zones } = computeHalf(SHARED_PLAYMAT, 990, 300, flip, { "cost-area": 10 });
  const row = zones.get("cost-area")!;
  const deck = zones.get("don-deck")!;
  const leader = zones.get("leader")!;
  const width = row.rect.w;
  const origins = () => [deck, leader].map(z => z.rect.x + z.slots[0]!.box.x);
  const before = origins();
  widenDonRow(zones);
  expect(row.rect.w).toBeGreaterThan(width * 1.1);
  const [left, right] = flip ? [leader, deck] : [deck, leader];
  expect(left.rect.x + left.rect.w).toBeLessThanOrEqual(row.rect.x + .01);
  expect(row.rect.x + row.rect.w).toBeLessThanOrEqual(right.rect.x + .01);
  origins().forEach((x, i) => expect(x).toBeCloseTo(before[i]!));
  for (const active of [10, 6, 0]) {
    const cards = Array.from({ length: 10 }, (_, i) => ({ rested: i >= active }));
    const prints = donSlots(row, cards).map((s, i) => visualRect(s, cards[i]!.rested, true)).sort((a, b) => a.x - b.x);
    for (const [i, print] of prints.entries()) {
      const start = prints[i - 1];
      const end = prints[i + 1];
      const visible = Math.min(print.x + print.w, end?.x ?? row.rect.w) - Math.max(print.x, start ? start.x + start.w : 0);
      expect(visible).toBeGreaterThan(24);
    }
  }
});

it.each([false, true])("keeps all four outer piles flush with the same inset (flipped %s)", flip => {
  for (const [width, height] of [[628, 348], [1268, 745], [1440, 850], [3440, 1300]] as const) {
    const page = sharedPlaymatGeometry(width, height);
    const w = page.halfW - 2 * SHARED_HALF_PAD - 2;
    for (const n of [0, 1, 5, 8]) {
      const { zones } = computeHalf(SHARED_PLAYMAT, w, page.halfH - 2 * SHARED_HALF_PAD - 2, flip,
        { life: n, deck: n, trash: n, "don-deck": n });
      widenDonRow(zones);
      for (const name of ["life", "don-deck", "deck", "trash"]) {
        const zone = zones.get(name)!;
        const left = (name === "life" || name === "don-deck") !== flip;
        const edge = ({ x, w: span }: { x: number; w: number }) =>
          left ? zone.rect.x + x : w - zone.rect.x - x - span;
        expect(edge(zone.frame)).toBeCloseTo(0);
        for (const slot of zone.slots) {
          expect(edge(slot.box)).toBeCloseTo(2);
          expect(slot.box.h).toBeCloseTo(name === "life" ? page.cw : page.ch);
        }
      }
    }
  }
});
