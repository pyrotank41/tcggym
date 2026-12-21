import { fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, type DeckRulesInfo, type LocalDeck } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { DeckViewer, deckDifference } from "./DeckViewer.tsx";
import { inferredRules } from "../lib/decks.ts";
import { renderWith } from "../test/helpers.tsx";

const pack = FAKE_PACK;
const mk = (id: string, cards: [string, number][]): LocalDeck => ({ id, name: id.toUpperCase(), cards });
const a = mk("a", [["F-001", 1], ["F-002", 3], ["F-003", 2]]);
const b = mk("b", [["F-001", 1], ["F-002", 1], ["F-003", 2], ["F-005", 1]]);
const rules: DeckRulesInfo = { ...inferredRules(pack), leader_kind: "creature" };
const base = { pack, rules, formatLabel: "Standard Regulation", onClose: () => undefined };

describe("deckDifference", () => {
  it("counts adds and removals, omits unchanged, sorted by id", () => {
    expect(deckDifference(a, b)).toEqual([{ id: "F-002", change: 2 }, { id: "F-005", change: -1 }]);
    expect(deckDifference(a, a)).toEqual([]);
  });
});

describe("DeckViewer", () => {
  it("shows count tiles and the card total", () => {
    renderWith(<DeckViewer {...base} deck={a} others={[]} />);
    expect(screen.getByLabelText("Stone Warden ×3")).toBeInTheDocument();
    expect(screen.getByLabelText("Glow Moth ×2")).toBeInTheDocument();
    expect(screen.getByText("5 cards")).toBeInTheDocument();
  });
  it("leaves the Leader and cards the rules add out of the total", () => {
    renderWith(<DeckViewer {...base} rules={{ ...rules, leader_kind: "spell", fixed_cards: [["F-003", 2]] }} deck={mk("d", [["F-005", 1], ["F-002", 3], ["F-003", 2]])} others={[]} />);
    expect(screen.getByText("3 cards")).toBeInTheDocument();
    expect(screen.getByLabelText("Glow Moth ×2")).toBeInTheDocument();
  });
  it("says allowed or not allowed", () => {
    const ok = renderWith(<DeckViewer {...base} deck={a} others={[]} rules={{ ...rules, banned: [] }} />);
    expect(screen.getByTestId("deck-viewer-legal")).toHaveTextContent(/^(Allowed|Not allowed) in Standard Regulation/);
    ok.unmount();
    renderWith(<DeckViewer {...base} deck={a} others={[]} rules={{ ...rules, banned: ["F-002"] }} />);
    expect(screen.getByTestId("deck-viewer-legal")).toHaveTextContent("Not allowed in Standard Regulation");
  });
  it("describes the difference against a same-leader deck", () => {
    renderWith(<DeckViewer {...base} deck={a} others={[a, b]} />);
    expect(screen.getByTestId("deck-viewer-diff")).toHaveTextContent("Compared with B: This one has +2 Stone Warden, −1 Zap");
  });
  it("says same cards when identical", () => {
    renderWith(<DeckViewer {...base} deck={a} others={[{ ...a, id: "c", name: "Copy" }]} />);
    expect(screen.getByTestId("deck-viewer-diff")).toHaveTextContent("Same cards as Copy");
  });
  it("buttons and backdrop call back; Edit hidden when ready-made", async () => {
    const onUse = vi.fn(), onEdit = vi.fn(), onClose = vi.fn();
    const r = renderWith(<DeckViewer {...base} deck={a} others={[]} onUse={onUse} onEdit={onEdit} onClose={onClose} />);
    await userEvent.click(screen.getByRole("button", { name: "Use this deck" }));
    await userEvent.click(screen.getByRole("button", { name: "Edit in Decks" }));
    await userEvent.click(screen.getAllByRole("button", { name: "Close" }).at(-1)!);
    expect(onUse).toHaveBeenCalledOnce(); expect(onEdit).toHaveBeenCalledOnce(); expect(onClose).toHaveBeenCalledOnce();
    fireEvent.mouseDown(screen.getByTestId("sheet-backdrop"));
    expect(onClose).toHaveBeenCalledTimes(2);
    r.unmount();
    renderWith(<DeckViewer {...base} deck={a} others={[]} readyMade onEdit={onEdit} />);
    expect(screen.queryByRole("button", { name: "Edit in Decks" })).toBeNull();
  });
  it("copies the deck in the OPTCG Sim format, Leader first", async () => {
    const write = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
    const deck = mk("c", [["F-002", 3], ["F-005", 1], ["F-003", 2]]);
    renderWith(<DeckViewer {...base} rules={{ ...rules, leader_kind: "spell" }} deck={deck} others={[]} />);
    await userEvent.click(screen.getByRole("button", { name: "Copy deck" }));
    expect(write).toHaveBeenCalledWith("1xF-005\n3xF-002\n2xF-003");
    expect(screen.getByRole("status")).toHaveTextContent("Deck copied. Paste it into OPTCG Sim or a deck site.");
  });
  it("shows the list to copy by hand when the clipboard is unavailable", async () => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async () => { throw new Error("denied"); } }, configurable: true });
    renderWith(<DeckViewer {...base} deck={a} others={[]} />);
    await userEvent.click(screen.getByRole("button", { name: "Copy deck" }));
    expect(screen.getByRole("status")).toHaveTextContent("Couldn't reach the clipboard");
    expect(screen.getByLabelText("Deck list")).toHaveValue("1xF-001\n3xF-002\n2xF-003");
  });
  it("copies a ready-made deck into your decks to edit", async () => {
    const { services } = renderWith(<DeckViewer {...base} deck={{ ...a, name: "Starter Sample (a note)" }} others={[]} readyMade />);
    await userEvent.click(screen.getByRole("button", { name: "Copy to your decks" }));
    const saved = services.profile.getState().decks[pack.game]!;
    expect(saved).toHaveLength(1);
    expect(saved[0]).toMatchObject({ name: "Starter Sample", cards: a.cards });
    expect(saved[0]!.id).not.toBe(a.id);
    expect(screen.getByRole("status")).toHaveTextContent('Saved a copy as "Starter Sample" in your decks.');
  });
});
