import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, type DeckRulesInfo, type LocalDeck } from "@tcggym/engine-client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DeckShowcase } from "./DeckShowcase.tsx";
import { DeckViewer } from "./DeckViewer.tsx";
import { inferredRules } from "../lib/decks.ts";
import { renderApp, renderWith } from "../test/helpers.tsx";

const rules: DeckRulesInfo = { ...inferredRules(FAKE_PACK), leader_kind: "spell" };
const deck: LocalDeck = { id: "a", name: "Mossy [X-1]", cards: [["F-002", 4], ["F-003", 1], ["F-001", 7], ["F-005", 1]] };
const big = () => screen.getByRole("region", { name: /^Big card/ });
const stack = (name: string | RegExp) => screen.getByRole("button", { name });
const point = (el: Element, x: number) => fireEvent.pointerMove(el, { clientX: x, clientY: 5 });

beforeEach(() => {
  Object.defineProperties(HTMLDialogElement.prototype, {
    showModal: { configurable: true, value(this: HTMLDialogElement) { this.open = true; } },
    close: { configurable: true, value(this: HTMLDialogElement) { this.open = false; this.dispatchEvent(new Event("close")); } },
  });
  // jsdom has no pointer events with coordinates.
  vi.stubGlobal("PointerEvent", MouseEvent);
});
afterEach(() => {
  Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
  Reflect.deleteProperty(HTMLDialogElement.prototype, "close");
  vi.unstubAllGlobals();
});

describe("DeckShowcase", () => {
  it("starts on the Leader and says every card's copies", () => {
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} onClose={() => undefined} />);
    expect(screen.getByRole("dialog", { name: "Mossy" })).toBeInTheDocument();
    expect(screen.getByText("12 cards")).toBeInTheDocument();
    expect(big()).toHaveAccessibleName("Big card: Zap");
    const stacks = within(screen.getByRole("list", { name: "Cards in this deck" })).getAllByRole("button");
    expect(stacks[0]).toHaveAccessibleName("Zap, Leader");
    expect(stacks[0]).toHaveFocus();
    expect(stack("Stone Warden, 4 copies").querySelectorAll(".showcase-copy")).toHaveLength(4);
    expect(stack("Glow Moth, 1 copy")).toBeInTheDocument();
    // More copies than the stack can show: the number is written on it.
    expect(stack(/, 7 copies$/)).toHaveTextContent("×7");
  });
  it("starts on the first card in a game without a Leader, before the rules load", () => {
    renderWith(<DeckShowcase pack={FAKE_PACK} deck={deck} onClose={() => undefined} />);
    expect(screen.getByText("13 cards")).toBeInTheDocument();
    expect(big()).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Leader/ })).toBeNull();
  });
  it("shows the card under the pointer and keeps it when the pointer leaves", () => {
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} onClose={() => undefined} />);
    point(stack(/^Glow Moth/), 10);
    // The pointer was already resting there when the view opened.
    point(stack(/^Glow Moth/), 10);
    expect(big()).toHaveAccessibleName("Big card: Zap");
    point(stack(/^Glow Moth/), 11);
    expect(big()).toHaveAccessibleName("Big card: Glow Moth");
    point(screen.getByRole("dialog"), 400);
    expect(big()).toHaveAccessibleName("Big card: Glow Moth");
    expect(stack(/^Glow Moth/)).toHaveAttribute("aria-current", "true");
  });
  it("follows clicks and arrow keys", async () => {
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} onClose={() => undefined} />);
    await userEvent.click(stack(/^Stone Warden/));
    expect(big()).toHaveAccessibleName("Big card: Stone Warden");
    await userEvent.keyboard("{Home}");
    expect(big()).toHaveAccessibleName("Big card: Zap");
    await userEvent.keyboard("{ArrowRight}");
    expect(big()).not.toHaveAccessibleName("Big card: Zap");
    expect(document.activeElement).toHaveAttribute("aria-current", "true");
  });
  it("remembers the camera space, and closes", async () => {
    const onClose = vi.fn();
    const { services } = renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} onClose={onClose} />);
    await userEvent.click(stack("Camera space"));
    expect(stack("Camera space")).toHaveAttribute("aria-pressed", "true");
    expect(services.settings.getState().cameraSpace).toBe(true);
    expect(JSON.parse(localStorage.getItem("tcggym.settings")!).cameraSpace).toBe(true);
    await userEvent.click(stack("Close"));
    expect(onClose).toHaveBeenCalledOnce();
  });
  it("opens over the deck popup, and Escape leaves the popup open", async () => {
    const onClose = vi.fn();
    renderWith(<DeckViewer pack={FAKE_PACK} rules={rules} deck={deck} others={[]} onClose={onClose} />);
    await userEvent.click(stack("Show whole deck"));
    expect(screen.getByRole("dialog", { name: "Mossy" })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(onClose).not.toHaveBeenCalled();
  });
  it("opens from a saved deck and a ready-made one in Decks without changing them", async () => {
    const { services } = renderApp({ path: "/hub?tab=decks" });
    services.profile.getState().putDeck(FAKE_PACK.game, deck);
    services.library.getState().select(FAKE_PACK);
    const before = JSON.stringify(services.profile.getState().decks);
    await userEvent.click(await screen.findByRole("button", { name: "Show whole deck: Mossy [X-1]" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Mossy" })).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: `Show whole deck: ${FAKE_PACK.decks[0]!.name}` }));
    expect(screen.getByRole("list", { name: "Cards in this deck" })).toBeInTheDocument();
    expect(JSON.stringify(services.profile.getState().decks)).toBe(before);
  });
});
