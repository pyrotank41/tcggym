import testDon from "../../../../tests/fixtures/onepiece/test-cards/cards/test/TC-DON.json";
import { tide } from "../prints/tide.ts";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type Choice, type PackInfo, type PackSource, type PrivatePackListing, type View } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { PreviewContext } from "./Preview.tsx";
import { Table } from "./Table.tsx";
import { TurnLine } from "./Banner.tsx";
import { renderApp, renderWith } from "../test/helpers.tsx";

// A One Piece-shaped pack description (no engine needed: the interface only reads these names). No official card is named here.
const op: PackInfo = {
  ...FAKE_PACK,
  pack_id: "onepiece-ruleset",
  game: "onepiece",
  stats: ["cost", "power", "counter", "life"],
  zones: [
    { name: "deck", visibility: "hidden", capacity: null },
    { name: "hand", visibility: "owner", capacity: null },
    { name: "trash", visibility: "public", capacity: null },
    { name: "life", visibility: "hidden", capacity: null },
    { name: "leader", visibility: "public", capacity: null },
    { name: "character", visibility: "public", capacity: 5 },
    { name: "stage", visibility: "public", capacity: 1 },
    { name: "don-deck", visibility: "hidden", capacity: null },
    { name: "cost-area", visibility: "public", capacity: null },
  ],
  counters: [],
  roles: { library: "deck", hand: "hand", trash: "trash", board: "character", primary_unit: "leader", resource_deck: "don-deck", support_zone: "stage" },
  kinds: [
    { name: "leader", play_to: "leader" },
    { name: "character", play_to: "character" },
    { name: "event", play_to: "trash" },
    { name: "stage", play_to: "stage" },
    { name: "don", play_to: "cost-area" },
  ],
  phases: ["start", "refresh", "draw", "don", "main", "end"],
  damage_zone: "life",
  replace_on_play: "trash",
  attach: { pool: "cost-area", stat: "power", bonus: 1000, max_per_unit: 10, owner_turn_only: true },
  cards: [
    { ...FAKE_PACK.cards[0]!, id: "T-L", name: "Test Leader", kind: "leader", stats: { power: 5000, life: 5 }, text: "Leader." },
    { ...FAKE_PACK.cards[0]!, id: "T-S", name: "Test Stage", kind: "stage", stats: { cost: 2 }, text: "Activate: tire this stage.",
      effects: [{ trigger: "activate", optional: false, cost: { counter: "", amount: 1, kind: "tire-self" }, once: null }] },
    { ...FAKE_PACK.cards[0]!, id: "T-C", name: "Test Character", kind: "character", stats: { cost: 2, power: 3000 }, text: "Vanilla." },
  ],
};

const empty = (name: string) => ({ name, count: 0, cards: [] as never[] });
const zones = (over: Record<string, unknown> = {}) => ["deck", "hand", "trash", "life", "leader", "character", "stage", "don-deck", "cost-area"].map((n) => ({ ...empty(n), ...(over[n] as object) }));
const card = (handle: number, id: string, extra: Record<string, unknown> = {}) => ({ handle, id, rested: false, mods: [], ...extra });

function view(legal: Choice[] = []): View {
  return {
    viewer: 0,
    turn: 5,
    active: 0,
    phase: "main",
    decision_maker: 0,
    result: null,
    players: [
      {
        seat: 0,
        alive: true,
        counters: [],
        zones: zones({
          hand: { count: 1, cards: [card(11, "T-C")] },
          leader: { count: 1, cards: [card(1, "T-L", { effective: [{ stat: "power", amount: 5000 }], flags: [] })] },
          character: { count: 1, cards: [card(10, "T-C", { entered: 3, effective: [{ stat: "power", amount: 3000 }], flags: [] })] },
          stage: { count: 1, cards: [card(12, "T-S", { effective: [], flags: [] })] },
          "cost-area": { count: 3, cards: [card(20, "don"), card(21, "don"), card(22, "don", { rested: true })] },
          "don-deck": { count: 7, cards: null },
          life: { count: 5, cards: null },
          deck: { count: 30, cards: null },
        }),
      },
      {
        seat: 1,
        alive: true,
        counters: [],
        zones: zones({ hand: { count: 4, cards: null }, leader: { count: 1, cards: [card(2, "T-L", { flags: [] })] }, life: { count: 5, cards: null }, deck: { count: 30, cards: null }, "cost-area": { count: 1, cards: [card(30, "don")] } }),
      },
    ],
    prompt: null,
    legal_choices: legal,
  };
}

describe("the table of a game with a leader, a stage and DON-style resources", () => {
  it("shows the stage area and how many resource cards are ready and tired", () => {
    renderWith(<Table view={view()} pack={op} />);
    const mine = screen.getByRole("region", { name: "Your side" });
    expect(within(mine).getByRole("group", { name: "Your stage (stage)" })).toBeInTheDocument();
    expect(within(mine).getByLabelText("cost-area: 2 ready, 1 rested")).toBeInTheDocument();
    expect(within(mine).getByText("Test Stage")).toBeInTheDocument();
    // the stage is not listed among the "other zones" a second time
    const other = within(mine).getByRole("group", { name: "You other zones" });
    expect(within(other).queryByText("stage")).toBeNull();
  });

  it("lets the player start the stage's ability from its own button", async () => {
    const activate: Choice = { type: "activate", card: 12, effect: 0 };
    const onChoose = vi.fn();
    renderWith(<Table view={view([activate])} pack={op} onChoose={onChoose} />);
    await userEvent.click(screen.getByRole("button", { name: /Activate/ }));
    expect(onChoose).toHaveBeenCalledWith(activate);
  });
});

describe("the private pack entry on the home screen", () => {
  class WithPrivate extends FakeClient {
    override async loadPack(source: PackSource) {
      if (source.kind === "private") return { ...op, title: "One Piece (private pack)", official_rules: true };
      return super.loadPack(source);
    }
    override async listPrivatePacks(): Promise<PrivatePackListing[]> {
      return [{ name: "example-pack", game: "onepiece", title: "One Piece (private pack)" }];
    }
  }
  it("is shown only when the app found a private pack", async () => {
    renderApp({ client: new WithPrivate() });
    expect(await screen.findByRole("button", { name: "One Piece (private pack)" })).toBeInTheDocument();
  });
  it("is not shown otherwise", async () => {
    renderApp();
    await screen.findByRole("button", { name: "Test game" });
    expect(screen.queryByRole("button", { name: "One Piece (private pack)" })).toBeNull();
  });
  it("shows a hint about where private packs go only when none was found, without any path", async () => {
    renderApp();
    const hint = await screen.findByTestId("private-pack-hint");
    expect(hint.textContent).toMatch(/private-packs/);
    expect(hint.textContent).toMatch(/data folder/);
    expect(hint.textContent).not.toMatch(/\/Users\/|C:\\/);
  });
  it("hides the hint once a private pack is found", async () => {
    renderApp({ client: new WithPrivate() });
    await screen.findByRole("button", { name: "One Piece (private pack)" });
    expect(screen.queryByTestId("private-pack-hint")).toBeNull();
  });
});

describe("giving a ready DON to the Leader on a later turn", () => {
  const layout = {
    layout_version: 1,
    sidebars: { left: ["hand"], right: ["session", "preview", "prompt", "controls"] },
    columns: [1.1, 2.6, 1.5, 1.5, 2.6, 1.1],
    rows: [1.3, 1.45, 1.1],
    zones: [
      { zone: "life", col: 0, row: 0, row_span: 2, draw: "stack", orientation: "sideways", card_size: 0.85, overlap: 0.8 },
      { zone: "character", col: 1, row: 0, col_span: 5, draw: "row", slots: 5, attached: "under", label: false },
      { zone: "leader", col: 2, row: 1, draw: "pile", attached: "under" },
      { zone: "stage", col: 3, row: 1, draw: "pile" },
      { zone: "deck", col: 5, row: 1, draw: "pile" },
      { zone: "don-deck", col: 0, row: 2, draw: "pile" },
      { zone: "cost-area", col: 1, row: 2, col_span: 4, draw: "row", slots: 10, overlap: 0.5, rest: "rotate", label: false },
      { zone: "trash", col: 5, row: 2, draw: "pile" },
    ],
  } as unknown as PackInfo["layout"];
  const pack: PackInfo = { ...op, layout, attach: { ...op.attach!, from_ready: true } as PackInfo["attach"] };
  const give: Choice = { type: "attach", action: 0, card: 20, target: 1 };

  it.each(["live", "replay"] as const)("uses the test pack’s DON!! front and sleeve in %s play", mode => {
    const position = view();
    const zones = position.players[0]!.zones;
    const don = { ...FAKE_PACK.cards[0]!, ...testDon };
    const testPack = { ...pack, cards: [...pack.cards, don] };
    Object.assign(zones.find(z => z.name === "don-deck")!, { count: 1, cards: [card(29, don.id)] });
    Object.assign(zones.find(z => z.name === "cost-area")!, { count: 2, cards: [card(20, don.id), card(21, don.id, { rested: true })] });
    Object.assign(zones.find(z => z.name === "leader")!.cards![0]!, { attached: [card(22, don.id)] });
    const { container } = renderWith(<Table view={position} pack={testPack} sharedPlaymat mode={mode} onChoose={vi.fn()} />);
    const deck = container.querySelector('[data-card-handle="29"]')!;
    expect(deck.querySelector(".cb img")).toHaveAttribute("src", tide.donPrint);
    expect(deck.querySelector("[data-don-front]")).toBeNull();
    expect(container.querySelectorAll('[data-zone-box="0:cost-area"] [data-don-front]')).toHaveLength(2);
    expect(container.querySelector('[data-attached-under="1"] [data-don-front]')).toHaveTextContent("+1000");
    expect(container.querySelector('.z-badge[aria-label="1 attached"]')).toHaveTextContent("1");
    const fan = container.querySelector(".shared-opp-hand")!;
    expect(fan.querySelectorAll(".hand-slot .cb")).toHaveLength(4);
    expect(Number(fan.getAttribute("data-card-h"))).toBeLessThanOrEqual(
      Number(container.querySelector(".shared-own-hand")!.getAttribute("data-card-h")) / 2);
  });

  it("selects a DON!! in place without sending it to the preview or reader", async () => {
    const preview = vi.fn();
    const user = userEvent.setup();
    const { container } = renderWith(<PreviewContext.Provider value={preview}>
      <Table view={view([give])} pack={pack} onChoose={vi.fn()} />
    </PreviewContext.Provider>);
    const don = container.querySelector('[data-card-handle="20"]')!;
    await user.hover(don);
    await user.click(don);
    expect(preview).not.toHaveBeenCalled();
    expect(don).toHaveAttribute("aria-pressed", "true");
    expect(don.querySelector(".sel-check")).not.toBeNull();
    await user.keyboard("z");
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(don);
    expect(don).toHaveAttribute("aria-pressed", "false");
    expect(don.querySelector(".sel-check")).toBeNull();
  });

  it("shows each visible cost area's active DON!! without inferring hidden cards", () => {
    const position = view();
    const { unmount } = renderWith(<Table view={position} pack={pack} />);
    expect(screen.getByText("3 DON!! · 2 active")).toBeInTheDocument();
    expect(screen.getByText("1 DON!! · 1 active")).toBeInTheDocument();
    unmount();
    position.players[1]!.zones.find(zone => zone.name === "cost-area")!.cards = null;
    renderWith(<Table view={position} pack={pack} />);
    expect(screen.getAllByText(/DON!! · .* active/)).toHaveLength(1);
  });

  it("keeps the phase, program version and selection instruction in the right bar", async () => {
    const position = view([give, { type: "end-phase" }]);
    renderWith(<Table view={position} pack={pack} onChoose={vi.fn()}
      turn={<TurnLine view={position} pack={pack} status="Program · test-version" canAct />} />);
    const bar = within(screen.getByLabelText("Right bar"));
    expect(bar.getByText("Your turn")).toBeInTheDocument();
    expect(bar.getByText("main")).toHaveAttribute("aria-current", "step");
    expect(bar.getByText("Program · test-version")).toBeInTheDocument();
    await userEvent.click(screen.getAllByRole("button", { name: /Give .* to a unit/ })[0]!);
    expect(bar.getByText(/Choose a unit to give/)).toBeInTheDocument();
  });

  it("click a ready DON, then the Leader: sends the attach choice", async () => {
    const onChoose = vi.fn();
    renderWith(<Table view={view([give, { type: "attack", action: 2, attacker: 1, target: { kind: "player", seat: 1 } }, { type: "end-phase" }])} pack={pack} onChoose={onChoose} />);
    const mine = within(screen.getByRole("region", { name: "Your side" }));
    const don = mine.getAllByRole("button", { name: /Give .* to a unit/ });
    expect(don.length).toBeGreaterThan(0);
    await userEvent.click(don[don.length - 1]!);
    const leader = mine.getAllByRole("button", { name: /Attach|Give|DON|Test Leader/ }).filter((b) => b.closest("[data-zone='leader']"));
    expect(leader.length).toBeGreaterThan(0);
    await userEvent.click(leader[0]!);
    expect(onChoose).toHaveBeenCalledWith(give);
  });

  it("also works with role names from older bridges", async () => {
    const { primary_unit: leaderZone, support_zone: stage, resource_deck: resources, ...rest } = op.roles;
    const legacy: PackInfo = { ...pack, roles: { ...rest, leader: leaderZone, stage, resources } };
    const onChoose = vi.fn();
    renderWith(<Table view={view([give, { type: "attack", action: 2, attacker: 1, target: { kind: "player", seat: 1 } }, { type: "end-phase" }])} pack={legacy} onChoose={onChoose} />);
    const mine = within(screen.getByRole("region", { name: "Your side" }));
    const don = mine.getAllByRole("button", { name: /Give .* to a unit/ });
    await userEvent.click(don[don.length - 1]!);
    const leader = mine.getAllByRole("button", { name: /Attach|Give|DON|Test Leader/ }).filter((b) => b.closest("[data-zone='leader']"));
    expect(leader.length).toBeGreaterThan(0);
    await userEvent.click(leader[0]!);
    expect(onChoose).toHaveBeenCalledWith(give);
  });

  it("the Leader's own +DON button also sends the attach choice", async () => {
    const onChoose = vi.fn();
    renderWith(<Table view={view([give, { type: "end-phase" }])} pack={pack} onChoose={onChoose} />);
    const mine = within(screen.getByRole("region", { name: "Your side" }));
    const btn = mine.getAllByRole("button").find((b) => b.closest("[data-unit-buttons='1']"));
    expect(btn).toBeTruthy();
    await userEvent.click(btn!);
    expect(onChoose).toHaveBeenCalledWith(give);
  });

  it("widens the button row of a unit that has both a give button and an ability button, so \"+ DON!!\" is not cut off", () => {
    const withAbility: PackInfo = {
      ...pack,
      cards: pack.cards.map((c) => (c.id === "T-L" ? { ...c, effects: [{ trigger: "activate", optional: false, cost: { counter: "", amount: 0, kind: "" }, once: "turn" }] } : c)) as PackInfo["cards"],
    };
    const { container } = renderWith(<Table view={view([give, { type: "activate", card: 1, effect: 0 }, { type: "end-phase" }])} pack={withAbility} onChoose={vi.fn()} />);
    const row = container.querySelector("[data-unit-buttons='1']") as HTMLElement;
    expect(within(row).getAllByRole("button")).toHaveLength(2);
    expect(parseFloat(row.style.width)).toBeGreaterThanOrEqual(128);
    const single = renderWith(<Table view={view([give, { type: "end-phase" }])} pack={pack} onChoose={vi.fn()} />);
    expect(single.container.querySelector("[data-unit-buttons='1']")).toBeTruthy();
  });

  it("says why nothing can be given when every DON is tired", () => {
    const tired = view([{ type: "end-phase" }]);
    tired.players[0]!.zones.find((z) => z.name === "cost-area")!.cards = [card(20, "don", { rested: true }), card(21, "don", { rested: true })] as never;
    renderWith(<Table view={tired} pack={pack} onChoose={vi.fn()} />);
    expect(screen.getByTestId("pool-spent")).toHaveTextContent("All your cost area cards are used this turn");
  });
  it("does not show the hint while a DON can be given", () => {
    renderWith(<Table view={view([give, { type: "end-phase" }])} pack={pack} onChoose={vi.fn()} />);
    expect(screen.queryByTestId("pool-spent")).toBeNull();
  });
});
