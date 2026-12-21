import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, type PackInfo, type View } from "@tcggym/engine-client";
import { beforeAll, afterAll, describe, expect, it, vi } from "vitest";
import { ServicesProvider } from "../app/context.tsx";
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
    const take = within(dialog).getByRole("button", { name: "Add to hand" });
    expect(take).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: /2 of 2/ }));
    await user.click(screen.getByText("View board"));
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(screen.getByText("Show cards"));
    expect(within(dialog).getByRole("button", { name: /2 of 2/ })).toHaveAttribute("aria-pressed", "true");
    expect(take).toHaveTextContent(card.name);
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
  it.each([["bottom-order", 4], ["top-order", 2]] as const)("confirms the reordered %s strip (%i cards)", async (purpose, count) => {
    const user = userEvent.setup();
    const choose = vi.fn();
    const order = vi.fn();
    const original = question(purpose, count);
    const { rerender, services } = renderWith(<PromptPanel pack={pack} view={original} pending={[]} onChoose={choose} onOrder={order} />);
    const dialog = screen.getByRole("dialog");
    const gallery = within(dialog).getByRole("group", { name: "Draw order" });
    const buttons = within(gallery).getAllByRole("button");
    const transfer = { setData: vi.fn() };
    expect(within(dialog).getByText("Drawn first")).toBeVisible();
    expect(within(dialog).getByText(purpose === "bottom-order" ? "Bottom card" : "Drawn last")).toBeVisible();
    expect(within(dialog).queryByText("Take none")).toBeNull();

    fireEvent.dragStart(buttons[count - 1]!, { dataTransfer: transfer });
    fireEvent.dragOver(buttons[0]!, { dataTransfer: transfer });
    fireEvent.drop(buttons[0]!, { dataTransfer: transfer });
    expect(within(gallery).getAllByRole("button")[0]).toBe(buttons[count - 1]);
    fireEvent.click(dialog, { clientX: 0, clientY: 0 });
    expect(screen.queryByRole("dialog")).toBeNull();
    rerender(<ServicesProvider services={services}>
      <PromptPanel pack={pack} view={structuredClone(original)} pending={[]} onChoose={choose} onOrder={order} />
    </ServicesProvider>);
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show cards" }));
    expect(within(gallery).getAllByRole("button")[0]).toBe(buttons[count - 1]);

    if (count === 4) {
      const right = within(dialog).getByRole("button", { name: "Move selected card right" });
      right.focus();
      await user.keyboard(" ");
      expect(within(gallery).getAllByRole("button")[1]).toBe(buttons[3]);
    }
    expect(order).not.toHaveBeenCalled();
    expect(choose).not.toHaveBeenCalled();
    await user.dblClick(within(dialog).getByRole("button", { name: "Confirm order" }));
    expect(order).toHaveBeenCalledExactlyOnceWith(count === 4 ? [10, 13, 11, 12] : [11, 10]);
  });

  it("can drag the panel without changing the pending choice", () => {
    const choose = vi.fn();
    renderWith(<PromptPanel pack={pack} view={question()} pending={[]} onChoose={choose} />);
    const dialog = screen.getByRole("dialog");
    const grip = within(dialog).getByRole("heading").parentElement!;
    grip.setPointerCapture = vi.fn();
    vi.spyOn(dialog, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 100, 300, 200));
    fireEvent(grip, new MouseEvent("pointerdown", { bubbles: true, button: 0, clientX: 140, clientY: 120 }));
    fireEvent(grip, new MouseEvent("pointermove", { bubbles: true, clientX: 200, clientY: 150 }));
    expect(dialog.style.getPropertyValue("--panel-x")).toBe("310px");
    expect(dialog.style.getPropertyValue("--panel-y")).toBe("230px");
    expect(choose).not.toHaveBeenCalled();
  });

  it("keeps a real decline available even on an unusual order prompt", async () => {
    const choose = vi.fn();
    const order = vi.fn();
    const view = question("bottom-order");
    view.prompt!.options.push({ kind: "no" });
    view.legal_choices.push({ type: "answer", yes: false });
    renderWith(<PromptPanel pack={pack} view={view} pending={[]} onChoose={choose} onOrder={order} />);
    expect(screen.queryByRole("button", { name: "Confirm order" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Take none" }));
    expect(choose).toHaveBeenCalledExactlyOnceWith({ type: "answer", yes: false });
    expect(order).not.toHaveBeenCalled();
  });
  it("names a play-from-deck choice without claiming the card goes to hand", async () => {
    const choose = vi.fn();
    const playingPack = {
      ...pack,
      cards: [{ ...card, effects: [{ trigger: "on-play", cost: null, optional: false,
        steps: ["Play a card from the cards you look at"] }] }, ...pack.cards.slice(1)],
    };
    renderWith(<PromptPanel pack={playingPack} view={question()} onChoose={choose}
      pending={[{ kind: "effect", player: 0, source: 200, detail: { card: card.id, effect: 0 } }]} />);
    const user = userEvent.setup();
    expect(screen.getByRole("button", { name: "Play card" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: /2 of 2/ }));
    await user.click(screen.getByRole("button", { name: /^Play card/ }));
    expect(choose).toHaveBeenCalledExactlyOnceWith({ type: "select", card: 11 });
  });

  it("never shows another player's search, even with options supplied", () => {
    renderWith(<PromptPanel pack={pack} view={{ ...question(), decision_maker: 1 }} pending={[]} />);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.querySelector("[data-result]")).toBeNull();
  });
});
