import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { FAKE_PACK, FakeClient } from "@tcggym/engine-client";
import { createServices, ServicesProvider } from "../app/context.tsx";
import { renderGameSettings, renderWith, testPlatform } from "../test/helpers.tsx";
import type { PreviewChannel, Updater } from "../stores/updates.ts";
import { CardTile } from "./deck/CardTile.tsx";
import { PREVIEW_NOTE, PreviewPanel } from "./Preview.tsx";

const base = FAKE_PACK.cards[0]!;
const preview = { ...base, id: "TC-P01", name: "Preview Dockhand", preview: true };
const pack = { ...FAKE_PACK, pack_version: "0.1.2-beta.1+cards.4", cards: [...FAKE_PACK.cards, preview] };

function updater(over: Partial<Updater> = {}): Updater {
  return {
    appVersion: async () => "0.2.0", check: async () => null, download: async () => {}, apply: async () => false,
    confirm: async () => {}, restart: async () => {}, ...over,
  };
}

describe("Preview cards", () => {
  it("marks a preview card in the card view and opens a pre-filled report", async () => {
    const reportPreviewCard = vi.fn(async () => {});
    const services = createServices(new FakeClient(), testPlatform({ updater: updater({ reportPreviewCard }) }), { programDelayMs: 0 });
    const { rerender } = renderWith(<PreviewPanel card={{ info: preview }} pack={pack} />, services);
    expect(screen.getByText("Preview")).toBeVisible();
    expect(screen.getByText(PREVIEW_NOTE)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Report a problem with this card" }));
    expect(reportPreviewCard).toHaveBeenCalledWith("TC-P01", "0.1.2-beta.1+cards.4");
    rerender(<ServicesProvider services={services}><PreviewPanel card={{ info: base }} pack={pack} /></ServicesProvider>);
    expect(screen.queryByText(PREVIEW_NOTE)).toBeNull();
  });

  it("marks preview cards in the in-game detail and the deck builder", () => {
    renderWith(<>
      <PreviewPanel stacked card={{ info: preview }} pack={pack} />
      <CardTile card={preview} pack={pack} action="Add" onPreview={() => {}} />
      <CardTile card={base} pack={pack} action="Add" onPreview={() => {}} />
    </>);
    expect(screen.getAllByText("Preview")).toHaveLength(2);
    expect(screen.getByText(PREVIEW_NOTE)).toBeVisible();
    expect(screen.getByRole("button", { name: /Add Preview Dockhand \(TC-P01\), preview card/ })).toBeVisible();
    expect(screen.getByRole("button", { name: `Add ${base.name} (${base.id})` })).toBeVisible();
  });

  it("uses the game’s signed description and respects disabled automatic checks", async () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ autoCheckUpdates: false }));
    const betaDescription = vi.fn(async () => ({ notes: "Try the island league format.", url: null }));
    const previewCards = vi.fn(async () => ({ beta: false, waiting: false, version: "1.0.0" }));
    renderGameSettings({ updater: updater({ previewCards, betaDescription }) });
    await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
    expect(await screen.findByText("Try the island league format.")).toBeVisible();
    expect(betaDescription).toHaveBeenCalledWith("onepiece-ruleset", false);
    expect(screen.queryByText(/Never used for ranked/)).toBeNull();
  });

  it("keeps the switch usable with a neutral description if the feed is unavailable", async () => {
    const betaDescription = vi.fn().mockRejectedValue(new Error("offline"));
    const previewCards = vi.fn(async () => ({ beta: false, waiting: false, version: "1.0.0" }));
    renderGameSettings({ updater: updater({ previewCards, betaDescription }) });
    await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
    await waitFor(() => expect(screen.getByRole("switch", { name: /Beta rules/ })).toBeEnabled());
    expect(screen.getByText("Try this game's test formats before they're final. Never used for ranked.")).toBeVisible();
    expect(betaDescription).toHaveBeenCalledWith("onepiece-ruleset", true);
  });

  it("loads the first beta download immediately and restores the stable catalog when switched off", async () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ autoCheckUpdates: false }));
    let enabled = false;
    let downloaded = false;
    const version = () => enabled && downloaded ? "0.1.2-beta.1" : "0.1.1";
    const previewCards = async (beta?: boolean) => {
      if (beta !== undefined) enabled = beta;
      return { beta: enabled, waiting: false, version: version() };
    };
    const checkGames = vi.fn(async () => { downloaded = enabled; return "New game rules"; });
    const ui = renderGameSettings({ updater: updater({ previewCards, checkGames }) });
    await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
    const stable = ui.services.library.getState().pack!;
    const event = { id: "event-double", beta: true, name: "Double DON!!", version: "1", banned: [] };
    ui.client.loadPack = async () => ({ ...stable, pack_version: version(), formats: enabled && downloaded ? [event] : [] });
    const box = await screen.findByRole("switch", { name: "Beta rules (test formats)" });
    await waitFor(() => expect(box).toBeEnabled());
    await userEvent.click(box);
    await screen.findByText("Beta formats are ready to play.");
    expect(ui.services.library.getState().pack?.formats).toEqual([event]);
    expect(screen.getByText("Game version 0.1.2-beta.1")).toBeVisible();
    await userEvent.click(box);
    await screen.findByText("Game version 0.1.1");
    expect(ui.services.library.getState().pack?.formats).toEqual([]);
    expect(checkGames).toHaveBeenCalledTimes(1);
  });

  it("leaves the stable catalog usable after an offline check and retries from the same screen", async () => {
    let enabled = false;
    let online = false;
    const previewCards = async (beta?: boolean) => {
      enabled = beta ?? enabled;
      return { beta: enabled, waiting: false, version: online ? "0.1.2-beta.1" : "0.1.1" };
    };
    const checkGames = async () => { if (!online) throw Error("offline"); return null; };
    const ui = renderGameSettings({ updater: updater({ previewCards, checkGames }) });
    await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
    const stable = ui.services.library.getState().pack!;
    ui.client.loadPack = async () => online
      ? { ...stable, formats: [{ id: "event", version: "1", banned: [], beta: true }] }
      : stable;
    const box = await screen.findByRole("switch", { name: "Beta rules (test formats)" });
    await waitFor(() => expect(box).toBeEnabled());
    await userEvent.click(box);
    const retry = await screen.findByText("Try again");
    expect(ui.services.library.getState().pack).toBe(stable);
    online = true;
    await userEvent.click(retry);
    expect(await screen.findByText("Beta formats are ready to play.")).toBeVisible();
  });

  it("is off by default in Game settings, and turning it on or off waits for an open match", async () => {
    let state: PreviewChannel = { beta: false, waiting: false, version: "0.1.1" };
    const previewCards = vi.fn(async (beta?: boolean) => {
      if (beta !== undefined) state = beta ? { beta, waiting: false, version: "0.1.2-beta.1" } : { beta, waiting: true, version: "0.1.2-beta.1" };
      return state;
    });
    const checkGames = vi.fn(async () => "New game rules 0.1.2-beta.2 (Preview cards beta) · Preview cards");
    renderGameSettings({ updater: updater({ previewCards, checkGames }) });
    await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
    const box = await screen.findByRole("switch", { name: "Beta rules (test formats)" });
    await waitFor(() => expect(box).toBeEnabled());
    expect(box).not.toBeChecked();
    expect(screen.getByText("Game version 0.1.1")).toBeVisible();
    await userEvent.click(box);
    expect(previewCards).toHaveBeenCalledWith(true);
    expect(await screen.findByText("Game version 0.1.2-beta.1")).toBeVisible();
    expect(checkGames).toHaveBeenCalled();
    await userEvent.click(screen.getByRole("switch", { name: "Beta rules (test formats)" }));
    expect(previewCards).toHaveBeenLastCalledWith(false);
    expect(await screen.findByText(/applies after the current match/)).toBeVisible();
  });

  it("is absent where the app has no rules updates", async () => {
    renderGameSettings({ updater: updater() });
    await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
    await screen.findByText("Rules");
    expect(screen.queryByRole("switch", { name: "Beta rules (test formats)" })).toBeNull();
  });
});
