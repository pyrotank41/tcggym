import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { StrictMode, createRef } from "react";
import { act, render, screen, waitFor } from "@testing-library/react";
import { animate } from "motion";
import { FAKE_PACK, type MoveView, type View } from "@tcggym/engine-client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useCardAnimations } from "./AnimationLayer.tsx";
import { ServicesProvider, createServices } from "../app/context.tsx";
import { FakeClient } from "@tcggym/engine-client";
import { testPlatform } from "../test/helpers.tsx";

const viewOf = (): View =>
  ({ viewer: 0, turn: 1, active: 0, phase: "main", decision_maker: 0, result: null, prompt: null, legal_choices: [], players: [{ seat: 0, alive: true, counters: [], zones: [] }] }) as unknown as View;

/** A table of two zone boxes and one card box that can be at the hand or on the board. */
function Harness({ where, moves, view, origins, still = false }: { still?: boolean; where: "hand" | "board"; moves: MoveView[] | undefined; view: View; origins?: React.RefObject<Map<number, number>> }) {
  const anim = useCardAnimations({ still, moves, view, pack: FAKE_PACK, ...(origins ? { origins } : {}) });
  return (
    <div>
      <div data-zone-box="1:hand" data-pos="10,10,200,40" />
      <div data-zone-box="1:deck" data-pos="1000,600,100,130" data-card-w="80" data-card-h="112" />
      <button type="button" data-card-handle="7" data-pos={where === "hand" ? "20,520,80,112" : "400,300,80,112"}>
        Play card
      </button>
      {anim}
    </div>
  );
}

vi.mock("motion", () => ({ animate: vi.fn() }));
const flight = animate as unknown as ReturnType<typeof vi.fn>;
type Opts = { type: string; duration: number; bounce: number; delay: number; onUpdate: (t: number) => void; onComplete: () => void };
const flights = () => flight.mock.calls.map((c) => c[2] as Opts);
const stop = vi.fn();
const move: MoveView = { from: { seat: 0, zone: "hand" }, to: { seat: 0, zone: "character" }, handle: 7, face_from: true, face_to: true };
const hiddenMove: MoveView = { from: { seat: 1, zone: "deck" }, to: { seat: 1, zone: "hand" }, handle: null, face_from: false, face_to: false };

beforeEach(() => {
  flight.mockReset();
  stop.mockReset();
  flight.mockImplementation(() => ({ stop }));
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const p = (this as HTMLElement).dataset?.["pos"]?.split(",").map(Number) ?? [0, 0, 0, 0];
    const [x = 0, y = 0, w = 0, h = 0] = p;
    return { x, y, left: x, top: y, width: w, height: h, right: x + w, bottom: y + h, toJSON: () => ({}) } as DOMRect;
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

function setup(settings: Record<string, unknown> = {}) {
  const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
  services.settings.setState({ cardAnimations: true, animSpeed: "normal", ...settings });
  const ui = (p: Parameters<typeof Harness>[0]) => (
    <StrictMode>
      <ServicesProvider services={services}>
        <Harness {...p} />
      </ServicesProvider>
    </StrictMode>
  );
  return { ui };
}

describe("card move animation layer", () => {
  it("flies a ghost for a move on a curve, keeps the real card clickable but invisible, and lands it", async () => {
    const { ui } = setup();
    const { rerender } = render(ui({ where: "hand", moves: undefined, view: viewOf() }));
    rerender(ui({ where: "board", moves: [move], view: viewOf() }));
    expect(screen.getByTestId("ghost-layer").querySelectorAll("[data-ghost]")).toHaveLength(1);
    const btn = screen.getByRole("button", { name: "Play card" });
    expect(btn).toHaveAttribute("data-moving");
    expect(btn).toBeEnabled();
    // one spring of 0.8 s with a little bounce, no delay for the first card
    expect(flights()[0]).toMatchObject({ type: "spring", duration: 0.8, delay: 0 });
    expect(flights()[0]!.bounce).toBeGreaterThan(0);
    const ghost = screen.getByTestId("ghost-layer").querySelector<HTMLElement>("[data-ghost]")!;
    // (StrictMode runs the effect twice; the live flight is the last one)
    const o = flights().at(-1)!;
    // starts where the card was (centre 60,576), ends at the new centre (440,356)
    expect(ghost.style.left).toBe("20px");
    expect(ghost.style.top).toBe("520px");
    o.onUpdate(0);
    expect(ghost.style.transform).toContain("translate(0.00px, 0.00px)");
    o.onUpdate(0.5);
    const mid = /translate\(([-\d.]+)px, ([-\d.]+)px\)/.exec(ghost.style.transform)!;
    // the straight line would pass (190, -110): the path is off it, and the card is lifted with a shadow
    expect(Math.abs(Number(mid[1]) - 190) + Math.abs(Number(mid[2]) + 110)).toBeGreaterThan(20);
    expect(ghost.style.boxShadow).not.toBe("");
    o.onUpdate(1);
    expect(ghost.style.transform).toContain("translate(380.00px, -220.00px)");
    await act(async () => o.onComplete());
    expect(screen.queryByTestId("ghost-layer")).toBeNull();
    expect(btn).not.toHaveAttribute("data-moving");
    // the real card bounces in on landing
    await waitFor(() => expect(btn).toHaveAttribute("data-landed"));
  });

  it("the speed setting sets the duration (slow 1200 ms, fast 400 ms)", () => {
    for (const [speed, secs] of [["slow", 1.2], ["fast", 0.4]] as const) {
      flight.mockClear();
      const { ui } = setup({ animSpeed: speed });
      const { rerender, unmount } = render(ui({ where: "hand", moves: undefined, view: viewOf() }));
      rerender(ui({ where: "board", moves: [move], view: viewOf() }));
      expect(flights()[0]!.duration).toBe(secs);
      unmount();
    }
  });

  it.each(["flat", "3d"])("a hidden flight has no face in %s mode", (cardDepth) => {
    const { ui } = setup({ cardDepth });
    const { rerender } = render(ui({ where: "hand", moves: undefined, view: viewOf() }));
    rerender(ui({ where: "hand", moves: [hiddenMove], view: viewOf() }));
    const ghost = screen.getByTestId("ghost-layer").querySelector("[data-ghost='hidden']")!;
    expect(ghost).not.toBeNull();
    expect(ghost.querySelector(".card-face")).toBeNull();
    expect(ghost.querySelector("[role='img']")).not.toBeNull();
  });

  it("keeps rewind frames still without changing the live preference", () => {
    const { ui } = setup();
    const { rerender } = render(ui({ still: true, where: "hand", moves: undefined, view: viewOf() }));
    rerender(ui({ still: true, where: "board", moves: [move], view: viewOf() }));
    expect(flights()).toHaveLength(0);
    expect(screen.getByRole("button", { name: "Play card" })).not.toHaveAttribute("data-moving");
    rerender(ui({ where: "hand", moves: undefined, view: viewOf() }));
    rerender(ui({ where: "board", moves: [move], view: viewOf() }));
    expect(screen.getByTestId("ghost-layer").querySelectorAll("[data-ghost]")).toHaveLength(1);
  });

  it("does nothing when animations are off or on the first view", () => {
    const off = setup({ cardAnimations: false });
    const a = render(off.ui({ where: "hand", moves: undefined, view: viewOf() }));
    a.rerender(off.ui({ where: "board", moves: [move], view: viewOf() }));
    expect(screen.queryByTestId("ghost-layer")).toBeNull();
    a.unmount();
    const on = setup();
    const first = render(on.ui({ where: "board", moves: [move], view: viewOf() }));
    expect(screen.queryByTestId("ghost-layer")).toBeNull();
    first.unmount();
    expect(flight).not.toHaveBeenCalled();
  });

  it("over the cap the first 12 fly, staggered quickly, and the rest are left alone", () => {
    const { ui } = setup();
    const { rerender } = render(ui({ where: "hand", moves: undefined, view: viewOf() }));
    rerender(ui({ where: "hand", moves: Array(15).fill(hiddenMove), view: viewOf() }));
    expect(screen.getByTestId("ghost-layer").querySelectorAll("[data-ghost]")).toHaveLength(12);
    const delays = flights().slice(-12).map((f) => f.delay);
    expect(delays[0]).toBe(0);
    expect(delays).toEqual([...delays].sort((a, b) => a - b));
    expect(Math.max(...delays)).toBeLessThanOrEqual(0.2);
  });

  it("cards of one step launch one after another, 80 ms apart for a few", () => {
    const { ui } = setup();
    const { rerender } = render(ui({ where: "hand", moves: undefined, view: viewOf() }));
    rerender(ui({ where: "hand", moves: Array(3).fill(hiddenMove), view: viewOf() }));
    expect(flights().slice(-3).map((f) => f.delay)).toEqual([0, 0.08, 0.16]);
  });

  it("deals hidden draws from the previous pile to distinct hand slots even when the row reflows", async () => {
    function Draw({ moves }: { moves?: MoveView[] }) {
      const anim = useCardAnimations({ moves, view: viewOf(), pack: FAKE_PACK });
      return <>
        <div data-zone-box="1:deck" data-draw="pile" data-pos="0,0,200,160">
          {!moves && <div data-slot-index="0" data-pos="20,30,80,112" />}
        </div>
        <div data-zone-box="1:hand" data-pos="200,0,900,130">
          {Array.from({ length: moves ? 7 : 5 }, (_, i) =>
            <div key={i} data-hand-index={i} data-pos={`${360 + i * 40},10,80,112`} />)}
        </div>
        {anim}
      </>;
    }
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    services.settings.setState({ cardAnimations: true });
    const ui = (draw: boolean) => <ServicesProvider services={services}><Draw {...(draw ? { moves: [hiddenMove, hiddenMove] } : {})} /></ServicesProvider>;
    const { container, rerender } = render(ui(false));
    rerender(ui(true));
    const slots = container.querySelectorAll<HTMLElement>("[data-hand-index]");
    const ghosts = container.querySelectorAll<HTMLElement>("[data-ghost='hidden']");
    expect(ghosts).toHaveLength(2);
    expect([...slots].filter(el => el.hasAttribute("data-moving"))).toEqual([slots[5], slots[6]]);
    expect([...ghosts].map(g => [g.style.left, g.style.top])).toEqual([["20px", "30px"], ["20px", "30px"]]);
    slots[6]!.dataset["pos"] = "625,10,80,112";
    const [first, second] = flights();
    first!.onUpdate(1);
    second!.onUpdate(1);
    expect(ghosts[0]!.style.transform).toContain("translate(540.00px, -20.00px)");
    expect(ghosts[1]!.style.transform).toContain("translate(605.00px, -20.00px)");
    await act(async () => first!.onComplete());
    expect(slots[5]).not.toHaveAttribute("data-moving");
    expect(slots[6]).toHaveAttribute("data-moving");
    await act(async () => second!.onComplete());
    expect(slots[6]).not.toHaveAttribute("data-moving");
  });

  it("takes the prior sideways Life top into a visible card's actual hand position", () => {
    function Take({ moves }: { moves?: MoveView[] }) {
      const anim = useCardAnimations({ moves, view: viewOf(), pack: FAKE_PACK });
      return <>
        <div data-zone-box="0:life" data-draw="stack" data-pos="0,0,112,300">
          <div data-slot-index="0" data-pos="20,40,112,80" />
          {!moves && <div data-slot-index="1" data-pos="20,90,112,80" />}
        </div>
        <div data-zone-box="0:hand" data-pos="100,500,800,112">
          {moves && <div data-hand-index="0"><div data-card-handle="7" data-pos="400,500,80,112" /></div>}
          <div data-hand-index={moves ? 1 : 0} data-pos="500,500,80,112" />
        </div>
        {anim}
      </>;
    }
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    services.settings.setState({ cardAnimations: true });
    const take = { ...move, face_from: false, from: { seat: 0, zone: "life" }, to: { seat: 0, zone: "hand" } };
    const ui = (draw: boolean) => <ServicesProvider services={services}><Take {...(draw ? { moves: [take] } : {})} /></ServicesProvider>;
    const { container, rerender } = render(ui(false));
    rerender(ui(true));
    const ghost = container.querySelector<HTMLElement>("[data-ghost='7']")!;
    expect(ghost.style.left).toBe("36px");
    expect(ghost.style.top).toBe("74px");
    expect(ghost.style.transform).toContain("rotate(90.00deg)");
    const target = container.querySelector<HTMLElement>("[data-card-handle='7']")!;
    expect(target).toHaveAttribute("data-moving");
    target.dataset["pos"] = "380,500,80,112";
    flights()[0]!.onUpdate(1);
    expect(ghost.style.transform).toContain("translate(344.00px, 426.00px) rotate(0.00deg)");
  });

  it.each([
    [false, "flat"], [true, "flat"], [false, "3d"], [true, "3d"],
  ] as const)("flips an identified DON!! at its deck boundary (return %s, %s)", (returning, cardDepth) => {
    const deck = { seat: 0, zone: "don-deck" }, pool = { seat: 0, zone: "cost-area" };
    const pack = { ...FAKE_PACK, game: "onepiece",
      cards: [{ ...FAKE_PACK.cards[0]!, id: "TC-DON", kind: "don" }],
      roles: { ...FAKE_PACK.roles, resources: deck.zone } };
    const transfer: MoveView = { ...move, from: returning ? pool : deck, to: returning ? deck : pool };
    const moves = [transfer];
    function Deal({ moved }: { moved: boolean }) {
      const view = viewOf();
      const zone = (moved ? transfer.to : transfer.from).zone;
      view.players[0]!.zones = [{ name: zone, count: 1, cards: [{ handle: 7, id: "TC-DON", rested: false, mods: [] }] }];
      const anim = useCardAnimations({ moves: moved ? moves : undefined, view, pack });
      return <>
        <div data-card-handle="7" data-pos={zone === deck.zone ? "100,600,80,112" : "300,600,80,112"} />
        {anim}
      </>;
    }
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    const custom = "data:image/jpeg;base64,AQ==";
    services.settings.setState({ cardAnimations: true, cardDepth, donPrint: custom });
    const ui = (moved: boolean) => <ServicesProvider services={services}><Deal moved={moved} /></ServicesProvider>;
    const { container, rerender } = render(ui(false));
    rerender(ui(true));
    const sides = container.querySelectorAll("[data-ghost='7'] .ghost-side");
    expect(sides).toHaveLength(2);
    expect(sides[returning ? 1 : 0]!.querySelector("img")).toHaveAttribute("src", custom);
    expect(sides[returning ? 0 : 1]!.querySelector("[data-don-front]")).toHaveTextContent("+1000");
    expect(transfer).toMatchObject({ face_from: true, face_to: true });
    expect(container.querySelectorAll(".stock-edge")).toHaveLength(cardDepth === "3d" ? 4 : 0);
    if (cardDepth === "3d") {
      const turn = container.querySelector<HTMLElement>(".ghost-turn")!;
      const shadow = container.querySelector<HTMLElement>(".flight-shadow")!;
      const fly = flights().at(-1)!;
      fly.onUpdate(0.25);
      expect(turn).not.toHaveAttribute("data-reverse");
      fly.onUpdate(0.5);
      expect(turn.style.getPropertyValue("--pose")).toContain("rotateY(90.00deg)");
      expect(shadow.style.transform).toContain("scaleX(0.060)");
      fly.onUpdate(1);
      expect(turn).toHaveAttribute("data-reverse");
      expect(turn.style.getPropertyValue("--pose")).toContain("rotateY(180.00deg)");
      expect(shadow.style.transform).toContain("scaleX(1.000)");
    }
  });

  it("uses the selected DON!! back for a hidden resource draw", () => {
    function Deal({ moves }: { moves?: MoveView[] }) {
      const pack = { ...FAKE_PACK, roles: { ...FAKE_PACK.roles, resource_deck: "don-deck" } };
      const anim = useCardAnimations({ moves, view: viewOf(), pack });
      return <>
        <div data-zone-box="1:don-deck" data-pos="100,600,80,112" />
        <div data-zone-box="1:cost-area" data-pos="300,600,80,112" />
        {anim}
      </>;
    }
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    services.settings.setState({ cardAnimations: true, donPrint: "data:image/jpeg;base64,AQ==", backPrint: "tide" });
    const drawDon = { ...hiddenMove, from: { seat: 1, zone: "don-deck" }, to: { seat: 1, zone: "cost-area" } };
    const ui = (draw: boolean) => <ServicesProvider services={services}><Deal {...(draw ? { moves: [drawDon] } : {})} /></ServicesProvider>;
    const { container, rerender } = render(ui(false));
    rerender(ui(true));
    expect(container.querySelector("[data-ghost='hidden'] .card-print-image")).toHaveAttribute("src", "data:image/jpeg;base64,AQ==");
  });

  it("a Life deal: cards not yet landed stay hidden, the ghosts are above the stack, they land in slot order and the count follows", async () => {
    function Stack({ n, moves }: { n: number; moves?: MoveView[] }) {
      const anim = useCardAnimations({ moves, view: viewOf(), pack: FAKE_PACK });
      return (
        <div>
          <div data-zone-box="0:deck" data-pos="900,600,90,120" data-card-w="80" data-card-h="112" />
          <div data-zone-box="0:life" data-draw="stack" className="z-stack" data-pos="10,100,120,400">
            {Array.from({ length: n }, (_, j) => (
              <div key={j} className="z-item" data-slot-index={j} data-pos={`20,${100 + j * 30},112,80`} style={{ zIndex: 2 }} />
            ))}
            <span data-testid="count-life">{n}</span>
          </div>
          {anim}
        </div>
      );
    }
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    services.settings.setState({ cardAnimations: true, animSpeed: "normal" });
    const ui = (n: number, moves?: MoveView[]) => (
      <ServicesProvider services={services}>
        <Stack n={n} moves={moves} />
      </ServicesProvider>
    );
    const deal: MoveView = { from: { seat: 0, zone: "deck" }, to: { seat: 0, zone: "life" }, handle: null, face_from: false, face_to: false };
    const { rerender, container } = render(ui(0));
    rerender(ui(4, [deal, deal, deal, deal]));
    const items = [...container.querySelectorAll<HTMLElement>("[data-slot-index]")];
    // every card of the pile is still hidden, the count shows none, and the ghosts sit above the stack
    expect(items.map((i) => i.hasAttribute("data-moving"))).toEqual([true, true, true, true]);
    expect(screen.getByTestId("count-life").textContent).toBe("0");
    const layer = screen.getByTestId("ghost-layer");
    expect(layer.className).toBe("ghost-layer");
    // the layer follows the stack in the page and is a fixed layer with a z-index above every card of the pile (z-index 2)
    expect(items[0]!.compareDocumentPosition(layer) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const css = readFileSync(resolve(process.cwd(), "src/styles.css"), "utf8");
    expect(Number(/\.ghost-layer\s*\{[^}]*z-index:\s*(\d+)/.exec(css)![1])).toBeGreaterThan(2);
    expect(css).toMatch(/\.ghost-layer\s*\{[^}]*position:\s*fixed/);
    const ghosts = [...layer.querySelectorAll<HTMLElement>("[data-ghost]")];
    expect(ghosts.map((g) => Number(g.dataset["delay"]))).toEqual([0, 67, 133, 200]);
    // sample one ghost over time: it starts at the deck and ends exactly on slot 0 (centre 76,140 from centre 945,660)
    const fl = flights().slice(-4);
    fl[0]!.onUpdate(0);
    expect(ghosts[0]!.style.transform).toContain("translate(0.00px, 0.00px)");
    const seen: number[] = [];
    for (const t of [0.25, 0.5, 0.75, 1]) {
      fl[0]!.onUpdate(t);
      seen.push(Number(/translate\(([-\d.]+)px/.exec(ghosts[0]!.style.transform)![1]));
    }
    expect(seen[3]).toBeCloseTo(76 - 945, 1);
    // they land in slot order; each landing shows its card and moves the count on
    await act(async () => fl[0]!.onComplete());
    expect(items.map((i) => i.hasAttribute("data-moving"))).toEqual([false, true, true, true]);
    expect(screen.getByTestId("count-life").textContent).toBe("1");
    await act(async () => fl[1]!.onComplete());
    expect(items.map((i) => i.hasAttribute("data-moving"))).toEqual([false, false, true, true]);
    expect(screen.getByTestId("count-life").textContent).toBe("2");
    await waitFor(() => expect(items[0]).toHaveAttribute("data-landed"));
    await act(async () => fl[2]!.onComplete());
    await act(async () => fl[3]!.onComplete());
    expect(items.some((i) => i.hasAttribute("data-moving"))).toBe(false);
    expect(screen.getByTestId("count-life").textContent).toBe("4");
    expect(screen.queryByTestId("ghost-layer")).toBeNull();
  });

  it("re-rendering with the same moves does not fly them again", () => {
    const { ui } = setup();
    const moves = [move];
    const { rerender } = render(ui({ where: "hand", moves: undefined, view: viewOf() }));
    rerender(ui({ where: "board", moves, view: viewOf() }));
    flight.mockClear();
    rerender(ui({ where: "board", moves, view: viewOf() }));
    rerender(ui({ where: "board", moves, view: viewOf() }));
    expect(flight).not.toHaveBeenCalled();
  });

  it("a DON the player took from the middle of the row: the flight starts at that card, and the origin is used once", () => {
    function Dons({ at, moves, origins }: { at: "before" | "after"; moves: MoveView[] | undefined; origins: React.RefObject<Map<number, number>> }) {
      const anim = useCardAnimations({ moves, view: viewOf(), pack: FAKE_PACK, origins });
      return (
        <div>
          {[11, 12, 13].map((h) => (at === "before" || h !== 11) && <button key={h} type="button" data-card-handle={h} data-pos={`${100 + (h - 11) * 30},800,60,84`}>don {h}</button>)}
          <button type="button" data-card-handle={5} data-pos="400,300,60,84">unit</button>
          {at === "after" && <button type="button" data-card-handle={11} data-pos="400,380,60,14">attached don</button>}
          <div data-attached-under={5} data-pos="400,380,60,14" />
          {anim}
        </div>
      );
    }
    const give: MoveView = { from: { seat: 0, zone: "cost-area" }, to: { seat: 0, zone: "character", host: 5 }, handle: 11, face_from: true, face_to: true };
    const services = createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
    services.settings.setState({ cardAnimations: true, animSpeed: "normal" });
    const origins = createRef<Map<number, number>>() as { current: Map<number, number> };
    origins.current = new Map([[11, 13]]);
    const ui = (at: "before" | "after", moves?: MoveView[]) => (
      <ServicesProvider services={services}>
        <Dons at={at} moves={moves} origins={origins} />
      </ServicesProvider>
    );
    const { rerender } = render(ui("before"));
    rerender(ui("after", [give]));
    const ghost = screen.getByTestId("ghost-layer").querySelector<HTMLElement>("[data-ghost='11']")!;
    // DON 13 stood at x = 160 (not 11 at 100)
    expect(ghost.style.left).toBe("160px");
    expect(ghost.style.top).toBe("800px");
    expect(origins.current.size).toBe(0);
  });
});
