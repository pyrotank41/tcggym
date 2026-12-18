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
});
