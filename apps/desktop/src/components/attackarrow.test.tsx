import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { FAKE_PACK, FakeClient, type PackInfo, type PendingObs, type View } from "@tcggym/engine-client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { arrowGeometry } from "../lib/attack.ts";
import { useAttackArrow } from "./AttackArrow.tsx";
import { BoardLookSettings } from "./BoardLookSettings.tsx";
import { ServicesProvider, createServices } from "../app/context.tsx";
import { createSettingsStore } from "../stores/settings.ts";
import { testPlatform } from "../test/helpers.tsx";

/** Seat 0 is the viewer. Handle 1 and 3 are theirs-and-mine units on the board, 2 is a unit of seat 1. Powers: F-001 is 2, F-002 is 3, F-003 is 1. */
const cardView = (handle: number, id: string) => ({ handle, id, rested: false, mods: [] });
const view = (): View =>
  ({
    viewer: 0, turn: 1, active: 1, phase: "main", decision_maker: 0, result: null, prompt: null, legal_choices: [],
    players: [
      { seat: 0, alive: true, counters: [], zones: [{ name: "field", count: 2, cards: [cardView(1, "F-001"), cardView(3, "F-003")] }] },
      { seat: 1, alive: true, counters: [], zones: [{ name: "field", count: 1, cards: [cardView(2, "F-002")] }] },
    ],
  }) as unknown as View;
const withPower: PackInfo = { ...FAKE_PACK, card_face: { card_face_version: 1, stats: { power: "power" } } };

const battle = (player: number, source: number, target: Extract<PendingObs, { kind: "battle" }>["target"], bonus?: number): PendingObs => ({ kind: "battle", player, source, target, action: 1, ...(bonus ? { bonus } : {}) });

/** A tiny table: unit 1 and 3 low on the screen (my half), unit 2 high (theirs), each player's plate at the sides. */
function Harness({ pending, pack = withPower }: { pending: PendingObs[]; pack?: PackInfo }) {
  const arrow = useAttackArrow({ view: view(), pack, pending });
  return (
    <div>
      <div data-card-handle="1" data-pos="100,500,80,112" />
      <div data-card-handle="3" data-pos="300,500,80,112" />
      <div data-card-handle="2" data-pos="200,100,80,112" />
      <div data-anchor="p1" data-pos="600,40,100,30" />
      <div data-anchor="p0" data-pos="600,700,100,30" />
      <button type="button">Choose</button>
      {arrow}
    </div>
  );
}

beforeEach(() => {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const [x = 0, y = 0, w = 0, h = 0] = (this as HTMLElement).dataset?.["pos"]?.split(",").map(Number) ?? [];
    return { x, y, left: x, top: y, width: w, height: h, right: x + w, bottom: y + h, toJSON: () => ({}) } as DOMRect;
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

function setup(settings: Record<string, unknown> = {}) {
  const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
  services.settings.setState({ cardAnimations: false, ...settings });
  const ui = (p: Parameters<typeof Harness>[0]) => (
    <ServicesProvider services={services}>
      <Harness {...p} />
    </ServicesProvider>
  );
  return { ui, services };
}

describe("attack arrow", () => {
  it("is absent with no battle; appears when an attack is declared, in the opponent's colour for their attack", () => {
    const { ui } = setup();
    const { rerender } = render(ui({ pending: [] }));
    expect(screen.queryByTestId("attack-arrow")).toBeNull();
    expect(screen.queryByTestId("attack-sr")).toBeNull();
    rerender(ui({ pending: [battle(1, 2, { kind: "unit", card: 1 })] }));
    const svg = screen.getByTestId("attack-arrow");
    expect(svg).toHaveAttribute("data-side", "theirs");
    expect(svg).toHaveAttribute("data-target", "u1");
    expect(screen.getByTestId("attack-target")).toHaveAttribute("transform", "translate(100 500)");
    const frame = screen.getByTestId("attack-target");
    expect(frame.querySelector('rect[stroke="#ff4466"]')).not.toBeNull();
    expect(frame.querySelector("text")).toBeNull();
    expect(screen.getByTestId("attack-sr")).toHaveTextContent("attacks");
    // from their unit's centre (240,156) to mine: the marker sits on the attacker
    const m = screen.getByTestId("attack-marker");
    expect(m.getAttribute("cx")).toBe("240");
    expect(m.getAttribute("cy")).toBe("156");
    expect(svg.querySelector("path.attack-halo")).not.toBeNull();
    expect(svg.querySelector("path[stroke='var(--bad)']")).not.toBeNull();
  });
  it("my own attack uses the accent colour and points at the opponent's plate when the player is attacked", () => {
    const { ui } = setup();
    render(ui({ pending: [battle(0, 1, { kind: "player", seat: 1 })] }));
    const svg = screen.getByTestId("attack-arrow");
    expect(svg).toHaveAttribute("data-side", "mine");
    expect(svg).toHaveAttribute("data-target", "p1");
    expect(svg.querySelector("path[stroke='var(--accent)']")).not.toBeNull();
    expect(screen.getByTestId("attack-sr")).toHaveTextContent("Ember Pup attacks the opponent");
  });
  it("says who attacks whom for a screen reader, names as the viewer sees them", () => {
    const { ui } = setup();
    render(ui({ pending: [battle(1, 2, { kind: "unit", card: 1 })] }));
    expect(screen.getByTestId("attack-sr")).toHaveTextContent("Opponent's Stone Warden attacks Ember Pup");
    expect(screen.getByTestId("attack-sr")).toHaveAttribute("role", "status");
    expect(screen.getByTestId("attack-sr")).toHaveClass("sr-only");
  });
  it("labels the powers (the defence added by counters counts) and leaves the label out when a power is not visible", () => {
    const { ui } = setup();
    const { rerender, unmount } = render(ui({ pending: [battle(1, 2, { kind: "unit", card: 1 })] }));
    expect(screen.getByTestId("attack-label")).toHaveTextContent("3 vs 2");
    rerender(ui({ pending: [battle(1, 2, { kind: "unit", card: 1 }, 2)] }));
    expect(screen.getByTestId("attack-label")).toHaveTextContent("3 vs 4");
    // a player target has no unit to take a power from here
    rerender(ui({ pending: [battle(1, 2, { kind: "player", seat: 0 })] }));
    expect(screen.queryByTestId("attack-label")).toBeNull();
    expect(screen.getByTestId("attack-arrow")).toBeInTheDocument();
    unmount();
    // a game that names no power stat shows no label either
    render(ui({ pending: [battle(1, 2, { kind: "unit", card: 1 })], pack: FAKE_PACK }));
    expect(screen.queryByTestId("attack-label")).toBeNull();
  });
  it("stays through the steps of the battle (windows queued above it) and follows a new target when a blocker steps in", async () => {
    const { ui } = setup();
    const win: PendingObs = { kind: "window", window: 0, actor: 1, responders: [0], pos: 0, passes: 0 };
    const { rerender } = render(ui({ pending: [battle(1, 2, { kind: "player", seat: 0 })] }));
    const first = screen.getByTestId("attack-arrow").querySelector("path.attack-halo")!.getAttribute("d");
    rerender(ui({ pending: [battle(1, 2, { kind: "player", seat: 0 }), win] }));
    expect(screen.getByTestId("attack-arrow")).toHaveAttribute("data-target", "p0");
    rerender(ui({ pending: [battle(1, 2, { kind: "unit", card: 3 }), win] }));
    expect(screen.getByTestId("attack-arrow")).toHaveAttribute("data-target", "u3");
    await waitFor(() => expect(screen.getByTestId("attack-target")).toHaveAttribute("transform", "translate(300 500)"));
    // the shaft follows within a frame
    await waitFor(() => expect(screen.getByTestId("attack-arrow").querySelector("path.attack-halo")!.getAttribute("d")).not.toBe(first));
    expect(screen.getByTestId("attack-sr")).toHaveTextContent("attacks Glow Moth");
  });
  it("glides to the new target when animations are on (it is on its way a moment after the change, not yet there)", async () => {
    const { ui } = setup({ cardAnimations: true });
    const d = () => screen.getByTestId("attack-arrow").querySelector("path.attack-halo")!.getAttribute("d");
    const { rerender } = render(ui({ pending: [battle(1, 2, { kind: "player", seat: 0 })] }));
    const before = d();
    rerender(ui({ pending: [battle(1, 2, { kind: "unit", card: 3 })] }));
    await waitFor(() => expect(d()).not.toBe(before));
    const there = arrowGeometry({ x: 200, y: 100, w: 80, h: 112 }, { x: 300, y: 500, w: 80, h: 112 })!.d;
    expect(d()).not.toBe(there);
  });
  it("disappears when the battle resolves or is cancelled", () => {
    const { ui } = setup();
    const { rerender } = render(ui({ pending: [battle(1, 2, { kind: "player", seat: 0 })] }));
    expect(screen.getByTestId("attack-arrow")).toBeInTheDocument();
    rerender(ui({ pending: [] }));
    expect(screen.queryByTestId("attack-arrow")).toBeNull();
    expect(screen.queryByTestId("attack-sr")).toBeNull();
  });
  it("is not drawn when the setting is off", () => {
    const { ui } = setup({ showAttackArrow: false });
    render(ui({ pending: [battle(1, 2, { kind: "unit", card: 1 })] }));
    expect(screen.queryByTestId("attack-arrow")).toBeNull();
    expect(screen.queryByTestId("attack-sr")).toBeNull();
  });
  it("never takes the pointer: the overlay and everything in it ignore it, and a click goes through to the button", () => {
    const { ui } = setup();
    const onClick = vi.fn();
    render(ui({ pending: [battle(1, 2, { kind: "unit", card: 1 })] }));
    const svg = screen.getByTestId("attack-arrow");
    expect(svg.style.pointerEvents).toBe("none");
    expect(svg).toHaveAttribute("aria-hidden", "true");
    const css = readFileSync(resolve(process.cwd(), "src/styles.css"), "utf8");
    expect(css).toMatch(/\.attack-layer\s*\{[^}]*pointer-events:\s*none/);
    expect(css).toMatch(/\.attack-layer \*\s*\{\s*pointer-events:\s*none/);
    screen.getByRole("button", { name: "Choose" }).addEventListener("click", onClick);
    fireEvent.click(screen.getByRole("button", { name: "Choose" }));
    expect(onClick).toHaveBeenCalled();
  });
  it("draws in only when animations are on (the arrow itself is there either way)", () => {
    const on = setup({ cardAnimations: true });
    const a = render(on.ui({ pending: [battle(1, 2, { kind: "unit", card: 1 })] }));
    expect(screen.getByTestId("attack-arrow").querySelector("[data-draw]")).not.toBeNull();
    a.unmount();
    const off = setup({ cardAnimations: false });
    render(off.ui({ pending: [battle(1, 2, { kind: "unit", card: 1 })] }));
    expect(screen.getByTestId("attack-arrow")).toBeInTheDocument();
    expect(screen.getByTestId("attack-arrow").querySelector("[data-draw]")).toBeNull();
  });
});

describe("Show attack arrow setting", () => {
  it("is on by default, is in Game settings > Board, and is remembered", () => {
    expect(createSettingsStore().getState().showAttackArrow).toBe(true);
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    render(
      <ServicesProvider services={services}>
        <BoardLookSettings />
      </ServicesProvider>,
    );
    const box = screen.getByRole("checkbox", { name: "Show attack arrow" });
    expect(box).toBeChecked();
    fireEvent.click(box);
    expect(services.settings.getState().showAttackArrow).toBe(false);
    expect(createSettingsStore().getState().showAttackArrow).toBe(false);
  });
});
