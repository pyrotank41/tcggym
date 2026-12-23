import { fireEvent, screen, within } from "@testing-library/react";
import { useState } from "react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, type DeckRulesInfo, type LocalDeck } from "@tcggym/engine-client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DeckShowcase } from "./DeckShowcase.tsx";
import { DeckTile } from "./deck/DeckTile.tsx";
import { Sheet } from "./Sheet.tsx";
import { deckDifference, inferredRules } from "../lib/decks.ts";
import { renderApp, renderWith } from "../test/helpers.tsx";

const rules: DeckRulesInfo = { ...inferredRules(FAKE_PACK), leader_kind: "spell" };
const deck: LocalDeck = { id: "a", name: "Mossy [X-1]", cards: [["F-002", 4], ["F-003", 1], ["F-001", 7], ["F-005", 1]] };
const plain: DeckRulesInfo = { ...rules, leader_kind: null, kinds: [] };
const full: LocalDeck = { ...FAKE_PACK.decks[0]!, id: "full", name: "Full" };
const big = () => screen.getByRole("region", { name: /^Big card/ });
const stack = (name: string | RegExp) => screen.getByRole("button", { name });
const point = (el: Element, x: number) => fireEvent.pointerMove(el, { clientX: x, clientY: 5 });

// jsdom has no pointer events with coordinates.
beforeEach(() => vi.stubGlobal("PointerEvent", MouseEvent));
afterEach(() => vi.unstubAllGlobals());

describe("DeckShowcase", () => {
  it("starts on the Leader and says every card's copies", () => {
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} onClose={() => undefined} />);
    expect(screen.getByRole("dialog", { name: "Mossy [X-1]" })).toBeInTheDocument();
    expect(screen.getByText(/^12 \/ /)).toBeInTheDocument();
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
  it("closes on Escape without closing what is underneath", async () => {
    const [onClose, under] = [vi.fn(), vi.fn()];
    const Setup = () => {
      const [open, setOpen] = useState(false);
      return <Sheet title="Setup" onClose={under}><button onClick={() => setOpen(true)}>Preview</button>
        {open && <DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} onClose={onClose} />}</Sheet>;
    };
    renderWith(<Setup />);
    await userEvent.click(stack("Preview"));
    await userEvent.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledOnce();
    expect(under).not.toHaveBeenCalled();
  });
  it("keeps the buttons and notes on an unfinished deck, and counts what it has", () => {
    const small = renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} onClose={() => undefined} />);
    expect(screen.getByRole("dialog")).toHaveAttribute("data-stay");
    expect(screen.getByText(/^12 \/ \d+ cards$/)).toBeInTheDocument();
    small.unmount();
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={plain} deck={full} onClose={() => undefined} />);
    expect(screen.getByRole("dialog")).not.toHaveAttribute("data-stay");
  });
  it("opens an empty deck on its Edit button", () => {
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={{ id: "e", name: "Empty", cards: [] }} onClose={() => undefined} onEdit={() => undefined} />);
    expect(screen.getByText("This deck has no cards yet.")).toBeInTheDocument();
    expect(stack("Edit")).toHaveFocus();
    expect(stack("Copy deck")).toBeDisabled();
  });
  it("says allowed, or every reason why not", () => {
    const ok = renderWith(<DeckShowcase pack={FAKE_PACK} rules={plain} formatLabel="Standard Regulation" deck={full} onClose={() => undefined} />);
    expect(screen.getByTestId("deck-legal")).toHaveTextContent(/^Allowed in Standard Regulation$/);
    ok.unmount();
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={{ ...plain, banned: [full.cards[0]![0]] }} deck={{ ...full, cards: [...full.cards, ["nope", 1]] }} onClose={() => undefined} />);
    expect(screen.getByTestId("deck-legal")).toHaveTextContent(/^Not allowed/);
    expect(screen.getByTestId("deck-legal")).toHaveTextContent(/is banned/);
    expect(screen.getByTestId("deck-legal")).toHaveTextContent("Unknown card nope.");
  });
  it("compares with another of the player's decks with the same Leader", () => {
    const twin: LocalDeck = { id: "b", name: "Twin", cards: [["F-005", 1], ["F-002", 2], ["F-003", 1], ["F-001", 8]] };
    const r = renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} others={[deck, twin]} onClose={() => undefined} />);
    expect(screen.getByTestId("deck-difference")).toHaveTextContent(/^Compared with Twin: −1 .+, \+2 Stone Warden$/);
    r.unmount();
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} others={[{ ...deck, id: "c", name: "Copy" }]} onClose={() => undefined} />);
    expect(screen.getByTestId("deck-difference")).toHaveTextContent("Same cards as Copy");
  });
  it("offers the same actions in the same place for every deck", async () => {
    const [onUse, onEdit] = [vi.fn(), vi.fn()];
    const own = renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} onClose={() => undefined} onUse={onUse} onEdit={onEdit} />);
    const buttons = () => within(screen.getByRole("banner", { hidden: true })).getAllByRole("button").map((b) => b.textContent);
    expect(buttons()).toEqual(["Camera space", "Copy deck", "Edit", "Use this deck", "Close"]);
    await userEvent.click(stack("Use this deck"));
    await userEvent.click(stack("Edit"));
    expect(onUse).toHaveBeenCalledOnce(); expect(onEdit).toHaveBeenCalledOnce();
    own.unmount();
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={deck} readyMade onClose={() => undefined} onEdit={onEdit} />);
    expect(buttons()).toEqual(["Camera space", "Copy deck", "Edit a copy", "Close"]);
  });
  it("copies the list Leader first, or shows it when the clipboard is unavailable", async () => {
    const write = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
    renderWith(<DeckShowcase pack={FAKE_PACK} rules={rules} deck={{ ...deck, cards: [["F-002", 3], ["F-005", 1]] }} onClose={() => undefined} />);
    await userEvent.click(stack("Copy deck"));
    expect(write).toHaveBeenCalledWith("1xF-005\n3xF-002");
    expect(screen.getByRole("status")).toHaveTextContent("Deck copied.");
    write.mockRejectedValueOnce(new Error("denied"));
    await userEvent.click(stack("Copy deck"));
    expect(screen.getByRole("status")).toHaveTextContent("Couldn't reach the clipboard");
    expect(screen.getByLabelText("Deck list")).toHaveValue("1xF-005\n3xF-002");
  });
  it("opens from an own deck and a ready-made one in Decks in the same way, without changing them", async () => {
    const { services } = renderApp({ path: "/hub?tab=decks" });
    services.profile.getState().putDeck(FAKE_PACK.game, deck);
    services.library.getState().select(FAKE_PACK);
    const before = JSON.stringify(services.profile.getState().decks);
    const ready = FAKE_PACK.decks[0]!;
    for (const [name, label, saved] of [[deck.name, "Edit", deck.name], [ready.name, "Edit a copy", ready.name]] as const) {
      const tile = await screen.findByRole("button", { name: (n) => n.startsWith(`View ${name},`) });
      expect(tile).toHaveClass("deck-tile");
      await userEvent.click(tile);
      expect(screen.getByRole("list", { name: "Cards in this deck" })).toBeInTheDocument();
      await userEvent.click(stack(label));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(screen.getByLabelText("Deck name")).toHaveValue(saved);
      await userEvent.click(stack("Back to decks"));
    }
    expect(JSON.stringify(services.profile.getState().decks)).toBe(before);
  });
});

describe("DeckTile", () => {
  const tile = (d: LocalDeck, r: DeckRulesInfo, readyMade = false) => {
    const { unmount } = renderWith(<ul><DeckTile pack={FAKE_PACK} rules={r} deck={d} readyMade={readyMade} byId={new Map(FAKE_PACK.cards.map((c) => [c.id, c]))} onOpen={() => undefined} /></ul>);
    const name = screen.getByRole("button").getAttribute("aria-label");
    const back = !!document.querySelector(".cb");
    unmount();
    return { name, back };
  };
  it("names the deck, one detail and what is wrong", () => {
    expect(tile({ ...deck, name: "Mossy", cards: [["F-005", 1], ["F-002", 4]] }, rules).name).toMatch(/^View Mossy, Zap, Unfinished · 4 \/ \d+ cards$/);
    expect(tile(deck, rules, true).name).toMatch(/^View Mossy, X-1 · Zap, /);
    expect(tile(full, plain).name).toMatch(/^View Full, \d+ cards$/);
    expect(tile(full, { ...plain, banned: [full.cards[0]![0]] }).name).toMatch(/, Not allowed · .+ is banned\.$/);
  });
  it("uses a card in a game without Leaders and a card back while the Leader is missing", () => {
    expect(tile(full, plain).back).toBe(false);
    expect(tile({ ...deck, cards: [["F-002", 4]] }, rules)).toMatchObject({ back: true, name: expect.stringContaining("No Leader yet") });
  });
});

it("counts adds and removals between two decks, sorted by id", () => {
  const other: LocalDeck = { id: "b", name: "B", cards: [["F-002", 2], ["F-005", 1], ["F-001", 7], ["F-003", 2]] };
  expect(deckDifference(deck, other)).toEqual([{ id: "F-002", change: 2 }, { id: "F-003", change: -1 }]);
  expect(deckDifference(deck, deck)).toEqual([]);
});
