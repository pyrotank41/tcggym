import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type PackSource } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { managePictures, renderApp, renderGameSettings } from "../test/helpers.tsx";
import type { Account } from "./AccountCard.tsx";
import type { ArtTools, CardDataStatus } from "../stores/art.ts";
import { COMMUNITY, NOT_INSTALLED } from "./OnePieceCards.tsx";

type CardData = NonNullable<ArtTools["cardData"]>;
type Pictures = NonNullable<ArtTools["pictures"]>;
const none: CardDataStatus = { version: null, community: null, active: "0.1.1", waiting: false };
const official: CardDataStatus = { version: "1.0.0", community: null, active: "0.1.1+cards.1.0.0", waiting: false };
const community: CardDataStatus = { version: "1.0.0", community: { label: "community.abcdefabcdef", version: "7.0.0", count: 12 }, active: "0.1.1+community.abcdefabcdef", waiting: false };

function tools(cardData: CardData, pictures: Pictures = vi.fn<Pictures>(async () => null)): ArtTools {
  return { cardData, pictures, status: vi.fn(async () => ({ total: 0, present: 0 })), start: vi.fn(), cancel: vi.fn() };
}

it("says the card list isn't installed yet without asking anyone to sign in", async () => {
  const account = vi.fn<Account>().mockResolvedValue(null);
  renderGameSettings({ account, art: tools(vi.fn<CardData>(async () => none)) });
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  expect((await screen.findByText(NOT_INSTALLED)).closest("details")).toBeNull();
  expect(NOT_INSTALLED).toContain("import decks");
  // Signing in is only for pictures.
  await managePictures();
  expect(screen.getByText("Sign in to add One Piece card pictures.")).toBeInTheDocument();
  expect(screen.queryByText("Add One Piece pictures")).toBeNull();
});

it("keeps the installed card list at the top when pictures are removed", async () => {
  const account = vi.fn<Account>().mockResolvedValue(null);
  const pictures = vi.fn<Pictures>(async action => action === "status" ? "1.0.0" : null);
  const pack = { ...FAKE_PACK, game: "onepiece", pack_id: "onepiece-ruleset", pack_version: "0.1.1+cards.1.0.0" };
  renderGameSettings({ account, art: tools(vi.fn<CardData>(async () => official), pictures) }, pack);
  await managePictures();
  await screen.findByText(/Pictures 1.0.0 installed/);
  expect(screen.getByText("Picture sources").closest("details")).not.toHaveTextContent(/card list|comes with the app/i);
  await userEvent.click(screen.getByText("Remove pictures"));
  expect(screen.getByText(/Your card list, decks, saves and your own art stay here./)).toBeInTheDocument();
  await userEvent.click(screen.getByText("Confirm removal"));
  await waitFor(() => expect(pictures.mock.calls.map(c => c[0])).toEqual(["status", "remove"]));
  // The card list stays.
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  const row = screen.getByText("Card list").parentElement!;
  expect(row).toBeVisible();
  expect(row).toHaveTextContent("1.0.0");
});

it("loads a community card source on request, labels it as unverified and removes it", async () => {
  let current = official;
  const cardData = vi.fn<CardData>(async action => {
    if (action.type === "community_file" || action.type === "community_link") current = community;
    if (action.type === "community_remove") current = official;
    return current;
  });
  const ui = renderGameSettings({ account: vi.fn<Account>().mockResolvedValue(null), art: tools(cardData) });
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  await waitFor(() => expect(ui.services.art.getState().cardData).toEqual(official));
  expect(screen.queryByText("Community card source")).toBeNull();
  act(() => ui.services.settings.getState().set({ advanced: true }));
  await userEvent.click(await screen.findByText("Community card source"));
  await userEvent.type(screen.getByLabelText(/direct HTTPS link/), "https://example.org/cards.tar");
  await userEvent.click(screen.getByRole("button", { name: "Load from link" }));
  expect(cardData).toHaveBeenCalledWith({ type: "community_link", link: "https://example.org/cards.tar" });
  expect((await screen.findAllByText(COMMUNITY)).length).toBeGreaterThan(0);
  expect(COMMUNITY).toBe("Community card source, not verified by TCGgym");
  await userEvent.click(screen.getByRole("button", { name: "Remove community source" }));
  expect(cardData).toHaveBeenCalledWith({ type: "community_remove" });
  await waitFor(() => expect(screen.queryByText(COMMUNITY)).toBeNull());
  await userEvent.click(screen.getByRole("button", { name: "Choose a card package file…" }));
  expect(cardData).toHaveBeenCalledWith({ type: "community_file" });
});

function onePiece(packVersion: string) {
  class Installed extends FakeClient {
    override async loadPack(source: PackSource) {
      const one = source.kind === "onepiece";
      return { ...FAKE_PACK, pack_id: one ? "onepiece-ruleset" : source.kind, game: one ? "onepiece" : "gin", title: one ? "One Piece" : "Gin Rummy", pack_version: one ? packVersion : "1", bundled: true };
    }
  }
  const client = new Installed();
  Reflect.deleteProperty(client, "bundledSources");
  return client;
}

it("keeps the practice decks in the hub when no card list is installed", async () => {
  const account = vi.fn<Account>().mockResolvedValue(null);
  renderApp({ client: onePiece("0.1.1"), platform: { account, art: tools(vi.fn<CardData>(async () => none)) } });
  const tile = await screen.findByRole("button", { name: "One Piece" });
  expect(tile).toHaveTextContent("Verified by TCGgym");
  await userEvent.click(tile);
  await screen.findByText(NOT_INSTALLED);
  expect(screen.getByRole("button", { name: /^Play the computer/ })).toBeInTheDocument();
});

it("marks a community card source wherever the card version is shown", async () => {
  const account = vi.fn<Account>().mockResolvedValue(null);
  renderApp({ client: onePiece("0.1.1+community.abcdefabcdef"), platform: { account, art: tools(vi.fn<CardData>(async () => community)) } });
  const tile = await screen.findByRole("button", { name: "One Piece" });
  expect(tile).toHaveTextContent(COMMUNITY);
  expect(tile).not.toHaveTextContent("Verified by TCGgym");
  await userEvent.click(tile);
  expect((await screen.findAllByText(new RegExp(COMMUNITY))).length).toBeGreaterThan(1);
});

it("says nothing about cards in the hub when the official list and pictures are installed", async () => {
  const account = vi.fn<Account>().mockResolvedValue(null);
  const pictures = vi.fn<Pictures>(async () => "1.0.0");
  const cardData = vi.fn<CardData>(async () => official);
  renderApp({ client: onePiece("0.1.1+cards.1.0.0"), platform: { account, art: tools(cardData, pictures) } });
  const tile = await screen.findByRole("button", { name: "One Piece" });
  expect(tile).toHaveTextContent("Cards 1.0.0");
  await userEvent.click(tile);
  await waitFor(() => expect(cardData).toHaveBeenCalled());
  await waitFor(() => expect(pictures).toHaveBeenCalled());
  expect(screen.queryByText("One Piece cards")).toBeNull();
  expect(screen.queryByText(NOT_INSTALLED)).toBeNull();
});

it("says when a community card source doesn't work with the current rules", async () => {
  const problem = "This community card source doesn't work with the current game rules.";
  const unusable: CardDataStatus = { ...community, problem, active: "0.1.1+cards.1.0.0" };
  const ui = renderGameSettings({ account: vi.fn<Account>().mockResolvedValue(null), art: tools(vi.fn<CardData>(async () => unusable)) });
  await userEvent.click(await screen.findByRole("button", { name: "Rules & formats" }));
  expect((await screen.findByText(`${problem} New games use the official card list 1.0.0.`)).closest("details")).toBeNull();
  act(() => ui.services.settings.getState().set({ advanced: true }));
  await userEvent.click(await screen.findByText("Community card source"));
  expect(await screen.findByRole("alert")).toHaveTextContent(problem);
});

it("offers a signed-out player a direct list download and retry without fetching artwork", async () => {
  localStorage.setItem("tcggym.settings", JSON.stringify({ autoCheckUpdates: false }));
  const data = vi.fn<CardData>().mockResolvedValue(none);
  const art = tools(data);
  const checkGames = vi.fn().mockRejectedValueOnce(new Error("offline")).mockImplementation(async () => {
    data.mockResolvedValue(official);
    return "New card list 1.0.0";
  });
  renderGameSettings({ art, account: vi.fn<Account>().mockResolvedValue(null), updater: {
    appVersion: async () => "0.3.5", check: async () => null, download: vi.fn(), apply: vi.fn(),
    confirm: vi.fn(), restart: vi.fn(), checkGames,
  } });
  const button = () => screen.findByRole("button", { name: "Download card list" });
  await userEvent.click(await button());
  expect(await screen.findByRole("alert")).toHaveTextContent("Couldn’t download");
  await userEvent.click(await button());
  await waitFor(() => expect(screen.queryByText(NOT_INSTALLED)).toBeNull());
  expect(checkGames).toHaveBeenCalledTimes(2);
  expect(art.pictures).not.toHaveBeenCalled();
});
