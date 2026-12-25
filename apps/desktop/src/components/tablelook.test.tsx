import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FakeClient, FAKE_PACK, type BoardLayout, type CardView, type Choice, type PackInfo, type View } from "@tcggym/engine-client";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { Table } from "./Table.tsx";
import { BoardLookSettings } from "./BoardLookSettings.tsx";
import { TableBackdrop } from "./TableBackdrop.tsx";
import { createServices } from "../app/context.tsx";
import { createSettingsStore } from "../stores/settings.ts";
import { computeHalf, pageGeometry } from "../lib/board.ts";
import { renderWith, testPlatform } from "../test/helpers.tsx";

const css = readFileSync(resolve(process.cwd(), "src/styles.css"), "utf8");
it("overlays a shared table's log without shifting the preview onto the playmat", () => {
  const room = readFileSync(resolve(process.cwd(), "src/table-room.css"), "utf8");
  expect(room).toMatch(/:is\(\.shared-log, \.preview-box\)\s*\{[^}]*grid-area: 2 \/ 1/);
  const reader = room.match(/\.bar-left > \.preview-plate\s*\{([^}]*)\}/)?.[1];
  expect(reader).toContain("pointer-events: none");
  expect(reader).not.toMatch(/translate|transform/);
});

it("lets phase names take their natural width without breaking a word", () => {
  const room = readFileSync(resolve(process.cwd(), "src/table-room.css"), "utf8");
  expect(room).toMatch(/\.turn-summary \.turn-panel ol\s*\{[^}]*grid-template-columns: repeat\(3, 1fr\)/);
  expect(room).toMatch(/\.turn-summary \.turn-panel li\s*\{[^}]*white-space: nowrap/);
});

const onepiece = JSON.parse(readFileSync(resolve(process.cwd(), "../../tests/fixtures/onepiece/ruleset/layout.json"), "utf8")) as BoardLayout;

// "graveyard" stands in for the Life pile: a stack that hangs out of the mat and has no caption of its own.
const layout: BoardLayout = {
  layout_version: 1,
  sidebars: { left: [], right: ["preview", "log"] },
  columns: [1, 1, 1, 1],
  rows: [1, 1, 1],
  zones: [
    { zone: "graveyard", col: 0, row: 0, row_span: 2, draw: "stack", overlap: 0.9, overhang: 0.25, label: false },
    { zone: "field", col: 1, row: 0, col_span: 3, draw: "row", slots: 4, label: false },
    { zone: "deck", col: 3, row: 1, draw: "pile", label: false },
    { zone: "hand", col: 0, row: 2, col_span: 4, draw: "fan" },
  ],
};
const pack: PackInfo = { ...FAKE_PACK, layout };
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
  set(0, "field", [card(103, "F-002"), card(104, "F-001")]);
  set(0, "deck", []);
  set(1, "deck", []);
  set(1, "field", [card(201, "F-001")]);
  set(0, "graveyard", [1, 2, 3, 4, 5].map((i) => card(110 + i, "F-001")));
  set(1, "graveyard", [1, 2, 3].map((i) => card(210 + i, "F-001")));
  return { ...v, prompt: null, legal_choices: legal };
}
const dt = () => ({ dataTransfer: { setData: vi.fn(), effectAllowed: "", dropEffect: "" } });
beforeEach(() => localStorage.clear());

it("matches the Double DON!! spot, attached strip and bonus to the red card frame", () => {
  expect(css).toContain("--double-don-red: #d71a2a");
  expect(css).toMatch(/\.don-double-spot \{[^}]*border: [^;]*var\(--double-don-red\)/);
  expect(css).toMatch(/\.z-attached-double \{[^}]*background: var\(--double-don-red\)/);
  expect(css).toMatch(/\.z-double-bonus \{[^}]*background: var\(--double-don-red\)/);
});

describe("empty zones show nothing (idle) and only a label", () => {
  it("draws no dashed empty-slot outline anywhere while idle, but keeps the zone label and the accessible names", async () => {
    const view = await position([{ type: "end-phase" }]);
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    expect(container.querySelectorAll(".z-empty, [data-drop-slot]")).toHaveLength(0);
    expect(container.querySelectorAll("[class*='border-dashed']")).toHaveLength(0);
    const labels = [...container.querySelectorAll("[data-zone-label]")].map((e) => e.textContent);
    expect(labels).toEqual(["deck", "deck"]); // both empty decks keep a name
    expect(screen.getByRole("group", { name: "Your deck: 0 cards" })).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Your field" })).toBeInTheDocument();
    // A zone keeps its plain solid frame; only the dashed slot outlines are gone.
    expect(css).toMatch(/\.zone::before \{[^}]*box-shadow/);
    expect(css).not.toMatch(/\.z-empty \{[^}]*var\(--border\)/);
  });

  it("never shows slot outlines or a ring, not while dragging a card and not while choosing an attacker", async () => {
    const view = await position([{ type: "play", action: 0, card: 101 }, { type: "end-phase" }]);
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const mine = screen.getByRole("region", { name: "Your side" });
    const handCard = within(within(mine).getByRole("group", { name: "Your hand" })).getAllByRole("button", { name: /Play/ })[0]!;
    fireEvent.dragStart(handCard, dt());
    expect(container.querySelectorAll("[data-drop-slot], .z-empty")).toHaveLength(0);
    expect(mine.className).not.toMatch(/is-placing/);
    fireEvent.dragEnd(handCard);
  });

  it("shows no slots while a unit is chosen to attack with either", async () => {
    const atk: Choice = { type: "attack", action: 0, attacker: 104, target: { kind: "unit", card: 201 } };
    const view = await position([atk, { type: "end-phase" }]);
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    await userEvent.click(within(screen.getByRole("region", { name: "Your side" })).getByRole("button", { name: /Attack with/ }));
    expect(container.querySelectorAll("[data-drop-slot], .z-empty")).toHaveLength(0);
  });
});

describe("the Life pile has no frame and keeps its geometry", () => {
  it("has no box around it: a plain zone, the overlapped backs, a name and a round count", async () => {
    const view = await position([{ type: "end-phase" }]);
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const life = container.querySelector("[data-zone-box='0:graveyard']") as HTMLElement;
    expect(life.className).not.toContain("zone-bare"); // the Life pile has its plain frame like every zone
    expect(life.querySelector(".z-life-count")).toHaveTextContent("5");
    expect(life.querySelector(".z-life-name")).toHaveTextContent("graveyard");
    expect(life.querySelectorAll(".z-item")).toHaveLength(5);
  });

  it("keeps both Life stacks inside their halves and centred in their two rows", () => {
    const L = onepiece;
    const caps = {};
    for (const [w, h] of [[1280, 780], [1100, 700]] as const) {
      const page = pageGeometry(L, w, h, caps);
      const innerW = page.halfW - 2 - 2 * 6; // the half's own border and padding
      const innerH = page.halfH - 2 - 2 * 6;
      const own = computeHalf(L, innerW, innerH, false, { life: 5 }, caps, "leader").zones.get("life")!;
      const opp = computeHalf(L, innerW, innerH, true, { life: 5 }, caps, "leader").zones.get("life")!;
      expect(own.rect.x).toBeCloseTo(0);
      expect(opp.rect.x + opp.rect.w).toBeCloseTo(innerW);
      for (const z of [own, opp]) {
        const top = Math.min(...z.slots.map((s) => s.box.y));
        const bottom = Math.max(...z.slots.map((s) => s.box.y + s.box.h));
        expect((top + bottom) / 2).toBeCloseTo(z.rect.h / 2, 0); // centred in its two rows
      }
    }
  });

  it("draws the cards at the slots the geometry computed (rendering did not move them)", async () => {
    const view = await position([{ type: "end-phase" }]);
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const half = container.querySelector(".mat-half .half-inner") as HTMLElement;
    const caps: Record<string, number | null> = {};
    for (const z of pack.zones) caps[z.name] = z.capacity;
    const g = computeHalf(layout, parseFloat(half.style.width), parseFloat(half.style.height), true, { graveyard: 3 }, caps, "field").zones.get("graveyard")!;
    const items = [...container.querySelectorAll("[data-zone-box='1:graveyard'] .z-item")] as HTMLElement[];
    expect(items).toHaveLength(3);
    items.forEach((el, i) => {
      expect(parseFloat(el.style.left)).toBeCloseTo(g.slots[i]!.box.x, 3);
      expect(parseFloat(el.style.top)).toBeCloseTo(g.slots[i]!.box.y, 3);
    });
  });
});

describe("opponent's side: upright (default) or upside-down", () => {
  const rects = (c: HTMLElement) => [...c.querySelectorAll(".zone, .z-item")].map((e) => (e as HTMLElement).getAttribute("style"));

  it("is upright by default: nothing is turned", async () => {
    const view = await position([{ type: "end-phase" }]);
    const { container, services } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    expect(services.settings.getState().opponentSide).toBe("upright");
    expect(container.querySelector(".side-upside")).toBeNull();
  });

  it("upside-down turns the cards and labels of the opponent's half only, and moves nothing", async () => {
    const view = await position([{ type: "end-phase" }]);
    const upright = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} />);
    const before = rects(upright.container);
    upright.unmount();
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    services.settings.getState().set({ opponentSide: "upside-down" });
    const { container } = renderWith(<Table view={view} pack={pack} onChoose={vi.fn()} slots={{ preview: <div data-testid="pv">preview</div>, log: <div data-testid="lg">log</div> }} />, services);
    const theirs = screen.getByRole("region", { name: "Opponent's side" });
    const mine = screen.getByRole("region", { name: "Your side" });
    expect(theirs.className).toMatch(/side-upside/);
    expect(mine.className).not.toMatch(/side-upside/);
    expect(theirs.querySelectorAll(".z-spin").length).toBeGreaterThan(0);
    // Every zone and every card box sits where it sat: same left/top/width/height strings.
    expect(rects(container)).toEqual(before);
    // The preview and the log are not inside either half, so they can never be turned.
    for (const id of ["pv", "lg"]) expect(screen.getByTestId(id).closest(".mat-half")).toBeNull();
    expect(container.querySelector(".side-upside")!.contains(screen.getByTestId("pv"))).toBe(false);
  });

  it("the stylesheet rule turns each card and label about its own middle and nothing else", () => {
    const rule = /\.side-upside \.z-spin[^{]*\{([^}]*)\}/.exec(css)!;
    expect(rule[1]).toContain("rotate(180deg)");
    expect(rule[0]).not.toMatch(/preview|log|bar|\.board|\.mat-half[^-]/);
    expect(rule[0]).toContain(".z-caption");
    expect(rule[0]).toContain(".z-label span");
    expect(css).not.toMatch(/\.side-upside\s*\{[^}]*transform/); // the half itself is not rotated (its zones would move)
  });
});

describe("Game settings > Board look and the backdrop", () => {
  it("the presets render a backdrop behind the table and persist across stores", () => {
    const first = createSettingsStore();
    expect(first.getState().tableBackground).toBe("midnight");
    expect(first.getState().tableDim).toBe(0);
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    const { container } = renderWith(<TableBackdrop />, services);
    expect(container.querySelector("[data-testid='table-backdrop']")).toBeNull(); // midnight: the current look, nothing drawn
    for (const id of ["lavender", "ocean", "sunset", "paper"] as const) {
      act(() => services.settings.getState().set({ tableBackground: id, tableDim: 20 }));
      const el = container.querySelector("[data-testid='table-backdrop']") as HTMLElement;
      expect(el.getAttribute("data-background")).toBe(id);
      expect(createSettingsStore().getState().tableBackground).toBe(id);
      expect(createSettingsStore().getState().tableDim).toBe(20);
    }
  });

  it("retires the classic layout on existing profiles without losing other preferences", () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ boardStyle: "classic", tableDim: 25 }));
    const { services } = renderWith(<BoardLookSettings />);
    expect(services.settings.getState()).not.toHaveProperty("boardStyle");
    expect(services.settings.getState().tableDim).toBe(25);
    expect(screen.queryByLabelText("One Piece board layout")).toBeNull();
  });

  it("migration: an old settings blob without the new keys (or with junk) gets the defaults", () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ theme: "dark", programDelayMs: 300 }));
    let s = createSettingsStore().getState();
    expect([s.tableBackground, s.tableDim, s.opponentSide, s.tableImage, s.theme, s.programDelayMs]).toEqual(["midnight", 0, "upright", "", "dark", 300]);
    localStorage.setItem("tcggym.settings", JSON.stringify({ tableBackground: "neon", tableDim: 99, opponentSide: "sideways" }));
    s = createSettingsStore().getState();
    expect([s.tableBackground, s.tableDim, s.opponentSide]).toEqual(["midnight", 0, "upright"]);
    localStorage.setItem("tcggym.settings", JSON.stringify({ tableBackground: "custom" })); // no picture saved: falls back
    expect(createSettingsStore().getState().tableBackground).toBe("midnight");
  });

  it("choosing a background, the dim slider and the opponent's side in Game settings are saved", async () => {
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    renderWith(
      <>
        <BoardLookSettings />
        <TableBackdrop />
      </>,
      services,
    );
    expect(screen.getByRole("radio", { name: /My own picture/ })).toBeDisabled();
    await userEvent.click(screen.getByRole("radio", { name: /Lavender dusk/ }));
    expect(screen.getByRole("radio", { name: /Lavender dusk/ })).toHaveAttribute("aria-checked", "true");
    expect(document.querySelector("[data-testid='table-backdrop']")).toHaveAttribute("data-background", "lavender");
    fireEvent.change(screen.getByLabelText("Dim the background"), { target: { value: "50" } });
    expect(document.querySelector("[data-testid='table-backdrop']")).toHaveAttribute("data-dim", "50");
    await userEvent.selectOptions(screen.getByLabelText("Opponent's side"), "upside-down");
    const saved = JSON.parse(localStorage.getItem("tcggym.settings")!);
    expect([saved.tableBackground, saved.tableDim, saved.opponentSide]).toEqual(["lavender", 50, "upside-down"]);
    expect(screen.getByLabelText("Dim the background")).toHaveAttribute("max", "70");
  });

  it("a picture of the player's own: checked by its bytes, kept apart from the other settings, never sent anywhere", async () => {
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    renderWith(<BoardLookSettings />, services);
    const input = screen.getByTestId("bg-file") as HTMLInputElement;
    const png = new File([Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0])], "pic.png", { type: "image/png" });
    // A text file renamed to .png is refused.
    const fake = new File([new TextEncoder().encode("<html>not a picture</html>")], "evil.png", { type: "image/png" });
    await userEvent.upload(input, fake, { applyAccept: false });
    expect(await screen.findByRole("alert")).toHaveTextContent(/Only png, jpeg and webp/);
    expect(services.settings.getState().tableImage).toBe("");
    await userEvent.upload(input, png);
    await waitFor(() => expect(services.settings.getState().tableBackground).toBe("custom"));
    expect(services.settings.getState().tableImage.startsWith("data:image/png;base64,")).toBe(true);
    expect(services.settings.getState().tableDim).toBe(35); // a first picture starts a little dimmed
    expect(localStorage.getItem("tcggym.settings.tableImage")).toMatch(/^data:image\/png/);
    expect(localStorage.getItem("tcggym.settings")).not.toContain("data:image");
    expect(createSettingsStore().getState().tableBackground).toBe("custom");
    expect(fetchSpy).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Remove my picture" }));
    expect(services.settings.getState().tableImage).toBe("");
    expect(services.settings.getState().tableBackground).toBe("midnight");
    expect(localStorage.getItem("tcggym.settings.tableImage")).toBeNull();
    fetchSpy.mockRestore();
  });

  it("a too-big file is refused before it is read", async () => {
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    renderWith(<BoardLookSettings />, services);
    const big = new File([new Uint8Array(5 * 1024 * 1024 + 1)], "big.png", { type: "image/png" });
    await userEvent.upload(screen.getByTestId("bg-file"), big);
    expect(await screen.findByRole("alert")).toHaveTextContent(/bigger than 5 MB/);
    expect(services.settings.getState().tableImage).toBe("");
  });
});

describe("glass appearance", () => {
  it("previews and saves all controls, with an independent off switch and reset", async () => {
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    const { container } = renderWith(<BoardLookSettings />, services);
    const sample = container.querySelector<HTMLElement>(".glass-preview")!;
    expect(sample).not.toBeVisible();
    await userEvent.click(screen.getByText("Advanced appearance"));
    expect(sample).toBeVisible();
    const saved = () => createSettingsStore().getState();
    expect(sample).toHaveAttribute("data-glass", "true");
    expect(sample.style.getPropertyValue("--glass-mat")).toBe("31%");
    expect(sample.style.getPropertyValue("--glass-panels")).toBe("73%");
    expect(sample.style.getPropertyValue("--glass-filter")).toBe("blur(2px)");
    expect(sample.style.getPropertyValue("--glass-rim")).toBe("0.28");
    await userEvent.click(screen.getByRole("radio", { name: "Ocean" }));
    for (const [label, value] of [["Playmat opacity", "39"], ["Panel opacity", "89"], ["Background blur", "20"], ["Edge highlight", "0"]] as const) {
      fireEvent.change(screen.getByLabelText(label), { target: { value } });
    }
    expect(sample.style.getPropertyValue("--glass-filter")).toBe("blur(20px)");
    expect(saved().glass).toEqual({ enabled: true, mat: 39, panels: 89, blur: 20, rim: 0 });
    await userEvent.click(screen.getByLabelText("Frosted glass"));
    expect(sample).not.toHaveAttribute("data-glass");
    expect(screen.getByLabelText("Panel opacity")).toBeDisabled();
    expect(saved().glass).toMatchObject({ enabled: false, blur: 20 });
    await userEvent.click(screen.getByRole("button", { name: "Reset glass" }));
    expect(saved().tableBackground).toBe("ocean");
    expect(saved().glass).toEqual({ enabled: true, mat: 31, panels: 73, blur: 2, rim: 28 });
  });

  it("adds glass to older profiles and bounds damaged settings", () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ tableDim: 45 }));
    expect(createSettingsStore().getState()).toMatchObject({ tableDim: 45, glass: { enabled: true, blur: 2 } });
    localStorage.setItem("tcggym.settings", JSON.stringify({ glass: { enabled: 2, blur: 310, mat: 0, panels: "bad", rim: -20 } }));
    expect(createSettingsStore().getState().glass).toEqual({ enabled: true, mat: 25, panels: 73, blur: 32, rim: 0 });
  });
});

it("switches transitions off with Reduce Motion instead of making every property transition", () => {
  // WebKit keeps the old board size when a tiny duration makes widths and columns transition.
  expect(css).toMatch(/\*::after \{\s*animation-duration: 0\.001ms !important;[^}]*transition: none !important;/);
  expect(css).not.toContain("transition-duration: 0.001ms");
});
