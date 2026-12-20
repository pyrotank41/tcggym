import { act, screen } from "@testing-library/react";
import { useState } from "react";
import { FAKE_PACK } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { renderWith } from "../test/helpers.tsx";
import { PREVIEW_CLEAR_MS, PreviewContext, PreviewPanel, usePreviewState, usePreviewSetter } from "./Preview.tsx";

function Card({ id }: { id: string }) {
  const set = usePreviewSetter();
  const info = FAKE_PACK.cards.find((c) => c.id === id);
  return <div data-testid={`card-${id}`} onMouseEnter={(e) => set({ info, id }, e.currentTarget)} onMouseLeave={() => set(null)}>{id}</div>;
}
const [a, b] = FAKE_PACK.cards;

/** A board that re-renders when "update" is pressed, like a new position of the game. */
function Board() {
  const [card, set] = usePreviewState();
  const [n, setN] = useState(0);
  const [gone, setGone] = useState(false);
  return (
    <PreviewContext.Provider value={set}>
      <button type="button" onClick={() => setN(n + 1)}>update</button>
      <button type="button" onClick={() => setGone(true)}>remove</button>
      <div data-position={n}>{!gone && <Card id={a!.id} />}<Card id={b!.id} /></div>
      <PreviewPanel card={card} pack={FAKE_PACK} />
    </PreviewContext.Provider>
  );
}
const heading = () => screen.queryByRole("heading", { level: 2 })?.textContent;

describe("the hover preview stays put", () => {
  it("is kept through unrelated board updates while the pointer stays on the card", () => {
    vi.useFakeTimers();
    renderWith(<Board />);
    act(() => { screen.getByTestId(`card-${a!.id}`).dispatchEvent(new MouseEvent("mouseover", { bubbles: true })); });
    // a new position arrives: the same card is present (no pointer event is sent for the pointer standing still)
    act(() => { screen.getByRole("button", { name: "update" }).click(); });
    act(() => { vi.advanceTimersByTime(PREVIEW_CLEAR_MS * 5); });
    expect(heading()).toBe(a!.name);
    vi.useRealTimers();
  });

  it("a re-mount under the pointer (leave then enter) does not flicker or clear", () => {
    vi.useFakeTimers();
    renderWith(<Board />);
    const el = screen.getByTestId(`card-${a!.id}`);
    act(() => { el.dispatchEvent(new MouseEvent("mouseover", { bubbles: true })); });
    expect(heading()).toBe(a!.name);
    act(() => { el.dispatchEvent(new MouseEvent("mouseout", { bubbles: true })); });
    act(() => { vi.advanceTimersByTime(PREVIEW_CLEAR_MS / 2); });
    expect(heading()).toBe(a!.name);
    act(() => { screen.getByTestId(`card-${a!.id}`).dispatchEvent(new MouseEvent("mouseover", { bubbles: true })); });
    act(() => { vi.advanceTimersByTime(PREVIEW_CLEAR_MS * 2); });
    expect(heading()).toBe(a!.name);
    vi.useRealTimers();
  });

  it("clears after the pointer really leaves, and changes when another card is hovered", () => {
    vi.useFakeTimers();
    renderWith(<Board />);
    const over = (id: string) => act(() => { screen.getByTestId(`card-${id}`).dispatchEvent(new MouseEvent("mouseover", { bubbles: true })); });
    const out = (id: string) => act(() => { screen.getByTestId(`card-${id}`).dispatchEvent(new MouseEvent("mouseout", { bubbles: true })); });
    over(a!.id);
    out(a!.id);
    over(b!.id);
    act(() => { vi.advanceTimersByTime(PREVIEW_CLEAR_MS * 2); });
    expect(heading()).toBe(b!.name);
    out(b!.id);
    act(() => { vi.advanceTimersByTime(PREVIEW_CLEAR_MS * 2); });
    expect(heading()).toBeUndefined();
    vi.useRealTimers();
  });

  it("clears when the hovered card disappears without any pointer movement", () => {
    vi.useFakeTimers();
    renderWith(<Board />);
    act(() => { screen.getByTestId(`card-${a!.id}`).dispatchEvent(new MouseEvent("mouseover", { bubbles: true })); });
    // the card is removed from the board (no mouseleave is ever sent for it)
    act(() => { screen.getByRole("button", { name: "remove" }).click(); });
    act(() => { vi.advanceTimersByTime(PREVIEW_CLEAR_MS * 5); });
    expect(screen.queryByTestId(`card-${a!.id}`)).toBeNull();
    expect(heading()).toBeUndefined();
    vi.useRealTimers();
  });
});

it("keeps printed wording and Trigger in order under the card", () => {
  const rules = "[On Play] Draw a card.\n[Trigger] Return this card.";
  const { container } = renderWith(<PreviewPanel card={{ info: { ...a!, text: rules } }} pack={FAKE_PACK} stacked />);
  const text = screen.getByLabelText("Card text");
  expect(text.textContent).toBe(rules);
  expect(text.querySelector(".rule-trigger")?.textContent).toBe("[Trigger]");
  expect(container.querySelector(".pv-card")!.compareDocumentPosition(text) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

it.each([true, false])("keeps printed rules and named effects without exposing timing IDs (stacked %s)", stacked => {
  const text = "When an opponent attacks: draw 1 card.";
  const effects = ["on-opponent-attack", "custom-timing", "activate"].map(trigger => ({ trigger, optional: false, cost: null }));
  const { container } = renderWith(<PreviewPanel stacked={stacked} card={{ info: { ...a!, text, effects } }} pack={FAKE_PACK} />);
  expect(screen.getByLabelText("Card text")).toHaveTextContent(text);
  expect(container).not.toHaveTextContent(/on-opponent-attack|custom-timing/);
  expect(screen.getByText("Activated ability (free)")).toBeVisible();
});
