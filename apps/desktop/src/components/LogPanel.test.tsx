import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { renderWith } from "../test/helpers.tsx";
import { LogPanel } from "./LogPanel.tsx";
import { PreviewContext } from "./Preview.tsx";

it("keeps reveal inspection separate from jumps and exposes only explicitly revealed cards", async () => {
  const [first, second, privateCard] = FAKE_PACK.cards;
  const named = { ...first!, name: `${first!.name}, Captain` };
  const pack = { ...FAKE_PACK, cards: [named, second!, privateCard!] };
  const text = `Opponent revealed ${named.name} (${named.id}), ${second!.name} (${second!.id}).`;
  const select = vi.fn();
  const preview = vi.fn();
  const log = [{ text, seat: 1, revision: 4 }, { text: "Opponent makes a choice.", seat: 1, revision: 7 }];
  const user = userEvent.setup();
  renderWith(<PreviewContext.Provider value={preview}>
    <LogPanel log={log} viewer={0} pack={pack} navigation={{ points: new Set([4]), target: 4, select }} />
  </PreviewContext.Provider>);

  expect(screen.queryByRole("button", { name: /Opponent makes a choice/ })).toBeNull();
  expect(screen.queryByRole("button", { name: `Read ${privateCard!.name} (${privateCard!.id})` })).toBeNull();
  const firstButton = screen.getByRole("button", { name: `Read ${named.name} (${named.id})` });
  const secondButton = screen.getByRole("button", { name: `Read ${second!.name} (${second!.id})` });
  await user.hover(firstButton);
  expect(preview).toHaveBeenLastCalledWith({ id: named.id, info: named }, firstButton);
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
    configurable: true,
    value(this: HTMLDialogElement) { this.open = true; },
  });
  try {
    await user.click(secondButton);
    expect(screen.getByRole("dialog", { name: second!.name })).toBeVisible();
    expect(select).not.toHaveBeenCalled();
  } finally {
    Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
  }
  await user.click(screen.getByRole("button", { name: `Preview position: ${text}` }));
  expect(select).toHaveBeenCalledExactlyOnceWith(4);
});

it("inspects both cards in an attack and keeps rewind separate from card clicks", async () => {
  const pair = FAKE_PACK.cards.slice(0, 3).map((card, i) => ({ ...card,
    name: i === 0 ? "River" : "River Captain", id: `TC-00${i}` }));
  const pack = { ...FAKE_PACK, cards: pair };
  const text = "Opponent attacks River with River Captain (TC-002).";
  const select = vi.fn();
  const preview = vi.fn();
  const user = userEvent.setup();
  renderWith(<PreviewContext.Provider value={preview}>
    <LogPanel log={[{ text, seat: 1, revision: 2 }]} viewer={0} pack={pack}
      navigation={{ points: new Set([2]), select }} />
  </PreviewContext.Provider>);
  expect(screen.getByRole("button", { name: "Read River (TC-000)" })).toBeVisible();
  const attacker = screen.getByRole("button", { name: "Read River Captain (TC-002)" });
  await user.hover(attacker);
  expect(preview).toHaveBeenLastCalledWith({ id: "TC-002", info: pair[2] }, attacker);
  expect(screen.queryByText(/TC-001/)).toBeNull();
  expect(select).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: `Preview position: ${text}` }));
  expect(select).toHaveBeenCalledExactlyOnceWith(2);
});

it("offers catalog versions for older ambiguous names without picking a hidden card", async () => {
  const pack = { ...FAKE_PACK, cards: FAKE_PACK.cards.slice(0, 2).map(card => ({ ...card, name: "Rowan" })) };
  const preview = vi.fn();
  renderWith(<PreviewContext.Provider value={preview}>
    <LogPanel log={[{ text: "Opponent discards Rowan as a counter.", seat: 1 }]} viewer={0} pack={pack} />
  </PreviewContext.Provider>);
  const user = userEvent.setup();
  const button = screen.getByRole("button", { name: "View versions of Rowan" });
  await user.hover(button);
  expect(preview).not.toHaveBeenCalled();
  await user.click(button);
  for (const card of pack.cards) expect(screen.getByRole("button", { name: card.id })).toBeVisible();
});
