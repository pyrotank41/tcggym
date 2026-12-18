import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { FAKE_PACK, FakeClient } from "@tcggym/engine-client";
import { createServices, ServicesProvider } from "../app/context.tsx";
import { renderApp, renderWith, testPlatform } from "../test/helpers.tsx";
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

  it("is off by default in Settings, and turning it on or off waits for an open match", async () => {
    let state: PreviewChannel = { beta: false, waiting: false, version: "0.1.1" };
    const previewCards = vi.fn(async (beta?: boolean) => {
      if (beta !== undefined) state = beta ? { beta, waiting: false, version: "0.1.2-beta.1" } : { beta, waiting: true, version: "0.1.2-beta.1" };
      return state;
    });
    const checkGames = vi.fn(async () => "New One Piece rules 0.1.2-beta.2 (Preview cards beta) · Preview cards");
    renderApp({ path: "/settings", platform: { updater: updater({ previewCards, checkGames }) } });
    const box = await screen.findByRole("checkbox", { name: "Beta rules (test formats)" });
    await waitFor(() => expect(box).toBeEnabled());
    expect(box).not.toBeChecked();
    expect(screen.getByText("One Piece game version 0.1.1")).toBeVisible();
    await userEvent.click(box);
    expect(previewCards).toHaveBeenLastCalledWith(true);
    expect(await screen.findByText("One Piece game version 0.1.2-beta.1")).toBeVisible();
    expect(await screen.findByText(/0.1.2-beta.2 \(Preview cards beta\).*next game/)).toBeVisible();
    await userEvent.click(screen.getByRole("checkbox", { name: "Beta rules (test formats)" }));
    expect(previewCards).toHaveBeenLastCalledWith(false);
    expect(await screen.findByText(/applies after the current match/)).toBeVisible();
  });

  it("is absent where the app has no rules updates", async () => {
    renderApp({ path: "/settings", platform: { updater: updater() } });
    await screen.findByText("0.2.0");
    expect(screen.queryByRole("checkbox", { name: "Beta rules (test formats)" })).toBeNull();
  });
});
