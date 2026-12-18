import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type PackSource } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { enterTestGame, renderApp } from "../test/helpers.tsx";
import { inferredRules } from "../lib/decks.ts";

describe("game picker and hub", () => {
  it("offers exactly One Piece and Gin Rummy on a fresh installation", async () => {
    class Installed extends FakeClient {
      override async loadPack(source: PackSource) {
        const gin = source.kind === "gin-rummy";
        return { ...FAKE_PACK, pack_id: source.kind, title: gin ? "Gin Rummy" : "One Piece" };
      }
    }
    // Exercise Home’s production defaults instead of the single-game test override.
    const client = new Installed();
    Reflect.deleteProperty(client, "bundledSources");
    renderApp({ client });
    await screen.findByRole("button", { name: "Gin Rummy" });
    expect([...document.querySelectorAll(".game-tile")].map(tile => tile.getAttribute("aria-label")))
      .toEqual(["One Piece", "Gin Rummy"]);
  });

  it("defaults to Current and passes the selected format into the match", async () => {
    class Dated extends FakeClient {
      override async loadPack(source: PackSource) {
        const pack = await super.loadPack(source);
        return { ...pack, formats: [
          ...["2020-04-01", "2021-04-01", "2099-04-01"].map(day =>
            ({ id: "standard-" + day, name: "Standard Regulation", effective_on: day, version: day, banned: [] })),
          { id: "extra-2021-04-01", name: "Extra Regulation", effective_on: "2021-04-01", version: "1", banned: [] },
        ] };
      }
    }
    const client = new Dated();
    const { services } = renderApp({ client });
    await enterTestGame();
    const select = screen.getByRole("combobox", { name: "Format" });
    expect(select).toHaveDisplayValue("Standard Regulation · Current");
    expect(screen.getByRole("option", { name: "Standard Regulation · Upcoming from 2099-04-01" })).toBeInTheDocument();
    await userEvent.selectOptions(select, "extra-2021-04-01");
    expect(select).toHaveDisplayValue("Extra Regulation");
    await userEvent.selectOptions(select, "standard-2020-04-01");
    expect(select).toHaveValue("standard-2020-04-01");
    const start = screen.getByRole("button", { name: "Start match" });
    await waitFor(() => expect(start).toBeEnabled());
    await userEvent.click(start);
    await waitFor(() => expect(services.game.getState().snapshot?.hub?.format).toBe("standard-2020-04-01"));
  });

  it("offers a beta test format only as an explicit casual choice, with its notes, never for ranked", async () => {
    class Beta extends FakeClient {
      override async loadPack(source: PackSource) {
        const pack = await super.loadPack(source);
        return { ...pack, players: 2, formats: [
          { id: "standard-2021-04-01", name: "Standard Regulation", effective_on: "2021-04-01", version: "1", banned: [] },
          { id: "event-double-2021-04-01", name: "Test Double (beta)", effective_on: "2021-04-01", version: "1", banned: [], beta: true,
            notes: ["PROVISIONAL: an invented reading for this test."] },
        ] };
      }
    }
    const { services } = renderApp({ client: new Beta() });
    await enterTestGame();
    const select = screen.getByRole("combobox", { name: "Format" });
    expect(select).toHaveDisplayValue("Standard Regulation · Current");
    expect(screen.queryByText("About this format")).toBeNull();
    await userEvent.selectOptions(select, "event-double-2021-04-01");
    expect(select).toHaveDisplayValue("Test Double (beta)");
    await userEvent.click(screen.getByText("About this format"));
    expect(screen.getByText("PROVISIONAL: an invented reading for this test.")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Ranked" }));
    expect(select).toHaveDisplayValue("Standard Regulation · Current");
    expect(select).toBeDisabled();
    expect(screen.queryByText("About this format")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Play against a program" }));
    await userEvent.selectOptions(select, "event-double-2021-04-01");
    const start = screen.getByRole("button", { name: "Start match" });
    await waitFor(() => expect(start).toBeEnabled());
    await userEvent.click(start);
    await waitFor(() => expect(services.game.getState().snapshot?.hub?.format).toBe("event-double-2021-04-01"));
  });

  it("keeps independent clock defaults and undo settings for each mode", async () => {
    class Connected extends FakeClient {
      override async loadPack(source: PackSource) {
        return { ...await super.loadPack(source), game: "onepiece", title: "One Piece" };
      }
    }
    const client = new Connected();
    renderApp({ client });
    await userEvent.click((await screen.findAllByRole("button", { name: "One Piece" }))[0]!);
    expect(screen.getByRole("button", { name: "Off" })).toHaveAttribute("aria-pressed", "true");
    const allowUndo = screen.getByRole("switch", { name: "Allow undo" });
    expect(allowUndo).not.toBeChecked();
    await userEvent.click(allowUndo);
    await userEvent.click(screen.getByRole("button", { name: "Championship" }));
    expect(screen.getByText("30 min + 5 min extra")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
    expect(screen.getByRole("button", { name: "Store" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("35 min + 5 min extra")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Custom" }));
    const length = screen.getByLabelText("Minutes per round");
    await userEvent.clear(length);
    expect(screen.getByRole("button", { name: "Start pass and play" })).toBeDisabled();
    await userEvent.type(length, "12");
    expect(screen.getByText("12 min + 5 min extra")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Play against a program" }));
    expect(screen.getByRole("button", { name: "Off" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByLabelText("Program level")).toBeEnabled();
    expect(screen.getByRole("button", { name: "Start match" })).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "Ranked" }));
    expect(screen.queryByLabelText("Opponent")).toBeNull();
    expect(screen.queryByRole("switch", { name: "Allow undo" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Play against a program" }));
    expect(screen.getByRole("switch", { name: "Allow undo" })).toBeChecked();
  });

  it("lists installed games, opens a chosen hub and remembers the choice", async () => {
    class WithPrivate extends FakeClient {
      override async listPrivatePacks() { return [{ name: "new-pack", game: "lunar" }]; }
      override async loadPack(source: PackSource) {
        return source.kind === "private" ? { ...FAKE_PACK, pack_id: "lunar-pack", game: "lunar", title: "Lunar Paths", pack_version: "1.2", official_rules: true } : super.loadPack(source);
      }
    }
    const app = renderApp({ client: new WithPrivate() });
    const tile = await screen.findByRole("button", { name: "Lunar Paths" });
    expect(tile).toHaveTextContent("Rules 1.2");
    expect(tile).not.toHaveTextContent("Verified by TCGgym");
    await userEvent.click(tile);
    expect(await screen.findByRole("heading", { name: "Lunar Paths" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Play with a friend" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Game info" }));
    await userEvent.click(await screen.findByRole("button", { name: "Refresh local cards" }));
    expect(await screen.findByText("Reloaded local cards, images and deck lists.")).toBeVisible();
    expect(app.services.library.getState().pack?.pack_id).toBe("lunar-pack");
    app.unmount();
    renderApp({ client: new WithPrivate() });
    expect(await screen.findByRole("button", { name: "Lunar Paths" })).toHaveTextContent("Last played");
  });

  it("clears the board and log on handover and then reveals only the new seat", async () => {
    const { services, client } = renderApp();
    await enterTestGame();
    await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
    const start = screen.getByRole("button", { name: "Start pass and play" });
    await waitFor(() => expect(start).toBeEnabled());
    await userEvent.click(start);
    expect(await screen.findByRole("heading", { name: "Player 1’s turn to act" })).toBeInTheDocument();
    expect(services.game.getState().snapshot).toBeNull();
    expect(screen.queryByRole("region", { name: "Your hand" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Player 1 is ready" }));
    await screen.findByRole("region", { name: "Your hand" });
    expect(services.game.getState().snapshot?.observation.view.viewer).toBe(0);
    await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
    expect(await screen.findByRole("heading", { name: "Player 2’s turn to act" })).toBeInTheDocument();
    expect(services.game.getState().snapshot).toBeNull();
    expect(services.game.getState().log).toEqual([]);
    expect(screen.getByText("Pass the computer to Player 2.")).toBeVisible();
    expect(document.querySelector(".card-face, [data-card-handle], [data-zone-box]")).toBeNull();
    expect(JSON.parse(client.handedOut.at(-1)!)).toEqual({ game_id: expect.any(Number), handover: 1, pack_id: "fake-pack" });
    expect(screen.queryByRole("region", { name: "Your hand" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Event log" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Player 2 is ready" }));
    await screen.findByRole("region", { name: "Your hand" });
    const view = services.game.getState().snapshot!.observation.view;
    expect(view.viewer).toBe(1);
    expect(view.players[0]?.zones.find((zone) => zone.name === "hand")?.cards).toBeNull();
  });

  it("records a ranked concession and links the finished replay", async () => {
    const { services } = renderApp();
    await enterTestGame();
    await userEvent.click(screen.getByRole("button", { name: "Ranked" }));
    const start = screen.getByRole("button", { name: "Start ranked match" });
    await waitFor(() => expect(start).toBeEnabled());
    await userEvent.click(start);
    await userEvent.click(await screen.findByRole("button", { name: "Concede" }));
    await userEvent.click(screen.getByRole("button", { name: "Yes, concede" }));
    const result = await screen.findByRole("dialog", { name: "Game result" });
    await userEvent.click(within(result).getByRole("button", { name: "Back to hub" }));
    await userEvent.click(await screen.findByRole("button", { name: "Bounty log" }));
    expect(await screen.findByText("Loss · -16 bounty")).toBeInTheDocument();
    expect(services.profile.getState().matches[0]?.replayId).toBeTruthy();
    expect(await screen.findByRole("button", { name: "Watch replay" })).toBeInTheDocument();
  });
});

describe("visual deck builder", () => {
  it("lists each ready-made deck's legal formats even when Standard is selected", async () => {
    class Rotating extends FakeClient {
      override async loadPack(source: PackSource) {
        const pack = await super.loadPack(source);
        const shared = { effective_on: "2021-04-01", version: "1", banned: [] };
        return { ...pack, formats: [
          { ...shared, id: "standard-2021-04-01", name: "Standard Regulation",
            block_errors: { "F-005": "F-005 rotated out of Standard Regulation on 2021-04-01 (block 1)." } },
          { ...shared, id: "extra-2021-04-01", name: "Extra Regulation" },
        ] };
      }
    }
    renderApp({ client: new Rotating() });
    await enterTestGame();
    await userEvent.click(screen.getByRole("button", { name: "Decks" }));
    const ash = await screen.findByRole("button", { name: "Build from Ash" });
    expect(within(ash).getByText("Legal in Extra Regulation")).toBeVisible();
    const moss = screen.getByRole("button", { name: "Build from Moss" });
    expect(within(moss).getByText("Legal in Standard Regulation · Current, Extra Regulation")).toBeVisible();
    await userEvent.click(ash);
    expect(await screen.findByText(/F-005 rotated out of Standard Regulation on 2021-04-01/)).toBeVisible();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Format" }), "extra-2021-04-01");
    expect(screen.queryByText(/F-005 rotated out/)).toBeNull();
  });

  it("reserves the card preview before hovering a card in the deck", async () => {
    renderApp();
    await enterTestGame();
    await userEvent.click(screen.getByRole("button", { name: "Decks" }));
    await userEvent.click((await screen.findAllByRole("button", { name: /^Build from / }))[0]!);
    const preview = screen.getByRole("region", { name: "Card preview" }).parentElement;
    expect(preview).toHaveClass("deck-hover-preview");
    const cards = within(screen.getByRole("list", { name: "Deck cards" }));
    const tile = cards.getAllByRole("button", { name: /^Remove / })[0]!;
    const before = Number(tile.querySelector(".deck-count")?.textContent?.slice(1));
    await userEvent.hover(tile);
    expect(screen.getByRole("region", { name: "Card preview" }).parentElement).toBe(preview);
    await userEvent.click(tile);
    if (before === 1) expect(tile).not.toBeInTheDocument();
    else expect(tile.querySelector(".deck-count")).toHaveTextContent(`×${before - 1}`);
  });

  it("picks cards by face, previews them, and saves a renamed deck", async () => {
    renderApp();
    await enterTestGame();
    await userEvent.click(screen.getByRole("button", { name: "Decks" }));
    await userEvent.click(await screen.findByRole("button", { name: "New deck" }));
    const search = screen.getByRole("searchbox", { name: "Search cards" });
    const card = FAKE_PACK.cards.find((item) => item.id === "F-001")!;
    await userEvent.type(search, card.name);
    const add = await screen.findByRole("button", { name: `Add ${card.name} (${card.id})` });
    await userEvent.hover(add);
    expect(screen.getByRole("region", { name: "Card preview" })).toHaveTextContent(card.name);
    await userEvent.click(add);
    const deckCards = screen.getByRole("list", { name: "Deck cards" });
    expect(within(deckCards).getByRole("button", { name: `Remove ${card.name} (${card.id}), 1 copy` })).toHaveTextContent("×1");
    const name = screen.getByRole("textbox", { name: "Deck name" });
    await userEvent.clear(name);
    await userEvent.type(name, "My practice list");
    await userEvent.click(screen.getByRole("button", { name: "Save deck" }));
    expect(screen.getByText("Deck saved")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Back to decks" }));
    expect(screen.getByRole("button", { name: /My practice list/ })).toHaveTextContent(/\d+ \/ \d+/);
  });
});

it("features the larger installed card pool and keeps the other edition accessible", async () => {
  class TwoEditions extends FakeClient {
    override async listPrivatePacks() {
      return [{ name: "small", game: "lunar" }, { name: "large", game: "lunar" }];
    }
    override async loadPack(source: PackSource) {
      if (source.kind !== "private") return super.loadPack(source);
      const large = source.name === "large";
      return {
        ...FAKE_PACK, pack_id: source.name, game: "lunar", title: large ? "Lunar Paths" : "Lunar Paths Starter",
        cards: large ? FAKE_PACK.cards : FAKE_PACK.cards.slice(0, 1),
      };
    }
  }

  renderApp({ client: new TwoEditions() });
  expect(await screen.findByRole("button", { name: "Lunar Paths" })).toBeVisible();
  expect(screen.getByText("Other installed games").closest("details")).not.toHaveAttribute("open");
  await userEvent.click(screen.getByText("Other installed games"));
  await userEvent.click(screen.getByRole("button", { name: "Lunar Paths Starter" }));
  expect(await screen.findByRole("heading", { name: "Lunar Paths Starter" })).toBeVisible();
});


it("marks deck bans and names the other card in a banned pair", async () => {
  const [first, second, banned] = FAKE_PACK.cards;
  class WithBans extends FakeClient {
    async hubRules() {
      return {
        ...inferredRules(FAKE_PACK), banned: [banned!.id], banned_pairs: [[first!.id, second!.id]] as [string, string][],
      };
    }
  }

  renderApp({ client: new WithBans() });
  await enterTestGame();
  await userEvent.click(screen.getByRole("button", { name: "Decks" }));
  await userEvent.click(await screen.findByRole("button", { name: "New deck" }));
  const pool = within(screen.getByRole("list", { name: "Card pool" }));
  const paired = pool.getByRole("button", { name: new RegExp(`Cannot be in the same deck as ${second!.name}`) });
  expect(paired).toHaveTextContent("Banned pair");
  expect(pool.getByRole("button", { name: /Banned in this format/ })).toHaveTextContent("Banned");
  await userEvent.click(paired);
  await userEvent.click(pool.getByRole("button", { name: new RegExp(`Cannot be in the same deck as ${first!.name}`) }));
  expect(screen.getByText(new RegExp(`${second!.name} cannot be in the same deck as ${first!.name}`))).toBeVisible();
  await userEvent.click(pool.getByRole("button", { name: /Banned in this format/ }));
  expect(screen.getByText(`${banned!.name} is banned in this format.`)).toBeVisible();
  expect(within(screen.getByRole("list", { name: "Deck cards" })).queryByRole("button", { name: new RegExp(`^Remove ${banned!.name}`) })).toBeNull();
});

it("swaps the two lists and remembers the successful matchup without retaining a seed", async () => {
  const app = renderApp();
  await enterTestGame();
  await userEvent.click(screen.getByRole("button", { name: "Swap decks" }));
  expect(screen.getByLabelText("Your deck")).toHaveValue("moss");
  expect(screen.getByLabelText("Opponent's deck")).toHaveValue("ash");
  await userEvent.selectOptions(screen.getByLabelText("Program level"), "challenger");
  await userEvent.click(screen.getByRole("button", { name: "Start match" }));
  await screen.findByRole("region", { name: "Your hand" });
  await act(async () => { await app.router.navigate({ to: "/hub" }); });
  expect(await screen.findByLabelText("Your deck")).toHaveValue("moss");
  expect(screen.getByLabelText("Program level")).toHaveValue("challenger");
  await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
  expect(screen.getByLabelText("Player 1 deck")).toHaveValue("ash");
});

describe("built-in rules-family games", () => {
  it("sets up a built-in rules-family game without decks, program levels or ranked play", async () => {
    class WithFamily extends FakeClient {
      override async loadPack(source: PackSource) {
        return { ...await super.loadPack(source), game: "gin-rummy", title: "Gin Rummy", family: "knock-rummy" };
      }
    }
    renderApp({ client: new WithFamily() });
    await userEvent.click((await screen.findAllByRole("button", { name: "Gin Rummy" }))[0]!);
    expect(await screen.findByText(/Built in/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Ranked" })).toBeNull();
    expect(screen.queryByLabelText("Program level")).toBeNull();
    expect(screen.queryByLabelText("Your deck")).toBeNull();
    expect(screen.queryByRole("button", { name: "Decks" })).toBeNull();
    expect(screen.getByRole("button", { name: "Start match" })).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
    expect(screen.getByRole("button", { name: "Start pass and play" })).toBeEnabled();
  });
});
