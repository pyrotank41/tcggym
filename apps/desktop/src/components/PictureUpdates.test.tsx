import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { renderApp } from "../test/helpers.tsx";
import type { ArtTools } from "../stores/art.ts";
import type { Updater } from "../stores/updates.ts";
import { CARD_NOTICE } from "./OnePieceCards.tsx";

const packId = "onepiece-ruleset";
const offer = (version = "1.1.0") => ({ notice: null, pictures: { packId, installed: "1.0.0", version } });
const title = "New pictures from TCGgym";
const ready = { accepted: true, online: true, one_piece: true, card_notice: true, public_id: "demo" };

function setup({ accepted = true, launch = false } = {}) {
  const pictures = vi.fn<NonNullable<ArtTools["pictures"]>>(async action => action === "status" ? "1.0.0" : "1.1.0");
  const account = vi.fn().mockResolvedValue({ ...ready, card_notice: accepted });
  const updater: Updater = {
    appVersion: async () => "0.3.5", checkGames: async () => launch ? offer() : null,
    check: async () => null, confirm: vi.fn(), download: vi.fn(), apply: vi.fn(), restart: vi.fn(),
  };
  const ui = renderApp({ platform: { account, updater, art: { pictures, status: vi.fn(), start: vi.fn(), cancel: vi.fn() } } });
  ui.client.loadPack = async () => ({ ...FAKE_PACK, pack_id: packId, game: "onepiece", title: "One Piece" });
  const { settings, updates, art } = ui.services;
  const check = (version?: string) => act(() => updates.getState().gameUpdateFound(offer(version), true));
  const room = (roomActive: boolean) => act(() => updates.setState({ roomActive }));
  const auto = (autoCheckUpdates = true) => act(() => settings.getState().set({
    autoCheckUpdates, pictureUpdates: { [packId]: { automatic: true } },
  }));
  return { ...ui, account, pictures, check, room, auto, settings, updates, art };
}

it("offers only verified upgrades with installed pictures at an idle table", async () => {
  const ui = setup();
  await waitFor(() => expect(ui.services.account.getState().status).toBeTruthy());
  act(() => ui.updates.getState().gameUpdateFound("Card pictures 1.1.0 available", true));
  expect(screen.queryByText(title)).toBeNull();
  ui.check("1.0.0");
  expect(screen.queryByText(title)).toBeNull();
  act(() => ui.art.setState({ pictureVersion: null }));
  ui.check();
  expect(screen.queryByText(title)).toBeNull();
  ui.room(true);
  act(() => ui.art.setState({ pictureVersion: "1.0.0" }));
  expect(screen.queryByText(title)).toBeNull();
  ui.room(false);
  await screen.findByText(title);
  expect(ui.pictures).not.toHaveBeenCalled();
});

it("opens Card pictures directly and saves the optional switch per pack", async () => {
  const ui = setup({ launch: true });
  await userEvent.click(await screen.findByText("Later"));
  expect(screen.getByText(/You can update any time in One Piece → Game settings → Card pictures/)).toBeVisible();
  await userEvent.click(screen.getByText("Open Card pictures"));
  const toggle = await screen.findByRole("switch", { name: "Update pictures automatically" });
  expect(toggle).not.toBeChecked();
  expect(toggle.closest("details")).toHaveAttribute("open");
  await userEvent.click(toggle);
  ui.unmount();
  const restarted = setup();
  expect(restarted.settings.getState().pictureUpdates).toEqual({ [packId]: { automatic: true } });
});

it.each(["newer", "week"])("remembers Later across relaunch until %s", async reason => {
  const ui = setup({ launch: true });
  await userEvent.click(await screen.findByText("Later"));
  await userEvent.click(screen.getByText("OK"));
  ui.unmount();
  const next = setup();
  await waitFor(() => expect(next.services.account.getState().status).toBeTruthy());
  const until = next.settings.getState().pictureUpdates[packId]?.deferred?.until;
  expect(until).toBeGreaterThan(Date.now() + 6.99 * 86400000);
  next.check();
  expect(screen.queryByText(title)).toBeNull();
  if (reason === "week") {
    const now = vi.spyOn(Date, "now").mockReturnValue(until!);
    try { next.check(); } finally { now.mockRestore(); }
  } else next.check("1.2.0");
  expect(screen.getByText(title)).toBeVisible();
});

it("requires consent before a download, reports the limit and lets the player retry", async () => {
  const ui = setup({ accepted: false, launch: true });
  await userEvent.click(await screen.findByText("Update now"));
  expect(ui.pictures).not.toHaveBeenCalled();
  ui.pictures.mockRejectedValueOnce(new Error("Too many downloads today. Try again tomorrow."));
  ui.account.mockResolvedValue(ready);
  await userEvent.click(screen.getByLabelText("I understand"));
  await userEvent.click(screen.getByText("Add pictures"));
  expect(ui.account).toHaveBeenCalledWith({ type: "card_notice", notice: CARD_NOTICE, confirmed: true });
  await screen.findByText("Too many downloads today. Try again tomorrow.");
  await userEvent.click(screen.getByText("Try again"));
  await waitFor(() => expect(ui.art.getState().pictureVersion).toBe("1.1.0"));
  expect(ui.pictures.mock.calls.map(([a]) => a)).toEqual(["stage", "stage", "activate"]);
});

it.each([false, true])("starts idle and activates the verified download even if a room opens (automatic %s)", async automatic => {
  const ui = setup();
  let finish!: (v: string) => void;
  ui.pictures.mockImplementationOnce(async (_, progress) => {
    progress({ phase: "Downloading", done: 1, total: 2 });
    return new Promise<string>(resolve => { finish = resolve; });
  });
  ui.room(true);
  if (automatic) ui.auto();
  ui.check();
  await waitFor(() => expect(ui.services.account.getState().status).toBeTruthy());
  expect(ui.pictures).not.toHaveBeenCalled();
  ui.room(false);
  if (!automatic) {
    await userEvent.click(await screen.findByText("Update now"));
    await screen.findByText(/Downloading… 50%/);
  }
  await waitFor(() => expect(ui.pictures).toHaveBeenCalledTimes(1));
  ui.check();
  ui.room(true);
  expect(screen.queryByRole("dialog")).toBeNull();
  await act(async () => finish("1.1.0"));
  await waitFor(() => expect(ui.art.getState().pictureVersion).toBe("1.1.0"));
  expect(ui.art.getState().pendingPictures).toBeNull();
  expect(ui.art.getState().revision).toBeGreaterThan(0);
  expect(ui.pictures.mock.calls.map(([a]) => a)).toEqual(["stage", "activate"]);
});

it("does not download automatically when automatic checks are off", async () => {
  const ui = setup();
  ui.auto(false);
  ui.check();
  await screen.findByText(title);
  expect(ui.pictures).not.toHaveBeenCalled();
});
