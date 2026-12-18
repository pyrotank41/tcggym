import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, type PackInfo, type View } from "@tcggym/engine-client";
import { beforeAll, afterAll, describe, expect, it, vi } from "vitest";
import { renderWith } from "../test/helpers.tsx";
import { PromptPanel } from "./PromptPanel.tsx";

const pack: PackInfo = { ...FAKE_PACK, game: "onepiece" };
const card = pack.cards[0]!;
const question = (purpose = "take-top", count = 2): View => {
  const optional = !purpose.endsWith("-order");
  const cards = Array.from({ length: count }, (_, i) => ({
    kind: "card" as const, id: card.id, card: i + 10, seat: 0, zone: "deck",
  }));
  return {
    viewer: 0, turn: 2, active: 0, decision_maker: 0, phase: "main", players: [], result: null,
    prompt: { purpose, options: [...cards, ...(optional ? [{ kind: "no" as const }] : [])] },
    legal_choices: [...cards.map(o => ({ type: "select" as const, card: o.card })),
      ...(optional ? [{ type: "answer" as const, yes: false }] : [])],
  };
};

describe("One Piece search decisions", () => {
  // jsdom does not implement the native dialog methods.
  beforeAll(() => {
    Object.defineProperties(HTMLDialogElement.prototype, {
      showModal: { configurable: true, value(this: HTMLDialogElement) { this.open = true; } },
      close: { configurable: true, value(this: HTMLDialogElement) { this.open = false; } },
    });
  });
  afterAll(() => {
    Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
    Reflect.deleteProperty(HTMLDialogElement.prototype, "close");
  });

  it("distinguishes two copies, keeps the pick when viewing the board, and submits only on confirmation", async () => {
    const user = userEvent.setup();
    const choose = vi.fn();
    renderWith(<PromptPanel pack={pack} view={question()} pending={[]} onChoose={choose} />);
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByRole("heading")).toHaveFocus();
    const take = within(dialog).getByRole("button", { name: "Take card" });
    expect(take).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: /2 of 2/ }));
    await user.click(screen.getByText("View board"));
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(screen.getByText("Review cards"));
    expect(within(dialog).getByRole("button", { name: /2 of 2/ })).toHaveAttribute("aria-pressed", "true");
    expect(choose).not.toHaveBeenCalled();
    await user.dblClick(take);
    expect(choose).toHaveBeenCalledExactlyOnceWith({ type: "select", card: 11 });
  });
  it.each([0, 2])("uses the offered decline when %i cards match", async count => {
    const choose = vi.fn();
    renderWith(<PromptPanel pack={pack} view={question("search", count)} pending={[]} onChoose={choose} />);
    await userEvent.click(screen.getByText(count ? "Take none" : "Continue"));
    expect(choose).toHaveBeenCalledExactlyOnceWith({ type: "answer", yes: false });
  });
  it("selects the next card in order without offering a decline", async () => {
    const choose = vi.fn();
    renderWith(<PromptPanel pack={pack} view={question("bottom-order")} pending={[]} onChoose={choose} />);
    expect(screen.queryByText("Take none")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: /1 of 2/ }));
    await userEvent.click(screen.getByText("Put on bottom"));
    expect(choose).toHaveBeenCalledExactlyOnceWith({ type: "select", card: 10 });
  });
  it("never shows another player's search, even with options supplied", () => {
    renderWith(<PromptPanel pack={pack} view={{ ...question(), decision_maker: 1 }} pending={[]} />);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.querySelector("[data-result]")).toBeNull();
  });
});
