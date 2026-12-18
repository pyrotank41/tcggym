import { cleanup, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, type Choice, type GameSnapshot, type PackInfo, type PendingObs, type View } from "@tcggym/engine-client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FinalCards } from "./FinalCards.tsx";
import { PromptPanel } from "./PromptPanel.tsx";
import { renderApp, renderWith } from "../test/helpers.tsx";
import { currentAbility, declineText } from "../lib/ability.ts";
import { describeChoice, hasTakenEffect, takenTerms } from "../lib/choices.ts";

// Invented fixture cards: one with an effect that runs when it is taken, one without.
const withTerms: PackInfo = {
  ...FAKE_PACK,
  damage_zone: "shield",
  card_face: { card_face_version: 1, terms: { trigger: "Spark", trigger_none: "no Spark" } },
  cards: [
    { ...FAKE_PACK.cards[0]!, id: "D-1", name: "Lantern Fox", kind: "creature", text: "[Spark] Draw a card.", effects: [{ trigger: "on-taken", optional: true, cost: null }] },
    { ...FAKE_PACK.cards[0]!, id: "D-2", name: "Plain Rock", kind: "creature", text: "A rock.", effects: [{ trigger: "on-play", optional: false, cost: null }] },
  ],
};
const plain: PackInfo = { ...withTerms, card_face: null };

const legalBoth: Choice[] = [{ type: "answer", yes: true }, { type: "answer", yes: false }];
const mk = (legal: Choice[]): View => ({ ...(FAKE_PACK as unknown as { view?: View }).view, prompt: { purpose: "taken", options: [{ kind: "yes" }, { kind: "no" }] }, legal_choices: legal, players: [], viewer: 0 }) as unknown as View;
const pend = (card: string): PendingObs[] => [{ kind: "taken", player: 0, source: 11, card }];

describe("a card taken from the damage zone", () => {
  it("with a Trigger: names the card, shows its text and offers the activate and the decline answers", async () => {
    const onChoose = vi.fn();
    renderWith(<PromptPanel view={mk(legalBoth)} pack={withTerms} pending={pend("D-1")} onChoose={onChoose} />);
    expect(screen.getByRole("heading", { name: "Shield card revealed: Lantern Fox" })).toBeInTheDocument();
    expect(screen.getByLabelText("Card text")).toHaveTextContent("[Spark] Draw a card.");
    const activate = screen.getByRole("button", { name: "Activate Spark" });
    expect(activate).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "Don't use it (add to hand)" }));
    expect(onChoose).toHaveBeenLastCalledWith({ type: "answer", yes: false });
    await userEvent.click(activate);
    expect(onChoose).toHaveBeenLastCalledWith({ type: "answer", yes: true });
  });

  it("enables only the answers the engine lists", () => {
    renderWith(<PromptPanel view={mk([{ type: "answer", yes: false }])} pack={withTerms} pending={pend("D-1")} onChoose={() => undefined} />);
    expect(screen.getByRole("button", { name: "Activate Spark" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Don't use it (add to hand)" })).toBeEnabled();
  });

  it("without a Trigger: the activate button is off and explained, the other says what happens", async () => {
    const onChoose = vi.fn();
    renderWith(<PromptPanel view={mk(legalBoth)} pack={withTerms} pending={pend("D-2")} onChoose={onChoose} />);
    const activate = screen.getByRole("button", { name: "Activate Spark" });
    expect(activate).toBeDisabled();
    expect(activate).toHaveAccessibleDescription("This card has no Spark.");
    expect(screen.getByText("It has no Spark. It goes to your hand.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "No Spark, add to hand" }));
    expect(onChoose).toHaveBeenCalledTimes(1);
    expect(onChoose).toHaveBeenLastCalledWith({ type: "answer", yes: false });
  });

  it("uses the generic words when the pack has no terms", () => {
    expect(takenTerms(plain)).toMatchObject({ trigger: "trigger", none: "no trigger", Trigger: "Trigger" });
    renderWith(<PromptPanel view={mk(legalBoth)} pack={plain} pending={pend("D-2")} onChoose={() => undefined} />);
    expect(screen.getByRole("button", { name: "No trigger, add to hand" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Activate Trigger" })).toBeDisabled();
  });

  it("knows a card has a taken effect only from the pack's data", () => {
    expect(hasTakenEffect(withTerms, "D-1")).toBe(true);
    expect(hasTakenEffect(withTerms, "D-2")).toBe(false);
    expect(hasTakenEffect(withTerms, "nope")).toBeNull();
    expect(describeChoice({ type: "answer", yes: true }, mk(legalBoth), withTerms)).toBe("Activate Spark");
  });
});

describe("private One Piece Life reveal", () => {
  const pack = { ...withTerms, game: "onepiece", damage_zone: "life" };
  const owner = { ...mk(legalBoth), decision_maker: 0 };
  beforeEach(() => {
    // jsdom lacks native dialog methods. Browser coverage exercises the real top layer and Escape.
    Object.defineProperties(HTMLDialogElement.prototype, {
      showModal: { configurable: true, value(this: HTMLDialogElement) { this.open = true; } },
      close: { configurable: true, value(this: HTMLDialogElement) { this.open = false; } },
    });
  });
  afterEach(() => {
    cleanup();
    Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
    Reflect.deleteProperty(HTMLDialogElement.prototype, "close");
  });

  it.each([false, true])("honours the confirmation preference (%s) when declining an effect", async (confirm) => {
    const { services } = renderApp({ path: "/game" });
    const choose = vi.fn();
    const pending: PendingObs[] = [{ kind: "effect", player: 0, source: 11, detail: { card: "D-1", effect: 0, action: 0 } }];
    const view = { ...owner, prompt: { ...owner.prompt!, purpose: "pay-cost" }, active: 0, phase: "main", turn: 3,
      players: [0, 1].map(seat => ({ seat, alive: true, counters: [], zones: [] })) };
    const snapshot: GameSnapshot = {
      game_id: 1, pack_id: pack.pack_id, human_seat: 0, outcome: null, log: [], status: "your-move",
      observation: { view, pending, format: 1, ruleset_id: "test", ruleset_version: "1", pack_id: pack.pack_id,
        pack_version: "1", pack_hash: "test", decks: [null, null], phase_started: true, actions_this_turn: 0, exposed: [[], []] },
    };
    if (confirm) services.settings.getState().set({ confirmEffectSkip: true });
    services.game.setState({ pack, choose, snapshot });
    const skip = await screen.findByRole("button", { name: "Skip effect" }, { timeout: 10000 });
    await userEvent.click(skip);
    if (!confirm) {
      expect(screen.queryByRole("alertdialog")).toBeNull();
      expect(choose).toHaveBeenCalledExactlyOnceWith(legalBoth[1]);
      return;
    }
    expect(screen.getByRole("button", { name: "Go back" })).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(choose).not.toHaveBeenCalled();
    await userEvent.click(skip);
    expect(choose).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Confirm skip" }));
    expect(choose).toHaveBeenCalledExactlyOnceWith(legalBoth[1]);
  });

  it("only lists the viewer’s other visible, unstarted abilities", () => {
    const effect = (player: number, stage: number, source: number | null): PendingObs =>
      ({ kind: "effect", player, source, detail: { card: "D-2", effect: 0, stage } });
    const top: PendingObs = { kind: "effect", player: 0, source: 11, detail: { card: "D-1", effect: 0, stage: 1 } };
    const stack = [effect(1, 0, 19), effect(0, 2, 18), effect(0, 0, null), effect(0, 0, 17), top];
    expect(currentAbility(owner, pack, stack)?.waiting).toEqual(["Plain Rock"]);
    expect(currentAbility(owner, pack, [top])?.waiting).toEqual([]);
  });

  it("identifies an optional substep, omits a paid cost and never borrows a previous card", () => {
    const v = { ...owner, prompt: { ...owner.prompt!, purpose: "may" } };
    const p = { ...pack, cards: [{ ...pack.cards[0]!, effects: [{ trigger: "on-play", optional: true,
      cost: { amount: 2, counter: "resources" }, steps: ["Move to hand", "", "Draw 1 card"] }] }] };
    const pending: PendingObs[] = [{ kind: "effect", source: 11, player: 0, detail: { card: "D-1", effect: 0, action: 1 } }];
    expect(currentAbility(v, p, pending)).toMatchObject({ name: "Lantern Fox", cue: "Draw 1 card", cost: undefined });
    expect(currentAbility(v, p, [...pending, { kind: "effect", source: null, player: 1, detail: null }])).toBeUndefined();
    expect(declineText(v, p, pending, legalBoth[1]!)).toBe("Skip this step");
    expect(declineText(owner, pack, pend("D-1"), legalBoth[1]!)).toContain("Skip the Trigger");
    expect(declineText(owner, pack, pend("D-2"), legalBoth[1]!)).toBeUndefined();
    expect(declineText({ ...v, prompt: { ...v.prompt, purpose: "mulligan" } }, p, [], legalBoth[1]!)).toBeUndefined();
    expect(declineText({ ...v, prompt: { ...v.prompt, purpose: "how-many" } }, p, [], { type: "mode", index: 0 })).toBe("Choose none");
  });

  it("reviews only the opponent's sorted lists for an online result", async () => {
    const reveal = { hand: ["D-2"], life: ["D-1"], deck: ["D-1", "D-2", "D-2"] };
    renderWith(<FinalCards reveal={reveal} viewer={1} pack={pack} />);
    await userEvent.click(screen.getByRole("button", { name: "Opponent’s cards" }));
    expect(screen.getByRole("heading", { name: "Plain Rock" })).toBeVisible();
    expect(screen.queryByRole("button", { name: "See your cards" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Life 1" }));
    expect(screen.getByRole("heading", { name: "Lantern Fox" })).toBeVisible();
    expect(screen.queryByText("Top card first")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Deck list 3" }));
    expect(screen.getAllByRole("button", { name: "Plain Rock" })).toHaveLength(2);
    expect(screen.queryByText("Top card first")).toBeNull();
  });

  it("reviews the opposing seat first and preserves duplicates, order and empty piles", async () => {
    const mine = { hand: ["D-1"], life: ["D-2"], deck: [] };
    const other = { hand: ["D-2"], life: [], deck: ["D-2", "D-1", "D-2"] };
    renderWith(<FinalCards piles={[other, mine]} viewer={1} pack={pack} />);
    await userEvent.click(screen.getByRole("button", { name: "Opponent’s cards" }));
    expect(screen.getByRole("heading", { name: "Plain Rock" })).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Life 0" }));
    expect(screen.getByText("No cards left in Life.")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Deck 3" }));
    expect(screen.getByRole("button", { name: "3. Plain Rock" })).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "2. Lantern Fox" }));
    expect(screen.getByRole("heading", { name: "Lantern Fox" })).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "See your cards" }));
    expect(screen.getByText("No cards left in Deck.")).toBeVisible();
  });

  it("lets the player read the card, inspect the board and return without making a choice", async () => {
    const onChoose = vi.fn();
    renderWith(<PromptPanel view={owner} pack={pack} pending={pend("D-1")} onChoose={onChoose} />);
    const dialog = screen.getByRole("dialog", { name: "Your Life card" });
    expect(dialog).toHaveTextContent("Lantern Fox");
    expect(screen.getByRole("heading", { name: "Your Life card" })).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: "View board" }));
    expect(dialog).not.toHaveAttribute("open");
    expect(onChoose).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Review Life card" }));
    await userEvent.click(screen.getByRole("button", { name: "Activate Trigger" }));
    expect(onChoose).toHaveBeenCalledExactlyOnceWith(legalBoth[0]);
  });

  it("only adds to hand when there is no Trigger", async () => {
    const onChoose = vi.fn();
    renderWith(<PromptPanel view={owner} pack={pack} pending={pend("D-2")} onChoose={onChoose} />);
    expect(screen.queryByRole("button", { name: "Activate Trigger" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Add to hand" }));
    expect(onChoose).toHaveBeenCalledExactlyOnceWith(legalBoth[1]);
  });

  it("honours a restricted answer list and disables moves during submission", () => {
    renderWith(<PromptPanel view={{ ...owner, legal_choices: [{ type: "answer", yes: false }] }} pack={pack} pending={pend("D-1")} />);
    expect(screen.queryByRole("button", { name: "Activate Trigger" })).toBeNull();
    expect(screen.getByRole("button", { name: "Add to hand" })).toBeDisabled();
  });

  it("never opens the private decision for another player or a hidden card", () => {
    for (const pending of [[{ kind: "taken", player: 1, card: "D-1", source: 11 }], [{ kind: "taken", player: 0, card: null, source: null }]] as PendingObs[][]) {
      const { unmount } = renderWith(<PromptPanel view={owner} pack={pack} pending={pending} onChoose={vi.fn()} />);
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(screen.queryByText(/Lantern Fox/)).toBeNull();
      unmount();
    }
  });
});
