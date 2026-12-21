import { fireEvent, screen } from "@testing-library/react";
import { FAKE_PACK, type PackInfo, type View } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { renderWith } from "../test/helpers.tsx";
import { choiceKey } from "../lib/choices.ts";
import { PreviewContext } from "./Preview.tsx";
import { PromptPanel } from "./PromptPanel.tsx";

const pack: PackInfo = { ...FAKE_PACK, game: "onepiece", cards: [
  { ...FAKE_PACK.cards[0]!, id: "test-leader", name: "Test Nami", kind: "leader",
    effects: [{ trigger: "on-attacked", cost: null, optional: true, once: null, steps: ["Draw a card"] }] },
  { ...FAKE_PACK.cards[0]!, id: "test-hogback", name: "Test Dr. Hogback",
    effects: [{ trigger: "on-play", cost: null, optional: true, once: null }] },
] };
const base: View = { viewer: 0, decision_maker: 0, active: 1, turn: 3, phase: "main", result: null, players: [], legal_choices: [], prompt: null };

describe("inline ability decisions", () => {
  it.each(["pay-cost", "may"])("keeps %s answers visible without opening a dialog or moving focus", purpose => {
    const choose = vi.fn();
    const board = vi.fn();
    const view: View = { ...base, prompt: { purpose, options: [{ kind: "yes" }, { kind: "no" }] },
      legal_choices: [{ type: "answer", yes: true }, { type: "answer", yes: false }] };
    renderWith(<><button onClick={board}>Board card</button><PromptPanel view={view} pack={pack}
      pending={[{ kind: "effect", player: 0, source: 1, detail: { card: "test-leader", effect: 0 } }]}
      onChoose={choose} /></>);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("Test Nami")).toBeVisible();
    expect(screen.getByText(/When this card is attacked/)).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Board card" }));
    expect(board).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: purpose === "may" ? "Use this step" : "Activate effect" }));
    expect(choose).toHaveBeenLastCalledWith({ type: "answer", yes: true });
    fireEvent.click(screen.getByRole("button", { name: purpose === "may" ? "Skip step" : "Skip effect" }));
    expect(choose).toHaveBeenLastCalledWith({ type: "answer", yes: false });
  });

  it("lets the player reread a Trigger while picking without committing a move", () => {
    const preview = vi.fn();
    const choose = vi.fn();
    const view: View = { ...base, prompt: { purpose: "pick", options: [{ kind: "no" }] },
      legal_choices: [{ type: "answer", yes: false }] };
    const dialog = HTMLDialogElement.prototype;
    const original = Object.getOwnPropertyDescriptor(dialog, "showModal");
    Object.defineProperty(dialog, "showModal", { configurable: true, value(this: HTMLDialogElement) { this.open = true; } });
    try {
      renderWith(<PreviewContext.Provider value={preview}>
        <PromptPanel view={view} pack={pack} onChoose={choose}
          pending={[{ kind: "effect", player: 0, source: 1, detail: { card: "test-leader", effect: 0 } }]} />
      </PreviewContext.Provider>);
      const card = screen.getByRole("button", { name: "View card · Test Nami" });
      fireEvent.mouseEnter(card);
      expect(preview).toHaveBeenCalledWith({ id: "test-leader", info: pack.cards[0] }, card);
      fireEvent.mouseLeave(card);
      expect(preview).toHaveBeenLastCalledWith(null);
      fireEvent.click(card);
      fireEvent(screen.getByRole("dialog", { name: "Test Nami" }), new Event("close"));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(card).toBeVisible();
      expect(choose).not.toHaveBeenCalled();
    } finally {
      if (original) Object.defineProperty(dialog, "showModal", original);
      else Reflect.deleteProperty(dialog, "showModal");
    }
  });

  it("shows all trigger sources and timing even when board clicks are available", () => {
    const choose = vi.fn();
    const choices = [1, 2].map(card => ({ type: "trigger" as const, card, effect: 0 }));
    const view: View = { ...base, prompt: { purpose: "trigger-order", options: choices.map(c =>
      ({ kind: "trigger", card: c.card, effect: c.effect, id: "test-hogback" })) }, legal_choices: choices };
    renderWith(<PromptPanel view={view} pack={pack} pending={[]} onChoose={choose} onTable={new Set(choices.map(choiceKey))} />);
    for (const choice of choices) {
      fireEvent.click(screen.getByRole("button", { name: `Test Dr. Hogback (copy ${choice.card}) · On Play` }));
      expect(choose).toHaveBeenLastCalledWith(choice);
    }
  });

  it("keeps every offered trash card reachable, including the pile's clickable top card", () => {
    const choose = vi.fn();
    const choices = [4, 5].map(card => ({ type: "select" as const, card }));
    const view: View = { ...base, prompt: { purpose: "pick", options: choices.map(c =>
      ({ kind: "card", card: c.card, id: "test-hogback", seat: 0, zone: pack.roles.trash })) }, legal_choices: choices };
    renderWith(<PromptPanel view={view} pack={pack} pending={[]} onChoose={choose} onTable={new Set([choiceKey(choices[1]!)])} />);
    const buttons = screen.getAllByRole("button", { name: "Choose Test Dr. Hogback" });
    expect(buttons).toHaveLength(2);
    buttons.forEach((button, i) => {
      fireEvent.click(button);
      expect(choose).toHaveBeenLastCalledWith(choices[i]);
    });
  });

  it("does not use an unoffered card identity for a hidden trigger", () => {
    const view: View = { ...base, prompt: { purpose: "trigger-order", options: [{ kind: "trigger", card: 7, effect: 0, id: null }] },
      legal_choices: [{ type: "trigger", card: 7, effect: 0 }] };
    renderWith(<PromptPanel view={view} pack={pack} pending={[]} />);
    expect(screen.getByRole("button", { name: "a card · Effect" })).toBeDisabled();
    expect(screen.queryByText(/Test Nami/)).toBeNull();
  });
});
