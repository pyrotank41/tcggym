import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type PackSource, type RoomDeck, type RoomStatus } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { enterTestGame, renderApp } from "../test/helpers.tsx";
import { formatGroups } from "../lib/formats.ts";
import { clockSettings } from "./play/PlayFlow.tsx";

const eligible = { public_id: "test-player", accepted: true, online: true, blocked: false, invited: false, community_stats: false, one_piece: true };

class Dated extends FakeClient {
  override async loadPack(source: PackSource) {
    const pack = await super.loadPack(source);
    return { ...pack, players: 2, formats: [
      { id: "standard-2021-04-01", name: "Standard Regulation", effective_on: "2021-04-01", version: "1", banned: [] },
      { id: "standard-2020-04-01", name: "Standard Regulation", effective_on: "2020-04-01", version: "1", banned: [] },
      // Moss plays F-004; Extra bans it, so Moss isn't allowed there.
      { id: "extra-2021-04-01", name: "Extra Regulation", effective_on: "2021-04-01", version: "1", banned: ["F-004"] },
    ] };
  }
}

async function openMode(mode: string, before?: (app: ReturnType<typeof renderApp>) => void) {
  const app = renderApp({ client: new Dated() });
  await enterTestGame();
  before?.(app);
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode } as never }));
  await screen.findByRole("region", { name: "Pick a format" });
  return app;
}
const trail = () => screen.getByRole("navigation", { name: "Steps" });
const deckButton = (name: string) => within(screen.getByRole("list", { name: "Your deck" })).getByRole("button", { name: new RegExp(`^${name}`) });

describe("play flow", () => {
  it("always starts at step 1, pre-selects the remembered picks, and moves on with one click", async () => {
    const app = await openMode("builtin", ({ services }) => services.profile.getState().remember("fake", { format: "standard-2021-04-01", deckId: "ash" }));
    expect(trail()).toHaveTextContent("Pick a format · 1 of 3");
    expect(screen.getByRole("button", { name: /^Standard/, pressed: true })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /^Standard/, pressed: true }));
    await screen.findByRole("region", { name: "Pick a deck" });
    expect(trail()).toHaveTextContent("Standard › Pick a deck · 2 of 3");
    await waitFor(() => expect(deckButton("Ash")).toHaveAttribute("aria-pressed", "true"));
    await userEvent.click(deckButton("Ash"));
    await screen.findByRole("region", { name: "Pick an opponent" });
    expect(trail()).toHaveTextContent("Standard › Ash › Pick an opponent · 3 of 3");
    // Their deck stays hidden: Moss isn't named anywhere before the start.
    expect(screen.queryByText(/Moss/)).not.toBeInTheDocument();
    // Trail jump and Back.
    await userEvent.click(within(trail()).getByRole("button", { name: "Ash" }));
    expect(await screen.findByRole("region", { name: "Pick a deck" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "← Back" }));
    expect(await screen.findByRole("region", { name: "Pick a format" })).toBeInTheDocument();
    // Switching modes starts again at step 1.
    await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "solo" } as never }));
    expect(await screen.findByRole("region", { name: "Pick a format" })).toBeInTheDocument();
    expect(app.services.profile.getState().picks.fake).toEqual({ format: "standard-2021-04-01", deckId: "ash" });
  });

  it("tucks away decks not allowed in the format, filters by search, and notes a remembered deck that isn't allowed", async () => {
    const app = await openMode("solo", ({ services }) => services.profile.getState().remember("fake", { deckId: "moss" }));
    await userEvent.click(screen.getByRole("button", { name: /^Extra/ }));
    await screen.findByRole("region", { name: "Pick a deck" });
    const more = await screen.findByRole("button", { name: /^Show decks not allowed in Extra \(\d+\)$/ });
    expect(within(screen.getByRole("list", { name: "Your deck" })).queryByText("Moss")).not.toBeInTheDocument();
    // A search finds a tucked-away deck and says why it can't be picked.
    await userEvent.type(screen.getByRole("searchbox", { name: "Search Your deck" }), "moss");
    expect(deckButton("Moss")).toHaveAttribute("aria-disabled", "true");
    await userEvent.clear(screen.getByRole("searchbox", { name: "Search Your deck" }));
    await userEvent.click(more.isConnected ? more : screen.getByRole("button", { name: /^Show decks not allowed/ }));
    const names = within(screen.getByRole("list", { name: "Your deck" })).getAllByRole("button").filter(b => b.classList.contains("play-pick"));
    expect(names.findIndex(b => b.getAttribute("aria-disabled"))).toBe(names.filter(b => !b.getAttribute("aria-disabled")).length);
    expect(deckButton("Moss")).toHaveAttribute("title", "Not allowed in Extra");
    // The other view shows the same decks as leader cards, and the choice is kept.
    await userEvent.click(within(screen.getByRole("group", { name: "Show decks as" })).getByRole("button", { name: "Cards" }));
    expect(deckButton("Moss").querySelector(".deck-art")).toBeInTheDocument();
    expect(deckButton("Moss")).toHaveAttribute("aria-disabled", "true");
    expect(JSON.parse(localStorage.getItem("tcggym.settings")!).deckView).toBe("cards");
    expect(screen.getByRole("note")).toHaveTextContent("Moss isn't allowed in Extra. Pick another deck for this game.");
    expect(within(screen.getByRole("list", { name: "Your deck" })).queryByRole("button", { pressed: true })).not.toBeInTheDocument();
    await userEvent.click(deckButton("Moss"));
    expect(screen.getByRole("region", { name: "Pick a deck" })).toBeInTheDocument();
    await userEvent.type(screen.getByRole("searchbox", { name: "Search Your deck" }), "as");
    expect(within(screen.getByRole("list", { name: "Your deck" })).queryByText("Moss")).not.toBeInTheDocument();
    expect(deckButton("Ash")).toBeInTheDocument();
    await userEvent.click(deckButton("Ash"));
    expect(app.services.profile.getState().picks.fake).toEqual({ format: "extra-2021-04-01", deckId: "ash" });
  });

  it("opens the deck viewer from View cards and right-click, and closes it again", async () => {
    await openMode("solo");
    await userEvent.click(screen.getByRole("button", { name: /^Standard/ }));
    await screen.findByRole("region", { name: "Pick a deck" });
    await userEvent.click(screen.getByRole("button", { name: "View cards of Ash" }));
    expect(await screen.findByRole("dialog", { name: "Ash" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.contextMenu(deckButton("Moss"));
    expect(await screen.findByRole("dialog", { name: "Moss" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Use this deck" }));
    expect(await screen.findByRole("region", { name: "Pick an opponent" })).toBeInTheDocument();
    expect(trail()).toHaveTextContent("Standard › Moss › Pick an opponent");
  });

  it("uses a viewed deck for the list it was opened from, not always for you", async () => {
    const app = await openMode("solo");
    await userEvent.click(screen.getByRole("button", { name: /^Standard/ }));
    await userEvent.click(await screen.findByRole("button", { name: /^Ash/ }));
    const other = await screen.findByRole("list", { name: "Other side's deck" });
    await userEvent.click(within(other).getByRole("button", { name: "View cards of Moss" }));
    await userEvent.click(await screen.findByRole("button", { name: "Use this deck" }));
    expect(within(other).getByRole("button", { name: /^Moss/ })).toHaveAttribute("aria-pressed", "true");
    expect(trail()).toHaveTextContent("Standard › Ash › Pick an opponent");
    expect(app.services.profile.getState().picks.fake).toMatchObject({ deckId: "ash" });
  });

  it("starts a built-in game with the picked format and level, choosing their deck only at Start", async () => {
    const app = await openMode("builtin");
    await userEvent.click(screen.getByRole("button", { name: /^Standard/ }));
    await userEvent.click(await screen.findByRole("button", { name: /^Ash/ }));
    await screen.findByRole("region", { name: "Pick an opponent" });
    await userEvent.click(screen.getByRole("radio", { name: "Challenger" }));
    await userEvent.click(screen.getByRole("button", { name: "Start" }));
    await waitFor(() => expect(app.services.game.getState().snapshot?.hub).toMatchObject({ mode: "program", level: "challenger", format: "standard-2021-04-01" }));
  });

  it("starts a game on this computer with Player 2's name and deck", async () => {
    const app = await openMode("friend-local");
    await userEvent.click(screen.getByRole("button", { name: /^Standard/ }));
    await userEvent.click(await screen.findByRole("button", { name: /^Ash/ }));
    await screen.findByRole("region", { name: "Pick an opponent" });
    expect(screen.getByRole("button", { name: "Start" })).toBeDisabled();
    await userEvent.type(screen.getByRole("textbox", { name: "Player 2's name" }), "Nami");
    await userEvent.click(within(screen.getByRole("list", { name: "Player 2's deck" })).getByRole("button", { name: /^Moss/ }));
    await userEvent.click(screen.getByRole("button", { name: "Start" }));
    await waitFor(() => expect(app.services.game.getState().handover ?? app.services.game.getState().snapshot).toBeTruthy());
  });

  it("opens Play a friend as a popup that closes on a click outside, and keeps the public queue disabled", async () => {
    renderApp({ client: new Dated() });
    await enterTestGame();
    expect(screen.getByRole("button", { name: /Find a player.*Coming soon/ })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: /^Play a friend/ }));
    const dialog = await screen.findByRole("dialog", { name: "Play a friend" });
    expect(within(dialog).getByRole("button", { name: /Online room/ })).toHaveAttribute("aria-disabled", "true");
    expect(dialog).toHaveTextContent("Sign in to play online");
    fireEvent.mouseDown(screen.getByTestId("sheet-backdrop"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});

class ExtraRoom extends Dated {
  setup: RoomStatus = {
    own_deck: "moss", generation: 2, joined: [true, true], ready: [false, false], invite: null, started: false, programs: [null, null],
    manifest: { protocol: 2, engine: "1", pack: FAKE_PACK.pack_id, pack_version: "1.0.0", catalog: "abc", ruleset: "test", rules_version: "1", format: "extra-2021-04-01" },
    clock: { timer: { preset: "off" }, elapsed_ms: 0, spent_ms: [0, 0], grace_ms: [90000, 90000], paused: false, overtime_turn: null },
    time_budget_ms: null,
  };
  closed: number[] = [];
  async roomStatus() { return this.setup; }
  async roomPosition() { return null as never; }
  async enterRoom(_address: string, _pack: string, deck: RoomDeck) {
    this.setup = { ...this.setup, own_deck: deck };
    return { game_id: 7, code: "ABCDEFGHIJKL", seat: 1 };
  }
  override async closeGame(id: number) { this.closed.push(id); }
}

describe("joining a room in another format", () => {
  it("goes back to the deck step with the room's format locked when the deck isn't allowed there", async () => {
    vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
    const client = Object.assign(new ExtraRoom(), { readyRoom: vi.fn() });
    const app = renderApp({ client });
    await enterTestGame();
    app.services.account.setState({ status: eligible });
    await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "friend-online" } as never }));
    await userEvent.click(await screen.findByRole("button", { name: /^Standard/ }));
    await waitFor(() => expect(deckButton("Moss")).not.toHaveAttribute("aria-disabled"));
    await userEvent.click(deckButton("Moss"));
    await screen.findByRole("region", { name: "Pick an opponent" });
    await userEvent.type(screen.getByRole("textbox", { name: "Join code" }), "abcdefghijkl");
    await userEvent.click(screen.getByRole("button", { name: "Join room" }));
    await userEvent.click(await screen.findByRole("button", { name: "Pick another deck" }));
    expect(client.readyRoom).not.toHaveBeenCalled();
    expect(client.closed).toContain(7);
    await screen.findByRole("region", { name: "Pick a deck" });
    expect(screen.getByRole("note")).toHaveTextContent("The room plays Extra. Pick a deck allowed there.");
    expect(screen.queryByRole("button", { name: "← Back" })).not.toBeInTheDocument();
    await screen.findByRole("button", { name: /^Show decks not allowed in Extra/ });
    await userEvent.click(deckButton("Ash"));
    await screen.findByRole("region", { name: "Pick an opponent" });
    expect(screen.getByRole("textbox", { name: "Join code" })).toHaveValue("ABCDEFGHIJKL");
    vi.unstubAllEnvs();
  });
});

describe("play flow pieces", () => {
  it("maps the clock: 30 minutes uses the championship preset, Untimed is off", () => {
    expect(clockSettings("championship")).toMatchObject({ mode: "tournament", roundMinutes: 30 });
    expect(clockSettings("off")).toMatchObject({ mode: "off" });
  });
  it("puts long-running formats first and older ones behind More formats", () => {
    const pack = { formats: [
      { id: "standard-2021-04-01", name: "Standard Regulation", effective_on: "2021-04-01", version: "1", banned: [] },
      { id: "standard-2020-04-01", name: "Standard Regulation", effective_on: "2020-04-01", version: "1", banned: [] },
      { id: "extra-2021-04-01", name: "Extra Regulation", effective_on: "2021-04-01", version: "1", banned: [] },
    ] } as never;
    const groups = formatGroups(pack, "2022-01-01");
    expect(groups.main.map((c) => c.id)).toEqual(["standard-2021-04-01", "extra-2021-04-01"]);
    expect(groups.more.map((c) => c.id)).toEqual(["standard-2020-04-01"]);
    expect(groups.events).toEqual([]);
  });
});
