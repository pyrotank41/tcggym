import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type PackSource } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { enterTestGame, openPlayMode, pickFormatAndDeck, renderApp, startTestMatch } from "../test/helpers.tsx";
import { inferredRules } from "../lib/decks.ts";

describe("game picker and hub", () => {
  it("offers Gin Rummy and the game directory on a fresh desktop installation", async () => {
    class Installed extends FakeClient {
      override async loadPack(source: PackSource) {
        const gin = source.kind === "gin-rummy";
        return { ...FAKE_PACK, pack_id: source.kind, title: gin ? "Gin Rummy" : "One Piece" };
      }
    }
    // Exercise Home’s production defaults instead of the single-game test override.
    const client = new Installed();
    Reflect.deleteProperty(client, "bundledSources");
    renderApp({ client, platform: { gameInstallStatus: async () => "absent", installGame: async () => {} } });
    await screen.findByRole("button", { name: "Gin Rummy" });
    expect(screen.queryByRole("button", { name: "One Piece" })).toBeNull();
    expect(screen.getByRole("button", { name: "Add a game" })).toBeEnabled();
  });

  it("labels only games that declare themselves unofficial on Home and in the game header", async () => {
    class Installed extends FakeClient {
      override async loadPack(source: PackSource) {
        return source.kind === "gin-rummy" ? { ...FAKE_PACK, title: "Gin Rummy", pack_id: "gin", game: "gin" }
          : { ...FAKE_PACK, title: "Lunar Paths", pack_id: "lunar", game: "lunar", unofficial: true };
      }
    }
    const client = new Installed();
    Reflect.deleteProperty(client, "bundledSources");
    const app = renderApp({ client });
    const tile = await screen.findByRole("button", { name: "Lunar Paths" });
    expect(within(tile).getByText("Unofficial")).toBeVisible();
    expect(tile).toHaveAccessibleDescription("Unofficial");
    expect(within(screen.getByRole("button", { name: "Gin Rummy" })).queryByText("Unofficial")).toBeNull();
    await userEvent.click(tile);
    expect(await screen.findByRole("heading", { name: "Lunar Paths" })).toBeVisible();
    expect(within(screen.getByRole("navigation", { name: "Main" })).getByText("Unofficial")).toBeVisible();
    act(() => app.services.library.getState().select({ ...FAKE_PACK, title: "Other", unofficial: false }));
    expect(screen.queryByText("Unofficial")).toBeNull();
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
    const { services } = renderApp({ client: new Dated() });
    await enterTestGame();
    await openPlayMode("builtin");
    const formats = screen.getByRole("region", { name: "Pick a format" });
    expect(within(formats).getAllByRole("button")[0]).toHaveTextContent("Standard");
    expect(within(formats).getAllByRole("button")[0]).toHaveTextContent("Current");
    await userEvent.click(within(formats).getByRole("button", { name: "More formats" }));
    expect(within(formats).getByRole("button", { name: /Upcoming from 2099-04-01/ })).toBeInTheDocument();
    await pickFormatAndDeck("Ash", /^Extra/);
    await userEvent.click(screen.getByRole("button", { name: "Start" }));
    await waitFor(() => expect(services.game.getState().snapshot?.hub?.format).toBe("extra-2021-04-01"));
  });

  it("offers a beta test format only as an event choice, with its notes", async () => {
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
    await openPlayMode("builtin");
    expect(screen.queryByText("About this format")).toBeNull();
    await pickFormatAndDeck("Ash", /^Test Double/);
    await userEvent.click(within(screen.getByRole("navigation", { name: "Steps" })).getByRole("button", { name: /Test Double/ }));
    await userEvent.click(await screen.findByText("About this format"));
    expect(screen.getByText("PROVISIONAL: an invented reading for this test.")).toBeVisible();
    await userEvent.click(within(screen.getByRole("region", { name: "Pick a format" })).getByRole("button", { name: /^Test Double/ }));
    const list = await screen.findByRole("list", { name: "Your deck" });
    await userEvent.click(within(list).getByRole("button", { name: /^Ash/ }));
    await screen.findByRole("region", { name: "Pick an opponent" });
    await userEvent.click(screen.getByRole("button", { name: "Start" }));
    await waitFor(() => expect(services.game.getState().snapshot?.hub?.format).toBe("event-double-2021-04-01"));
  });

  it("offers the official clock to a two-player game declaring Life tiebreaks", async () => {
    class Connected extends FakeClient {
      override async loadPack(source: PackSource) {
        return { ...await super.loadPack(source), game: "example", life_tiebreaks: true, players: 2, title: "Example" };
      }
    }
    renderApp({ client: new Connected() });
    await userEvent.click((await screen.findAllByRole("button", { name: "Example" }))[0]!);
    await screen.findByRole("region", { name: "Ways to play" });
    await openPlayMode("builtin");
    await pickFormatAndDeck("Ash");
    const clock = screen.getByRole("radiogroup", { name: "Clock" });
    expect(within(clock).getByRole("radio", { name: "Untimed" })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(within(clock).getByRole("radio", { name: /^30 min/ }));
    expect(within(clock).getByRole("radio", { name: /^30 min/ })).toHaveAttribute("aria-checked", "true");
  });

  it("lists installed games, opens a chosen hub and remembers the choice", async () => {
    class WithPrivate extends FakeClient {
      override async listPrivatePacks() { return [{ name: "new-pack", game: "lunar" }]; }
      override async loadPack(source: PackSource) {
        return source.kind === "private" ? { ...FAKE_PACK, pack_id: "lunar-pack", game: "lunar", title: "Lunar Paths", pack_version: "1.2", official_rules: true } : super.loadPack(source);
      }
    }
    const app = renderApp({ client: new WithPrivate() });
    act(() => app.services.settings.getState().set({ advanced: true }));
    const tile = await screen.findByRole("button", { name: "Lunar Paths" });
    expect(tile).toHaveTextContent("Rules 1.2");
    expect(tile).not.toHaveTextContent("Verified by TCGgym");
    await userEvent.click(tile);
    expect(await screen.findByRole("heading", { name: "Lunar Paths" })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: /^Play a friend/ })).toBeInTheDocument();
    expect(app.services.library.getState().pack?.pack_id).toBe("lunar-pack");
    app.unmount();
    renderApp({ client: new WithPrivate() });
    expect(await screen.findByRole("button", { name: "Lunar Paths" })).toHaveTextContent("Last played");
  });

  it("clears the board and log on handover and then reveals only the new seat", async () => {
    const { services, client } = renderApp();
    await enterTestGame();
    await startTestMatch({ mode: "friend-local" });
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
    expect(JSON.parse(client.handedOut.at(-1)!)).toEqual({ game_id: expect.any(Number), handover: 1, pack_id: "fake-pack", hub: { match_id: expect.any(String), mode: "friend" } });
    expect(screen.queryByRole("region", { name: "Your hand" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Event log" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Player 2 is ready" }));
    await screen.findByRole("region", { name: "Your hand" });
    const view = services.game.getState().snapshot!.observation.view;
    expect(view.viewer).toBe(1);
    expect(view.players[0]?.zones.find((zone) => zone.name === "hand")?.cards).toBeNull();
  });

});

describe("visual deck builder", () => {
  it("shows a current warning in the library and keeps format changes in the builder", async () => {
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
    await userEvent.click(screen.getByRole("link", { name: "Decks" }));
    const ash = await screen.findByRole("button", { name: /^View Ash/ });
    expect(screen.queryByRole("combobox", { name: "Format" })).toBeNull();
    expect(within(ash).getByText(/F-005 rotated out/)).toBeVisible();
    const moss = screen.getByRole("button", { name: /^View Moss/ });
    expect(within(moss).queryByText(/Legal in/)).toBeNull();
    await userEvent.click(ash);
    await userEvent.click(screen.getByRole("button", { name: "Edit a copy" }));
    expect(await screen.findByText(/F-005 rotated out of Standard Regulation on 2021-04-01/)).toBeVisible();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Format" }), "extra-2021-04-01");
    expect(screen.queryByText(/F-005 rotated out/)).toBeNull();
  });

  it("reserves the card preview before hovering a card in the deck", async () => {
    renderApp();
    await enterTestGame();
    await userEvent.click(screen.getByRole("link", { name: "Decks" }));
    await userEvent.click((await screen.findAllByRole("button", { name: /^View / }))[0]!);
    await userEvent.click(screen.getByRole("button", { name: "Edit a copy" }));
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
    await userEvent.click(screen.getByRole("link", { name: "Decks" }));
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

  const app = renderApp({ client: new TwoEditions() });
  act(() => app.services.settings.getState().set({ advanced: true }));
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
  await userEvent.click(screen.getByRole("link", { name: "Decks" }));
  await userEvent.click(await screen.findByRole("button", { name: "New deck" }));
  const pool = within(screen.getByRole("list", { name: "Card pool" }));
  const paired = pool.getByRole("button", { name: new RegExp(`Cannot be in the same deck as ${second!.name}`) });
  expect(paired).toHaveTextContent("Banned pair");
  expect(pool.queryByRole("button", { name: /Banned in this format/ })).toBeNull();
  await userEvent.click(screen.getByRole("checkbox", { name: "Only cards for this format" }));
  expect(pool.getByRole("button", { name: /Banned in this format/ })).toHaveTextContent("Not in this format");
  await userEvent.click(paired);
  await userEvent.click(pool.getByRole("button", { name: new RegExp(`Cannot be in the same deck as ${first!.name}`) }));
  expect(screen.getByText(new RegExp(`${second!.name} cannot be in the same deck as ${first!.name}`))).toBeVisible();
  await userEvent.click(pool.getByRole("button", { name: /Banned in this format/ }));
  expect(screen.getByText(`${banned!.name} is banned in this format.`)).toBeVisible();
  expect(within(screen.getByRole("list", { name: "Deck cards" })).queryByRole("button", { name: new RegExp(`^Remove ${banned!.name}`) })).toBeNull();
});

describe("built-in rules-family games", () => {
  it("sets up a built-in rules-family game without decks, program levels or ranked play", async () => {
    class WithFamily extends FakeClient {
      override async loadPack(source: PackSource) {
        return { ...await super.loadPack(source), game: "gin-rummy", title: "Gin Rummy", family: "knock-rummy" };
      }
    }
    renderApp({ client: new WithFamily() });
    const tile = (await screen.findAllByRole("button", { name: "Gin Rummy" }))[0]!;
    expect(tile).toHaveTextContent(/Built in/);
    await userEvent.click(tile);
    expect(screen.queryByRole("button", { name: "Ranked" })).toBeNull();
    await userEvent.click(await screen.findByRole("button", { name: /^Play the computer/ }));
    await screen.findByRole("region", { name: "Pick an opponent" });
    expect(screen.queryByRole("radiogroup", { name: "Level" })).toBeNull();
    expect(screen.queryByRole("list", { name: "Your deck" })).toBeNull();
    expect(screen.getByRole("button", { name: "Start" })).toBeEnabled();
  });
});
