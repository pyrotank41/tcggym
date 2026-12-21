import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { PackInfo, View } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import fixture from "../test/fixtures/engine-play.json";
import { renderWith } from "../test/helpers.tsx";
import { boardPromptChoices, unreachableChoices } from "../lib/reach.ts";
import { PromptPanel } from "./PromptPanel.tsx";
import { Table } from "./Table.tsx";

const { pack, first, attack } = fixture as unknown as { pack: PackInfo; first: View; attack: View };

it("renders the wire-format first-player options as the question's enabled buttons", async () => {
  const onChoose = vi.fn();
  renderWith(<PromptPanel view={first} pack={pack} pending={[]} onChoose={onChoose} extra={unreachableChoices(first, pack)} />);
  const question = screen.getByRole("region", { name: "Question" });
  const buttons = within(question).getAllByRole("button");
  expect(buttons).toHaveLength(first.legal_choices.length);
  expect(buttons.every((button) => !(button as HTMLButtonElement).disabled)).toBe(true);
  await userEvent.click(within(question).getByRole("button", { name: "You go first" }));
  expect(onChoose).toHaveBeenCalledWith(first.legal_choices.find((choice) => choice.type === "seat" && choice.seat === first.viewer));
});

it("targets an opposing unit by click and drag using the real engine's generic roles and wire-format choices", async () => {
  expect(pack.roles.primary_unit).toBeDefined();
  expect(pack.roles.leader).toBeUndefined();
  const choice = attack.legal_choices.find((c) => c.type === "attack" && c.target.kind === "unit");
  if (!choice || choice.type !== "attack" || choice.target.kind !== "unit") throw new Error("Fixture is missing a unit attack");
  const targetHandle = choice.target.card;
  const onChoose = vi.fn();
  const { container } = renderWith(<Table view={attack} pack={pack} onChoose={onChoose} />);
  const attacker = container.querySelector<HTMLButtonElement>(`button[data-card-handle="${choice.attacker}"]`)!;
  expect(attacker).toBeEnabled();
  await userEvent.click(attacker);
  const target = () => container.querySelector<HTMLElement>(`[data-card-handle="${targetHandle}"]`)!;
  expect(target()).toBeEnabled();
  await userEvent.click(target());
  expect(onChoose).toHaveBeenLastCalledWith(choice);
  onChoose.mockClear();

  const dataTransfer = { setData: vi.fn(), effectAllowed: "" };
  fireEvent.dragStart(container.querySelector(`button[data-card-handle="${choice.attacker}"]`)!, { dataTransfer });
  expect(fireEvent.dragOver(target(), { dataTransfer })).toBe(false);
  fireEvent.drop(target(), { dataTransfer });
  expect(onChoose).toHaveBeenCalledWith(choice);
});

it("offers every legal number, including zero, while disabling forbidden answers", async () => {
  const onChoose = vi.fn();
  const view: View = {
    ...attack,
    prompt: { purpose: "how-many", options: [{ kind: "mode", index: 0 }, { kind: "mode", index: 1 }, { kind: "mode", index: 2 }] },
    legal_choices: [{ index: 0, type: "mode" }, { index: 1, type: "mode" }],
  };
  renderWith(<PromptPanel view={view} pack={pack} pending={[]} onChoose={onChoose} extra={unreachableChoices(view, pack)} />);
  expect(screen.getByRole("button", { name: "1" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "2" })).toBeDisabled();
  await userEvent.click(screen.getByRole("button", { name: "None" }));
  expect(onChoose).toHaveBeenCalledWith({ type: "mode", index: 0 });
});

it("uses the hand to counter and leaves Pass in the question", async () => {
  const onChoose = vi.fn();
  const hand = attack.players.find((p) => p.seat === attack.viewer)!.zones.find((z) => z.name === pack.roles.hand)!;
  const card = hand.cards![0]!;
  const counter = { type: "counter", card: card.handle } as const;
  const view: View = {
    ...attack,
    prompt: { purpose: "respond", options: [
      { kind: "pass" },
      { kind: "counter", card: card.handle, id: card.id, bonus: 1000, seat: attack.viewer, zone: hand.name },
    ] },
    legal_choices: [{ type: "pass" }, counter],
  };
  renderWith(<>
    <Table view={view} pack={pack} onChoose={onChoose} />
    <PromptPanel view={view} pack={pack} pending={[]} onChoose={onChoose} onTable={boardPromptChoices(view, pack)} />
  </>);
  const question = screen.getByRole("region", { name: "Question" });
  expect(within(question).getAllByRole("button").map((b) => b.textContent)).toEqual(["Pass"]);
  const handOnTable = screen.getByRole("region", { name: "Your hand" });
  await userEvent.click(within(handOnTable).getByRole("button", { name: /Counter: discard/ }));
  expect(onChoose).toHaveBeenCalledExactlyOnceWith(counter);
});

it("offers drawn effect targets on the cards and keeps off-table choices available", async () => {
  const onChoose = vi.fn();
  const unit = attack.players.find((p) => p.seat === attack.viewer)!.zones.find((z) => z.name === pack.roles.primary_unit)!.cards![0]!;
  const onBoard = { type: "select", card: unit.handle } as const;
  const offBoard = { type: "select", card: 1_000_000 } as const;
  const view: View = {
    ...attack,
    prompt: { purpose: "pick", options: [
      { kind: "card", card: unit.handle, id: unit.id, seat: attack.viewer, zone: pack.roles.primary_unit! },
      { kind: "card", card: offBoard.card, id: unit.id, seat: attack.viewer, zone: "deck" },
      { kind: "no" },
    ] },
    legal_choices: [onBoard, offBoard, { type: "answer", yes: false }],
  };
  const { container } = renderWith(<>
    <Table view={view} pack={pack} onChoose={onChoose} />
    <PromptPanel view={view} pack={pack} pending={[]} onChoose={onChoose} onTable={boardPromptChoices(view, pack)} />
  </>);
  await userEvent.click(container.querySelector(`[data-card-handle="${unit.handle}"]`)!);
  expect(onChoose).toHaveBeenLastCalledWith(onBoard);
  const question = within(screen.getByRole("region", { name: "Question" }));
  await userEvent.click(question.getByRole("button", { name: /^Choose / }));
  expect(onChoose).toHaveBeenLastCalledWith(offBoard);
  await userEvent.click(question.getByRole("button", { name: /Stop here/ }));
  expect(onChoose).toHaveBeenLastCalledWith({ type: "answer", yes: false });
});

it("keeps the leader action between the turn summary and the phase button on the shared board", async () => {
  const onChoose = vi.fn();
  const { container } = renderWith(
    <Table view={attack} pack={pack} onChoose={onChoose} sharedPlaymat
      turn={<span>Your turn</span>} slots={{ controls: <button>End main phase</button> }} />,
  );
  const action = container.querySelector<HTMLButtonElement>(".shared-turn > .leader-actions > .leader-action")!;
  const choices = action.parentElement?.previousElementSibling;
  expect(choices).toHaveClass("turn-choices");
  expect(choices?.previousElementSibling).toHaveTextContent("Your turn");
  expect(action.parentElement?.nextElementSibling).toHaveTextContent("End main phase");
  await userEvent.click(action);
  expect(onChoose).toHaveBeenCalledWith(attack.legal_choices.find(c => c.type === "activate"));
});

it("keeps attack targeting beside the shared board controls and out of the turn summary", async () => {
  const choice = attack.legal_choices.find(c => c.type === "attack");
  if (!choice || choice.type !== "attack") throw Error("Missing attack fixture");
  const { container } = renderWith(
    <Table view={attack} pack={pack} onChoose={vi.fn()} sharedPlaymat
      turn={<span>Your turn</span>} slots={{ controls: <button>End main phase</button> }} />,
  );
  await userEvent.click(container.querySelector<HTMLButtonElement>(`button[data-card-handle="${choice.attacker}"]`)!);
  const prompt = screen.getByText(/^Choose a target for/);
  expect(prompt.closest(".turn-summary")).toBeNull();
  expect(prompt.closest(".shared-turn > .turn-choices")).toBeInTheDocument();
  expect(container.querySelector(".turn-summary")).toHaveTextContent("Your turn");
  await userEvent.keyboard("{Escape}");
  expect(screen.queryByText(/^Choose a target for/)).toBeNull();
});
