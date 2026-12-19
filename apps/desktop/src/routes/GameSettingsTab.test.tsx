import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { renderGameSettings } from "../test/helpers.tsx";

function desktop() {
  return {
    account: vi.fn(async () => ({
      public_id: "demo", accepted: true, online: true, invited: false, one_piece: true, community_stats: true,
    })),
    updater: {
      appVersion: async () => "0.3.4", check: async () => null, download: vi.fn(), apply: vi.fn(),
      confirm: vi.fn(), restart: vi.fn(), previewCards: vi.fn(async () => ({ beta: false, waiting: false, version: "0.1.1" })),
    },
    art: {
      pictures: vi.fn(async () => "1.0.0"), status: vi.fn(), start: vi.fn(), cancel: vi.fn(),
      cardData: vi.fn(async () => ({ version: "1.0.0", community: null, active: "0.1.1", waiting: false })),
    },
  };
}

const tableItems = /Card appearance|Card art|Card pictures|DON!!|Board|Beta rules|Community card source|Show turn phases|Show all legal moves|skipping an effect|Card animations|Casual deck format|Solo practice/;

it("keeps the app settings independent of the selected game, even with Advanced on", async () => {
  const ui = renderGameSettings(desktop());
  await screen.findByRole("button", { name: "Installed · Manage" });
  await userEvent.click(screen.getByRole("link", { name: "App settings" }));
  await userEvent.click(await screen.findByLabelText(/Show the advanced panel/));
  expect(screen.getByText(/open a game and choose Game settings/)).toBeVisible();
  expect(screen.getByLabelText("Theme")).toBeVisible();
  expect(screen.getByLabelText("Chat name")).toBeVisible();
  expect(screen.getByLabelText("Pause between program moves")).toBeVisible();
  expect(screen.getByText("TCGgym account")).toBeVisible();
  expect(screen.getByText("App updates")).toBeVisible();
  expect(screen.getByText("Update source")).toBeVisible();
  expect(screen.getByRole("main")).not.toHaveTextContent(tableItems);
  expect(screen.getByRole("main")).not.toHaveTextContent(/One Piece/);
  await act(() => ui.router.navigate({ to: "/hub", search: { tab: "settings" } }));
  expect(await screen.findByText("Community card source")).toBeVisible();
  expect(screen.queryByLabelText("Chat name")).toBeNull();
  expect(screen.queryByText("App updates")).toBeNull();
});

it("uses the existing One Piece choices and saves edits under their original keys", async () => {
  localStorage.setItem("tcggym.settings", JSON.stringify({ showPhaseInTurn: false, animSpeed: "fast", cardAnimations: true }));
  localStorage.setItem("tcggym.print.donFront", "dusk");
  renderGameSettings(desktop());
  const phases = await screen.findByRole("switch", { name: "Show turn phases" });
  expect(phases).not.toBeChecked();
  await userEvent.click(phases);
  await userEvent.click(screen.getByLabelText("Confirm before skipping an effect"));
  await userEvent.click(screen.getByLabelText("Show all legal moves list"));
  expect(screen.getByLabelText("Animation speed")).toHaveValue("fast");
  await userEvent.click(screen.getByLabelText("Card animations"));
  expect(screen.getByLabelText("Animation speed")).toBeDisabled();
  expect(JSON.parse(localStorage.getItem("tcggym.settings")!)).toMatchObject({
    showPhaseInTurn: true, confirmEffectSkip: true, showAllMoves: true, cardAnimations: false, animSpeed: "fast",
  });
  await userEvent.click(screen.getByText("Card appearance"));
  expect(screen.getByRole("button", { name: "Dusk" })).toHaveAttribute("aria-pressed", "true");
  await userEvent.click(screen.getByText("Board"));
  expect(screen.getByLabelText("Show attack arrow")).toBeVisible();
  expect(screen.queryByText("Community card source")).toBeNull();
});

it("never offers or loads One Piece settings in Gin Rummy, even signed in with Advanced on", async () => {
  const platform = desktop();
  const ui = renderGameSettings(platform, {
    ...FAKE_PACK, game: "gin-rummy", pack_id: "gin-rummy", family: "knock-rummy", title: "Gin Rummy",
  });
  act(() => ui.services.settings.getState().set({ advanced: true }));
  const panel = await screen.findByRole("region", { name: "Game settings" });
  expect(panel).toHaveTextContent("Rules");
  expect(panel).not.toHaveTextContent(tableItems);
  expect(panel).not.toHaveTextContent(/One Piece|Card list/);
  expect(platform.updater.previewCards).not.toHaveBeenCalled();
  expect(platform.art.pictures).not.toHaveBeenCalled();
  expect(platform.art.cardData).not.toHaveBeenCalled();
});

it("offers a casual format only with Advanced and stores the choice for that pack", async () => {
  const ui = renderGameSettings({}, {
    ...FAKE_PACK, layout: { layout_version: 1, columns: [1], rows: [1], zones: [] },
    official_format: "main", formats: ["main", "alternate"].map(id => ({ id, version: "1", banned: [] })),
  });
  await screen.findByText("Rules");
  expect(screen.queryByLabelText("Casual deck format")).toBeNull();
  act(() => ui.services.settings.getState().set({ advanced: true, casualFormats: { other: "keep" } }));
  const select = screen.getByLabelText("Casual deck format");
  await userEvent.selectOptions(select, "alternate");
  expect(ui.services.settings.getState().casualFormats).toEqual({ other: "keep", "fake-pack": "alternate" });
  await userEvent.click(screen.getByText("Card appearance"));
  expect(screen.getByText("Card back")).toBeVisible();
  expect(screen.queryByText(/DON!!/)).toBeNull();
  expect(screen.queryByLabelText("Confirm before skipping an effect")).toBeNull();
});
