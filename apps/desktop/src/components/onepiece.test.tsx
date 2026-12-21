import { ServicesProvider } from "../app/context.tsx";
import { PaymentPanel, useDonPayment } from "./DonPayment.tsx";
import boardLayout from "../../../../tests/fixtures/onepiece/ruleset/layout.json";
import testDon from "../../../../tests/fixtures/onepiece/test-cards/cards/test/TC-DON.json";
import { tide } from "../prints/tide.ts";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type BoardLayout, type Choice, type PackInfo, type PackSource, type PrivatePackListing, type View } from "@tcggym/engine-client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PreviewContext } from "./Preview.tsx";
import { Table } from "./Table.tsx";
import { DonPrint } from "./DonFront.tsx";
import { TurnLine } from "./Banner.tsx";
import { PromptPanel } from "./PromptPanel.tsx";
import { boardPromptChoices } from "../lib/reach.ts";
import { renderApp, renderWith } from "../test/helpers.tsx";

// A One Piece-shaped pack description (no engine needed: the interface only reads these names). No official card is named here.
const op: PackInfo = {
  ...FAKE_PACK,
  pack_id: "onepiece-ruleset",
  life_tiebreaks: true, game: "onepiece",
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
  it("is hidden until Advanced is on and hides again when switched off", async () => {
    const app = renderApp({ client: new WithPrivate() });
    await screen.findByRole("button", { name: "Test game" });
    expect(screen.queryByRole("button", { name: "One Piece (private pack)" })).toBeNull();
    act(() => app.services.settings.getState().set({ advanced: true }));
    expect(await screen.findByRole("button", { name: "One Piece (private pack)" })).toBeInTheDocument();
    act(() => app.services.settings.getState().set({ advanced: false }));
    expect(screen.queryByRole("button", { name: "One Piece (private pack)" })).toBeNull();
  });
  it("is not shown otherwise", async () => {
    renderApp();
    await screen.findByRole("button", { name: "Test game" });
    expect(screen.queryByRole("button", { name: "One Piece (private pack)" })).toBeNull();
  });
  it("no longer shows the developer hint about where private packs go", async () => {
    renderApp();
    await screen.findByRole("button", { name: "Test game" });
    expect(screen.queryByTestId("private-pack-hint")).toBeNull();
    expect(document.body.textContent).not.toMatch(/private-packs/);
  });
  it("hides the hint once a private pack is found", async () => {
    const app = renderApp({ client: new WithPrivate() });
    await screen.findByRole("button", { name: "Test game" });
    expect(screen.queryByRole("button", { name: "One Piece (private pack)" })).toBeNull();
    act(() => app.services.settings.getState().set({ advanced: true }));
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

  it.each(["live", "replay"] as const)("paints top and bottom face-up Life cards on the correct ends in %s", mode => {
    const position = view();
    for (const player of position.players) {
      const life = player.zones.find(z => z.name === "life")!;
      life.face_up = [{ pos: 0, card: card(80 + player.seat, "F-001") },
        { pos: 4, card: card(90 + player.seat, "F-002") }];
    }
    const { container } = renderWith(<Table view={position} pack={pack} sharedPlaymat mode={mode} onChoose={vi.fn()} />);
    for (const seat of [0, 1]) {
      const pile = container.querySelector(`[data-zone-box="${seat}:life"]`)!;
      expect(pile.querySelector(`[data-slot-index="4"] [data-card-handle="${80 + seat}"]`)).not.toBeNull();
      expect(pile.querySelector(`[data-slot-index="0"] [data-card-handle="${90 + seat}"]`)).not.toBeNull();
    }
  });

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
    const own = container.querySelector(".shared-own-hand")!;
    expect(fan.getAttribute("data-card-h")).toBe(own.getAttribute("data-card-h"));
    expect(fan.getAttribute("data-card-w")).toBe(own.getAttribute("data-card-w"));
    for (const print of container.querySelectorAll<HTMLElement>(".z-card, .z-behind, .hand-slot")) {
      expect(parseFloat(print.style.height)).toBeCloseTo(Number(own.getAttribute("data-card-h")));
      expect(parseFloat(print.style.width)).toBeCloseTo(Number(own.getAttribute("data-card-w")));
    }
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

  describe("a format's Double DON!! (a variant DON!! card of an invented test format)", () => {
    const plainDon = { ...FAKE_PACK.cards[0]!, id: "don", name: "DON!!", kind: "don", stats: {}, colors: [], traits: [], text: "A resource card." };
    const double = { ...plainDon, id: "TX-DOUBLE", name: "Double DON!!", text: "Invented test variant.", attach_bonus: 2000, supplied_by: "double-test", resource_first: true };
    const dpack: PackInfo = { ...pack, cards: [...pack.cards, plainDon, double] };
    const giveDouble: Choice = { type: "attach", action: 0, card: 23, target: 1 };
    const withDouble = (legal: Choice[]) => {
      const position = view(legal);
      const cost = position.players[0]!.zones.find(z => z.name === "cost-area")!;
      Object.assign(cost, { count: 4, cards: [card(23, "TX-DOUBLE"), ...cost.cards!] });
      return position;
    };

    it("hides the placeholder under Double DON!! and keeps plain counts separate", () => {
      const { container } = renderWith(<Table view={withDouble([])} pack={dpack} />);
      const spot = container.querySelector('[data-zone-box="0:cost-area"] [data-double-spot]');
      expect(spot).toBeNull();
      expect(container.querySelector('[data-card-handle="23"] [data-don-double]')).toHaveTextContent("+2000");
      expect(container.querySelector('[data-card-handle="20"] [data-don-double]')).toBeNull();
      expect(container.querySelector('[data-card-handle="20"] [data-don-front]')).toHaveTextContent("+1000");
      expect(screen.getByText(/^3 DON!! · 2 active/)).toHaveTextContent("3 DON!! · 2 active · Double active");
      // The opponent (no Double anywhere in view) has no spot.
      expect(container.querySelector('[data-zone-box="1:cost-area"] [data-double-spot]')).toBeNull();
    });

    it("draws the player's DON!! print in a red frame with its own +2000, for every print", () => {
      for (const design of ["ink", "dusk", "data:image/jpeg;base64,AA=="] as const) {
        const { container, unmount } = render(<><DonPrint design={design} bonus={2000} double /><DonPrint design={design} /></>);
        const [double, plain] = [...container.querySelectorAll("svg[data-don-front]")] as SVGElement[];
        expect(double).toHaveAttribute("aria-label", "Double DON!! · Your Turn +2000");
        expect(double!.querySelector("rect")).toHaveAttribute("fill", "var(--double-don-red)");
        expect(double!.querySelector("[data-don-double-frame]")).not.toBeNull();
        expect(double).toHaveTextContent("+2000");
        expect(double).not.toHaveTextContent("DOUBLE");
        // The same print as the plain DON!!: only the frame and the bonus differ.
        expect(double!.querySelectorAll("path, image").length).toBe(plain!.querySelectorAll("path, image").length);
        expect(plain!.querySelector("rect")).not.toHaveAttribute("fill");
        expect(plain!.querySelector("[data-don-double-frame]")).toBeNull();
        expect(plain).toHaveTextContent("+1000");
        unmount();
      }
    });

    it("shows an empty spot and a Double next tag while it is in the DON!! deck, and marks it where it is given", () => {
      const position = view();
      Object.assign(position.players[0]!.zones.find(z => z.name === "don-deck")!, { count: 2, cards: [card(28, "don"), card(29, "TX-DOUBLE")] });
      const { container, unmount } = renderWith(<Table view={position} pack={dpack} />);
      expect(container.querySelector('[data-zone-box="0:cost-area"] [data-double-spot]')).toHaveAttribute("data-double-spot", "empty");
      expect(container.querySelector('[data-zone-box="0:don-deck"]')).toHaveTextContent("Double next");
      unmount();
      const given = view();
      Object.assign(given.players[0]!.zones.find(z => z.name === "leader")!.cards![0]!, { attached: [card(24, "don"), card(25, "TX-DOUBLE")] });
      const again = renderWith(<Table view={given} pack={dpack} />);
      expect(again.container.querySelectorAll('[data-attached-under="1"]')).toHaveLength(2);
      expect(again.container.querySelector('[data-double-attached="1"]')).toHaveTextContent("+2000");
      expect(again.container.querySelector('[data-zone-box="0:cost-area"] [data-double-spot]')).toHaveAttribute("data-double-spot", "empty");
    });

    it("is never given by default: a plain DON!! click gives a plain DON!!, the Leader's button asks which", async () => {
      const onChoose = vi.fn();
      const { container } = renderWith(<Table view={withDouble([give, giveDouble, { type: "end-phase" }])} pack={dpack} onChoose={onChoose} />);
      const mine = within(screen.getByRole("region", { name: "Your side" }));
      await userEvent.click(container.querySelector('[data-card-handle="21"]')!);
      const leader = mine.getAllByRole("button", { name: /Attach|Give|DON|Test Leader/ }).filter((b) => b.closest("[data-zone='leader']"));
      await userEvent.click(leader[0]!);
      expect(onChoose).toHaveBeenCalledWith(give);
      onChoose.mockClear();
      const plus = mine.getAllByRole("button").find((b) => b.closest("[data-unit-buttons='1']"))!;
      expect(plus).toHaveTextContent("+ DON!!");
      await userEvent.click(plus);
      expect(onChoose).not.toHaveBeenCalled();
      expect(screen.getByRole("menuitem", { name: /Attach DON!! to Test Leader \(\+1000 power\)/ })).toBeInTheDocument();
      await userEvent.click(screen.getByRole("menuitem", { name: /Attach Double DON!! to Test Leader \(\+2000 power\)/ }));
      expect(onChoose).toHaveBeenCalledWith(giveDouble);
    });

    it("gives both cost areas the spot from the start when the game's format has the variant, and none when it has not", () => {
      const formats = [{ id: "double-test", version: "t", banned: [], beta: true, resource_variants: [{ card: "TX-DOUBLE", kind: "don", copies: 1 }] },
        { id: "plain-test", version: "t", banned: [] }];
      const fpack: PackInfo = { ...dpack, formats };
      const { container, unmount } = renderWith(<Table view={view()} pack={fpack} format="double-test" />);
      for (const seat of [0, 1]) expect(container.querySelector(`[data-zone-box="${seat}:cost-area"] [data-double-spot]`)).toHaveAttribute("data-double-spot", "empty");
      unmount();
      const plain = renderWith(<Table view={withDouble([])} pack={fpack} format="plain-test" />);
      expect(plain.container.querySelector("[data-double-spot]")).toBeNull();
      plain.unmount();
      // An unknown format falls back to what is in view.
      const rested = withDouble([]);
      rested.players[0]!.zones.find(z => z.name === "cost-area")!.cards!.find(c => c.handle === 23)!.rested = true;
      const unknown = renderWith(<Table view={rested} pack={fpack} format="not-in-pack" />);
      expect(unknown.container.querySelector('[data-zone-box="0:cost-area"] [data-double-spot]')).toBeNull();
      expect(unknown.container.querySelector('[data-zone-box="1:cost-area"] [data-double-spot]')).toBeNull();
    });

    it.each([[2, 20], [2, 23], [1, 23], [1, 20]])("selects %i DON!! on the mat and pays on the last selection (answer %i)", async (cost, answer) => {
      const position = withDouble([{ type: "select", card: 23 }, { type: "select", card: 20 }]);
      const eligible = [23, 20, 21];
      const pool = position.players[0]!.zones.find(z => z.name === "cost-area")!.cards!;
      pool.slice(0, cost).forEach(c => { c.rested = true; });
      position.prompt = { purpose: "resource-pick", resource_pick: { kind: "rest", owner: 0, left: cost, payment_cards: eligible }, options: [
        { kind: "card", card: 23, seat: 0, zone: "cost-area", id: "TX-DOUBLE" }, { kind: "card", card: 20, seat: 0, zone: "cost-area", id: "don" }] };
      const onChoose = vi.fn();
      function Board() {
        const payment = useDonPayment(position, dpack, onChoose);
        return <Table sharedPlaymat view={position} pack={dpack} onChoose={onChoose} payment={payment}
          slots={{ prompt: payment && <PaymentPanel payment={payment} disabled={false} /> }} />;
      }
      const { container } = renderWith(<Board />);
      const user = userEvent.setup();
      const at = (h: number) => container.querySelector<HTMLElement>(`[data-card-handle="${h}"]`)!;
      expect(screen.queryByRole("button", { name: "Pay" })).toBeNull();
      expect(container.querySelector('[data-zone-box="0:cost-area"] [data-double-spot]')).toBeNull();
      expect(at(22)).toHaveAttribute("data-dimmed", "true");
      expect(at(22).closest(".z-item")).toHaveAttribute("data-rested");
      for (const h of eligible) expect(at(h).closest(".z-item")).not.toHaveAttribute("data-rested");
      if (cost === 2) {
        await user.click(at(21));
        expect(at(21)).toHaveAttribute("aria-pressed", "true");
        expect(at(21).querySelector(".sel-check")).toBeVisible();
        await user.keyboard("{Escape}");
        expect(at(21)).toHaveAttribute("aria-pressed", "false");
        await user.click(at(23));
        expect(at(23)).toHaveAttribute("aria-pressed", "true");
        await user.click(at(23));
        expect(at(23)).toHaveAttribute("aria-pressed", "false");
        await user.click(at(23));
        await user.click(screen.getByRole("button", { name: "Clear" }));
        await user.click(at(21));
      }
      expect(onChoose).not.toHaveBeenCalled();
      const last = at(answer === 23 ? 23 : cost === 1 ? 21 : 20);
      if (cost === 1) await user.click(last);
      else {
        last.focus();
        await user.keyboard(" ");
      }
      expect(onChoose).toHaveBeenCalledExactlyOnceWith({ type: "select", card: answer });
      expect(pool[0]!.rested).toBe(true);
    });

    it("asks a resource-pick question with each different DON!! face", async () => {
      const position = withDouble([{ type: "select", card: 23 }, { type: "select", card: 20 }]);
      position.prompt = { purpose: "resource-pick", resource_pick: { kind: "rest", owner: 0, left: 2 }, options: [
        { kind: "card", card: 23, seat: 0, zone: "cost-area", id: "TX-DOUBLE" }, { kind: "card", card: 20, seat: 0, zone: "cost-area", id: "don" }] };
      const onChoose = vi.fn();
      renderWith(<PromptPanel view={position} pack={dpack} pending={[]} onChoose={onChoose} onTable={boardPromptChoices(position, dpack)} />);
      expect(screen.getByRole("heading", { name: "Which DON!! is rested? (2 more)" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Choose DON!!" })).toBeInTheDocument();
      const doubleButton = screen.getByRole("button", { name: "Choose Double DON!!" });
      expect(doubleButton).toHaveTextContent("+2000");
      await userEvent.click(doubleButton);
      expect(onChoose).toHaveBeenCalledWith({ type: "select", card: 23 });
    });
  });

  it("keeps a visible search result from being submitted through the playmat", async () => {
    const position = view([{ type: "select", card: 10 }]);
    position.prompt = { purpose: "search", options: [
      { kind: "card", card: 10, id: "T-C", seat: 0, zone: "character" },
    ] };
    const choose = vi.fn();
    const { container } = renderWith(<Table view={position} pack={pack} sharedPlaymat onChoose={choose} />);
    const visible = container.querySelector('[data-card-handle="10"]')!;
    await userEvent.click(visible);
    expect(choose).not.toHaveBeenCalled();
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

describe("public trash", () => {
  beforeEach(() => {
    Object.defineProperties(HTMLDialogElement.prototype, {
      showModal: { configurable: true, value(this: HTMLDialogElement) { this.open = true; } },
      close: { configurable: true, value(this: HTMLDialogElement) { this.open = false; this.dispatchEvent(new Event("close")); } },
    });
  });
  afterEach(() => {
    Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
    Reflect.deleteProperty(HTMLDialogElement.prototype, "close");
  });

  it.each([0, 1])("opens seat %i’s full pile in order without making a move", async (seat) => {
    const v = view();
    const pile = v.players[seat]!.zones.find(z => z.name === "trash")!;
    Object.assign(pile, { count: 3, cards: [card(31, "T-L"), card(32, "T-S"), card(33, "T-C")] });
    const onChoose = vi.fn();
    const user = userEvent.setup();
    const { container } = renderWith(<Table view={v} pack={{ ...op, layout: boardLayout as BoardLayout }} sharedPlaymat onChoose={onChoose} />);
    await user.click(container.querySelector('[data-card-handle="33"]')!);
    const dialog = within(screen.getByRole("dialog", { name: seat ? "Opponent’s trash" : "Your trash" }));
    expect(dialog.getAllByRole("button", { name: /^\d+\./ }).map(b => b.getAttribute("aria-label")))
      .toEqual(["1. Test Character", "2. Test Stage", "3. Test Leader"]);
    await user.click(dialog.getByRole("button", { name: "2. Test Stage" }));
    expect(dialog.getByRole("heading", { name: "Test Stage" })).toBeInTheDocument();
    expect(dialog.queryByText(/Deck|Hand|Life/)).toBeNull();
    await user.click(dialog.getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(onChoose).not.toHaveBeenCalled();
  });

  it("keeps a legal top-card choice separate from opening the pile by its count", async () => {
    const choice: Choice = { type: "select", card: 32 };
    const v = view([choice]);
    const pile = v.players[0]!.zones.find(z => z.name === "trash")!;
    Object.assign(pile, { count: 2, cards: [card(31, "T-C"), card(32, "T-S")] });
    const onChoose = vi.fn();
    const user = userEvent.setup();
    const { container } = renderWith(<Table view={v} pack={{ ...op, layout: boardLayout as BoardLayout }} onChoose={onChoose} />);
    await user.click(screen.getByRole("button", { name: "View your trash" }));
    expect(onChoose).not.toHaveBeenCalled();
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Close" }));
    await user.click(container.querySelector('[data-card-handle="32"]')!);
    expect(onChoose).toHaveBeenCalledExactlyOnceWith(choice);
  });

  it("does not offer inspection for a private pile or missing cards", () => {
    const v = view();
    const pile = v.players[0]!.zones.find(z => z.name === "trash")!;
    Object.assign(pile, { count: 2, cards: [card(31, "T-C"), card(32, "T-S")] });
    const pack = { ...op, layout: boardLayout as BoardLayout };
    const { unmount } = renderWith(<Table view={v} pack={{ ...pack, zones: pack.zones.map(z =>
      z.name === "trash" ? { ...z, visibility: "owner" } : z) }} />);
    expect(screen.queryByRole("button", { name: /View your trash/ })).toBeNull();
    Object.assign(pile, { cards: null });
    unmount();
    renderWith(<Table view={{ ...v }} pack={pack} />);
    expect(screen.queryByRole("button", { name: /View your trash/ })).toBeNull();
  });
});

describe("confirm a single rested DON!! when two are available", () => {
  function setup(target: number, max = 2) {
    const v = view(Array.from({ length: max + 1 }, (_, index) => ({ type: "mode", index })));
    v.prompt = { purpose: "how-many", options: Array.from({ length: max + 1 }, (_, index) => ({ kind: "mode", index })),
      give_rested: { target, cards: max === 1 ? [22] : [21, 22], max } };
    const pool = v.players[0]!.zones.find(z => z.name === "cost-area")!;
    pool.cards![1]!.rested = max === 2;
    const onGiveRested = vi.fn();
    const board = (position: View) => <Table sharedPlaymat view={position} pack={{ ...op, layout: boardLayout as BoardLayout }}
      onChoose={vi.fn()} onGiveRested={onGiveRested} slots={{ prompt: <span>Skip DON!!</span>, controls: <span>All moves</span> }} />;
    const { container, services, rerender } = renderWith(board(v));
    const at = (h: number) => container.querySelector<HTMLButtonElement>(`button[data-card-handle="${h}"]`)!;
    return { onGiveRested, at, user: userEvent.setup(), change: () => rerender(<ServicesProvider services={services}>{board(structuredClone(v))}</ServicesProvider>) };
  }
  it("keeps the first pick and returns focus to another eligible DON!!", async () => {
    const { user, at, onGiveRested } = setup(10);
    await user.click(at(22));
    expect(screen.queryByText("Attach only 1 DON!!?")).toBeNull();
    await user.click(at(10));
    expect(screen.getByText("Test Character · 1 of 2")).toBeVisible();
    expect(screen.getByText(/give this Character/)).toBeVisible();
    expect(screen.queryByText("Skip DON!!")).toBeNull();
    expect(screen.queryByText("All moves")).toBeNull();
    expect(onGiveRested).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Choose another" })).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(at(21)).toHaveFocus();
    expect(at(22)).toHaveAttribute("aria-pressed", "true");
    await user.keyboard(" ");
    await user.click(at(10));
    expect(onGiveRested).toHaveBeenCalledExactlyOnceWith([22, 21]);
  });
  it("attaches only the exact card confirmed for the Leader, even after a repeated target click", async () => {
    const { user, at, onGiveRested } = setup(1);
    await user.click(at(22));
    await user.dblClick(at(1));
    expect(screen.getByText(/give this Leader/)).toBeVisible();
    expect(onGiveRested).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Attach only 1" }));
    expect(onGiveRested).toHaveBeenCalledExactlyOnceWith([22]);
    expect(screen.queryByText("Attach only 1 DON!!?")).toBeNull();
  });
  it("lets the player select a second card directly and retires the question on a new position", async () => {
    const { user, at, onGiveRested, change } = setup(10);
    await user.click(at(21));
    await user.click(at(10));
    await user.click(at(22));
    expect(screen.queryByText("Attach only 1 DON!!?")).toBeNull();
    await user.click(at(21));
    await user.click(at(10));
    await user.keyboard("{Escape}");
    expect(screen.getByText("Skip DON!!")).toBeVisible();
    expect(at(22)).toHaveAttribute("aria-pressed", "true");
    await user.click(at(10));
    expect(screen.getByText("Attach only 1 DON!!?")).toBeVisible();
    change();
    expect(screen.queryByText("Attach only 1 DON!!?")).toBeNull();
    expect(at(22)).toHaveAttribute("aria-pressed", "false");
    expect(onGiveRested).not.toHaveBeenCalled();
  });
  it("submits directly if only one is legal", async () => {
    const { user, at, onGiveRested } = setup(1, 1);
    await user.click(at(22));
    expect(onGiveRested).toHaveBeenCalledExactlyOnceWith([22]);
    expect(screen.queryByText("Attach only 1 DON!!?")).toBeNull();
  });
});

it("only turns and accepts rested cards for a two-card gift on the shared mat", async () => {
  const v = view([0, 1, 2].map(index => ({ type: "mode", index })));
  v.prompt = {
    purpose: "how-many", options: [0, 1, 2].map(index => ({ kind: "mode", index })),
    give_rested: { target: 1, cards: [22, 23], max: 2 },
  };
  const pool = v.players[0]!.zones.find(z => z.name === "cost-area")!;
  Object.assign(pool, { count: 4, cards: [20, 21, 22, 23].map(h => card(h, "don", { rested: h >= 22 })) });
  const onGiveRested = vi.fn();
  const onChoose = vi.fn();
  const { container } = renderWith(<Table view={v} pack={{ ...op, layout: boardLayout as BoardLayout }}
    sharedPlaymat onChoose={onChoose} onGiveRested={onGiveRested} />);
  const user = userEvent.setup();
  const at = (h: number) => container.querySelector(`[data-card-handle="${h}"]`)!;
  for (const h of [20, 21]) {
    expect(at(h).closest(".z-item")).not.toHaveAttribute("data-rested");
    expect(at(h)).toHaveAttribute("data-dimmed", "true");
    await user.click(at(h));
  }
  expect(onGiveRested).not.toHaveBeenCalled();
  for (const h of [22, 23]) {
    expect(at(h).closest(".z-item")).toHaveAttribute("data-rested", "true");
    await user.click(at(h));
  }
  await user.click(at(1));
  expect(onGiveRested).toHaveBeenCalledExactlyOnceWith([22, 23]);
  expect(onChoose).not.toHaveBeenCalled();
});
