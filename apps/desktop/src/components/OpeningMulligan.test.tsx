import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import type { GameSnapshot, PackInfo } from "@tcggym/engine-client";
import { mulliganKey, OpeningMulligan } from "./TurnOrderNotice.tsx";

const pack = { game: "onepiece", roles: { hand: "hand" } } as PackInfo;
function opening(viewer: number, actor: number, handle = 12) {
  const mine = viewer === actor;
  const players = [0, 1].map(seat => ({ seat, zones: [{ name: "hand", count: 1,
    cards: seat === viewer ? [{ handle, id: "A" }] : null }] }));
  return { game_id: 7, human_seat: viewer, online: { revision: actor + 1 },
    status: mine ? "your-move" : "waiting-for-opponent",
    observation: { turns_taken: [0, 0], view: { viewer, active: 0, decision_maker: actor, players,
      prompt: mine ? { purpose: "mulligan" } : null,
      legal_choices: mine ? [true, false].map(yes => ({ type: "answer", yes })) : [] } },
  } as unknown as GameSnapshot;
}

function menu(snapshot: GameSnapshot, choose: () => void, disabled = false) {
  const key = mulliganKey(snapshot, pack);
  return key ? <OpeningMulligan key={key} snapshot={snapshot} choose={choose} disabled={disabled} /> : null;
}

it.each([true, false])("lets both seats choose immediately and submits the second answer once (%s)", async yes => {
  const first = vi.fn(), second = vi.fn();
  const a = render(menu(opening(0, 0), first));
  const b = render(menu(opening(1, 0), second));
  const buttons = screen.getAllByRole("button", { name: yes ? "Mulligan" : "Keep this hand" });
  expect(buttons).toHaveLength(2);
  await userEvent.click(buttons[1]!);
  b.rerender(menu(opening(1, 0), second));
  expect(screen.getByText("Waiting for your opponent…")).toBeVisible();
  expect(second).not.toHaveBeenCalled();
  await userEvent.click(buttons[0]!);
  expect(first).toHaveBeenCalledWith({ type: "answer", yes });
  a.rerender(menu(opening(0, 1), first));
  b.rerender(menu(opening(1, 1), second, true));
  expect(second).not.toHaveBeenCalled();
  b.rerender(menu(opening(1, 1), second));
  b.rerender(menu(opening(1, 1), second));
  expect(second).toHaveBeenCalledTimes(1);
  expect(second).toHaveBeenCalledWith({ type: "answer", yes });
});

it("drops a queued choice if the hand changes and never queues in a replay or unrelated prompt", async () => {
  const choose = vi.fn();
  const ui = render(menu(opening(1, 0), choose));
  await userEvent.click(screen.getByText("Mulligan"));
  ui.rerender(menu(opening(1, 1, 45), choose));
  expect(screen.getByText("Keep this hand")).toBeEnabled();
  expect(choose).not.toHaveBeenCalled();
  const next = opening(1, 1);
  next.observation.view.prompt!.purpose = "discard";
  expect(mulliganKey(next, pack)).toBeNull();
  expect(mulliganKey({ ...opening(1, 0), online: undefined }, pack)).toBeNull();
  expect(mulliganKey(opening(0, 1), pack)).toBeNull();
});
