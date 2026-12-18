import { StrictMode } from "react";
import { act, render, screen } from "@testing-library/react";
import { animate } from "motion";
import { FAKE_PACK, FakeClient, type CardView, type MoveView, type PendingObs, type View } from "@tcggym/engine-client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useCardAnimations } from "./AnimationLayer.tsx";
import { ServicesProvider, createServices } from "../app/context.tsx";
import { testPlatform } from "../test/helpers.tsx";

vi.mock("motion", () => ({ animate: vi.fn() }));
const flight = animate as unknown as ReturnType<typeof vi.fn>;
type Opts = { onUpdate: (t: number) => void; onComplete: () => void };
const flights = () => flight.mock.calls.map((c) => c[2] as Opts);

const cardId = FAKE_PACK.cards[0]!.id;
const card = { handle: 7, id: cardId, rested: false } as unknown as CardView;
const viewOf = (viewer: number, prompt: boolean): View =>
  ({ viewer, turn: 1, active: 1, phase: "main", decision_maker: viewer, result: null, prompt: prompt ? { purpose: "taken", options: [] } : null, legal_choices: [], players: [{ seat: 0, alive: true, counters: [], zones: viewer === 0 ? [{ name: "hand", count: 1, cards: [card] }] : [{ name: "hand", count: 1 }] }] }) as unknown as View;
const move: MoveView = { from: { seat: 0, zone: "life" }, to: { seat: 0, zone: "hand" }, handle: 7, face_from: false, face_to: true };
const own: PendingObs[] = [{ kind: "taken", player: 0, source: 7, card: cardId }];
const theirs: PendingObs[] = [{ kind: "taken", player: 0, source: null, card: null }];

function Harness({ moves, view, pending }: { moves: MoveView[] | undefined; view: View; pending: PendingObs[] }) {
  const anim = useCardAnimations({ moves, view, pack: FAKE_PACK, pending });
  return (
    <div>
      {/* the life stack: two slots left, drawn sideways */}
      <div data-zone-box="0:life" data-draw="stack" data-pos="10,100,112,300" data-card-w="112" data-card-h="80">
        <div data-slot-index="0" data-pos="10,100,112,80" />
        <div data-slot-index="1" data-pos="10,150,112,80" />
      </div>
      <div data-zone-box="0:hand" data-pos="10,500,200,120" />
      <button type="button" data-card-handle="7" data-pos="20,520,80,112">card</button>
      {anim}
    </div>
  );
}

beforeEach(() => {
  flight.mockReset();
  flight.mockImplementation(() => ({ stop: vi.fn() }));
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
  services.settings.setState({ cardAnimations: true, animSpeed: "normal", ...settings });
  return (p: Parameters<typeof Harness>[0]) => (
    <StrictMode>
      <ServicesProvider services={services}>
        <Harness {...p} />
      </ServicesProvider>
    </StrictMode>
  );
}

describe("a taken card turned face up in place while its owner decides", () => {
  it("shows the face over the stack, keeps the card out of the hand and flies nothing until the answer", () => {
    const ui = setup();
    const { rerender } = render(ui({ moves: undefined, view: viewOf(0, false), pending: [] }));
    rerender(ui({ moves: [move], view: viewOf(0, true), pending: own }));
    const flipEl = screen.getByTestId("taken-flip");
    expect(flipEl.querySelector("[data-testid='taken-flip-face'] .card-face")).not.toBeNull();
    // over the top (last) slot of the stack, the sideways box turned a quarter turn
    expect(flipEl.style.transform).toBe("rotate(90deg)");
    expect(flipEl).toHaveAttribute("data-flip-ms", "480");
    expect(screen.getByRole("button", { name: "card" })).toHaveAttribute("data-moving");
    expect(screen.getByTestId("ghost-layer").querySelectorAll("[data-ghost]")).toHaveLength(0);
    expect(flights()).toHaveLength(0);
  });

  it("after the answer the card flies from where it was shown to the hand, then shows again", async () => {
    const ui = setup();
    const { rerender } = render(ui({ moves: undefined, view: viewOf(0, false), pending: [] }));
    rerender(ui({ moves: [move], view: viewOf(0, true), pending: own }));
    rerender(ui({ moves: [], view: viewOf(0, false), pending: [] }));
    expect(screen.queryByTestId("taken-flip")).toBeNull();
    const ghost = screen.getByTestId("ghost-layer").querySelector<HTMLElement>("[data-ghost='7']")!;
    expect(ghost).not.toBeNull();
    // starts at the top slot (centre 66,190), upright size 80x112 as the stack's card turned
    expect(Number.parseFloat(ghost.style.left) + Number.parseFloat(ghost.style.width) / 2).toBeCloseTo(66);
    await act(async () => flights().at(-1)!.onComplete());
    expect(screen.getByRole("button", { name: "card" })).not.toHaveAttribute("data-moving");
  });

  it("the opponent's view: no face, no overlay, and the ordinary flight is not held", () => {
    const ui = setup();
    const { rerender } = render(ui({ moves: undefined, view: viewOf(1, false), pending: [] }));
    rerender(ui({ moves: [{ ...move, handle: null }], view: viewOf(1, true), pending: theirs }));
    expect(screen.queryByTestId("taken-flip")).toBeNull();
    expect(document.querySelector("[data-testid='ghost-layer'] .card-face")).toBeNull();
  });

  it("with card animations off (the reduced-motion default) the face is shown without turning, nothing is hidden", () => {
    const ui = setup({ cardAnimations: false });
    const { rerender } = render(ui({ moves: undefined, view: viewOf(0, false), pending: [] }));
    rerender(ui({ moves: [move], view: viewOf(0, true), pending: own }));
    expect(screen.getByTestId("taken-flip")).toHaveAttribute("data-flip-ms", "0");
    expect(screen.getByRole("button", { name: "card" })).not.toHaveAttribute("data-moving");
  });

  it("the turn follows the speed setting", () => {
    const ui = setup({ animSpeed: "fast" });
    const { rerender } = render(ui({ moves: undefined, view: viewOf(0, false), pending: [] }));
    rerender(ui({ moves: [move], view: viewOf(0, true), pending: own }));
    expect(screen.getByTestId("taken-flip")).toHaveAttribute("data-flip-ms", "240");
  });
});
