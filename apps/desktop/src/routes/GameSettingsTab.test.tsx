import { act, screen, waitFor } from "@testing-library/react";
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
  await screen.findByText("General", { selector: "h2" });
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
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  expect(await screen.findByText("Community card source")).toBeVisible();
  expect(screen.queryByLabelText("Chat name")).toBeNull();
  expect(screen.queryByText("App updates")).toBeNull();
});

it("uses the existing One Piece choices and saves edits under its own key", async () => {
  localStorage.setItem("tcggym.settings", JSON.stringify({ showPhaseInTurn: false, animSpeed: "fast", cardAnimations: true }));
  localStorage.setItem("tcggym.print.donFront", "dusk");
  renderGameSettings(desktop());
  const phases = await screen.findByRole("switch", { name: "Show turn phases" });
  expect(phases).not.toBeChecked();
  await userEvent.click(phases);
  const group = screen.getByRole("group", { name: "Match log & preview" });
  expect(group).toContainElement(screen.getByRole("radio", { name: "C · Adjustable log + overlay", checked: true }));
  await userEvent.click(screen.getByRole("radio", { name: "A · Full log + overlay" }));
  await userEvent.click(screen.getByRole("radio", { name: "C · Adjustable log + overlay" }));
  expect(JSON.parse(localStorage.getItem("tcggym.settings.game.onepiece-ruleset")!).logLayout).toBe("adjustable");
  await userEvent.click(screen.getByRole("radio", { name: "B · Half log + preview spot" }));
  await userEvent.click(screen.getByLabelText("Confirm before skipping an effect"));
  await userEvent.click(screen.getByLabelText("Show all legal moves list"));
  expect(screen.getByLabelText("Animation speed")).toHaveValue("fast");
  await userEvent.click(screen.getByLabelText("Card animations"));
  expect(screen.getByLabelText("Animation speed")).toBeDisabled();
  expect(JSON.parse(localStorage.getItem("tcggym.settings.game.onepiece-ruleset")!)).toMatchObject({
    logLayout: "split", splitLogExpanded: false, showPhaseInTurn: true, confirmEffectSkip: true, showAllMoves: true, cardAnimations: false, animSpeed: "fast",
  });
  await userEvent.click(screen.getByRole("button", { name: "Card look" }));
  expect(screen.getByRole("button", { name: "Dusk" })).toHaveAttribute("aria-pressed", "true");
  await userEvent.click(screen.getByRole("button", { name: "Ink" }));
  expect(screen.queryByText(/Storage unavailable/)).toBeNull();
  expect(localStorage.getItem("tcggym.print.donFront.game.onepiece-ruleset")).toBe("ink");
  expect(localStorage.getItem("tcggym.print.donFront")).toBe("dusk");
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
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  expect(screen.queryByLabelText("Casual deck format")).toBeNull();
  act(() => ui.services.settings.getState().set({ advanced: true, casualFormats: { other: "keep" } }));
  const select = screen.getByLabelText("Casual deck format");
  await userEvent.selectOptions(select, "alternate");
  expect(ui.services.settings.getState().casualFormats).toEqual({ other: "keep", "fake-pack": "alternate" });
  await userEvent.click(screen.getByRole("button", { name: "Card look" }));
  expect(screen.getByText("Card back")).toBeVisible();
  expect(screen.queryByText(/DON!!/)).toBeNull();
  expect(screen.queryByLabelText("Confirm before skipping an effect")).toBeNull();
});

it.each([false, true])("isolates tables, images and prints across game changes and restart (old profile %s)", async old => {
  if (old) {
    localStorage.setItem("tcggym.settings", JSON.stringify({ showPhaseInTurn: false, animSpeed: "fast", tableDim: 35, tableBackground: "custom", chatName: "Demo" }));
    localStorage.setItem("tcggym.print.donFront", "dusk");
    localStorage.setItem("tcggym.settings.tableImage", "data:image/png;base64,legacy");
  }
  const first = renderGameSettings(desktop());
  const control = await screen.findByLabelText("Show turn phases");
  expect((control as HTMLInputElement).checked).toBe(!old);
  await userEvent.click(control);
  const one = first.services.library.getState().pack!;
  const other = { ...FAKE_PACK, layout: { layout_version: 1 as const, columns: [1], rows: [1], zones: [] } };
  const gin = { ...FAKE_PACK, pack_id: "gin-rummy", game: "gin-rummy", family: "knock-rummy" };
  const select = (pack: typeof FAKE_PACK) => act(() => first.services.library.getState().select(pack));
  const settings = first.services.settings;
  act(() => settings.getState().set({ tableDim: 12, tableImage: "", backPrint: "data:image/jpeg;base64,one", theme: "light" }));
  select(other);
  expect(settings.getState()).toMatchObject({ tableDim: old ? 35 : 0, animSpeed: old ? "fast" : "normal", backPrint: "tide", showPhaseInTurn: !old });
  act(() => settings.getState().set({ tableDim: 53, animSpeed: "slow" }));
  select(gin);
  expect(settings.getState().tableDim).toBe(old ? 35 : 0);
  expect(screen.queryByLabelText("Show turn phases")).toBeNull();
  select(one);
  expect(settings.getState().tableDim).toBe(12);
  first.unmount();
  const next = renderGameSettings(desktop(), gin);
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  const restarted = next.services.settings;
  expect(restarted.getState().tableDim).toBe(old ? 35 : 0);
  act(() => next.services.library.getState().select(one));
  expect(restarted.getState()).toMatchObject({ tableDim: 12, tableImage: "", theme: "light", showPhaseInTurn: old,
    donFront: old ? "dusk" : "ink", backPrint: "data:image/jpeg;base64,one", chatName: old ? "Demo" : "" });
  act(() => next.services.library.getState().select(other));
  expect(restarted.getState()).toMatchObject({ tableDim: 53, animSpeed: "slow", tableImage: old ? "data:image/png;base64,legacy" : "", backPrint: "tide" });
});

it("checks manually with automatic checks off and refreshes versions without restarting", async () => {
  localStorage.setItem("tcggym.settings", JSON.stringify({ autoCheckUpdates: false }));
  let finish!: (notice: string) => void;
  const checkGames = vi.fn<() => Promise<string | null>>()
    .mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
    .mockResolvedValueOnce(null).mockRejectedValueOnce(new Error("offline"));
  const platform = desktop();
  const ui = renderGameSettings({ ...platform, updater: { ...platform.updater, checkGames } });
  const old = ui.services.library.getState().pack!;
  ui.client.loadPack = async () => ({ ...old, pack_version: "0.1.2+cards.1.1.0" });
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  const link = await screen.findByRole("button", { name: "Check for updates" });
  expect(checkGames).not.toHaveBeenCalled();
  await userEvent.click(link);
  expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled();
  await act(async () => finish("New card list 1.1.0"));
  expect(await screen.findByText("New card list 1.1.0")).toBeVisible();
  expect(await screen.findByText(/^1.1.0 · /)).toBeVisible();
  await userEvent.click(link);
  expect(await screen.findByText("Up to date")).toBeVisible();
  await userEvent.click(link);
  expect(await screen.findByText("Could not check for updates. Try again later.")).toBeVisible();
  expect(screen.queryByText("Up to date")).toBeNull();
  expect(ui.services.settings.getState().autoCheckUpdates).toBe(false);
});

it("defers a game refresh during a room, including after a later picture-only offer", async () => {
  localStorage.setItem("tcggym.settings", JSON.stringify({ autoCheckUpdates: false }));
  const platform = desktop();
  const checkGames = vi.fn().mockResolvedValueOnce("New card list 1.1.0")
    .mockResolvedValueOnce("Card pictures 1.2.0 available in Game settings");
  const ui = renderGameSettings({ ...platform, updater: { ...platform.updater, checkGames } });
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  const link = await screen.findByRole("button", { name: "Check for updates" });
  const refresh = vi.spyOn(ui.services.library.getState(), "refreshIncluded");
  act(() => ui.services.updates.setState({ roomActive: true }));
  await userEvent.click(link);
  await userEvent.click(link);
  expect(await screen.findByText(/Card pictures 1.2.0 available/)).toBeVisible();
  expect(refresh).not.toHaveBeenCalled();
  act(() => ui.services.updates.setState({ roomActive: false }));
  await waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
});

it("checks the app for games without a separate feed and never requests another game's cards", async () => {
  localStorage.setItem("tcggym.settings", JSON.stringify({ autoCheckUpdates: false }));
  const platform = desktop();
  const checkGames = vi.fn();
  const check = vi.fn(async () => null);
  renderGameSettings({ ...platform, updater: { ...platform.updater, checkGames, check } },
    { ...FAKE_PACK, game: "gin-rummy", pack_id: "gin-rummy", family: "knock-rummy" });
  await userEvent.click(await screen.findByRole("button", { name: "Check for updates" }));
  expect(await screen.findByText("Up to date")).toBeVisible();
  expect(check).toHaveBeenCalledTimes(1);
  expect(checkGames).not.toHaveBeenCalled();
});

it("opens the matching stable, card and beta release pages without treating notes as a link", async () => {
  const platform = desktop();
  const openLink = vi.fn(async (_url: string) => {});
  const urls = ["https://github.com/example/cards/releases/tag/v1.0.0",
    "https://github.com/example/rules/releases/tag/v0.1.1", "https://github.com/example/rules/releases/tag/v0.1.2-beta.1"];
  const releasePages = vi.fn(async () => ({ cards: urls[0]!, rules: urls[1]! }));
  const betaDescription = async () => ({ notes: "New format. See https://example.org", url: urls[2]! });
  renderGameSettings({ ...platform, openLink, updater: { ...platform.updater, releasePages, betaDescription } },
    { ...FAKE_PACK, game: "onepiece", pack_id: "onepiece-ruleset", pack_version: "0.1.1+cards.1.0.0" });
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  await waitFor(() => expect(screen.getAllByText("Release notes")).toHaveLength(3));
  expect(releasePages).toHaveBeenCalledWith("onepiece-ruleset", "0.1.1+cards.1.0.0");
  for (const button of screen.getAllByText("Release notes")) await userEvent.click(button);
  expect(openLink.mock.calls.map(args => args[0])).toEqual(urls);
});


it("keeps the top bar visible and leaves the log defaults intact", async () => {
  const ui = renderGameSettings(desktop());
  await screen.findByText("Confirm before skipping an effect");
  expect(screen.queryByRole("switch", { name: /Auto-hide top bar/ })).toBeNull();
  expect(ui.services.settings.getState()).toMatchObject({ logLayout: "adjustable", logHeight: "three-quarters" });
});
