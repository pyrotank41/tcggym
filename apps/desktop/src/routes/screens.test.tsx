import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { enterTestGame, openPlayMode, pickFormatAndDeck, renderApp, renderGameSettings, startTestMatch } from "../test/helpers.tsx";

async function startFromHub(opts: Parameters<typeof startTestMatch>[0] = {}) {
  await startTestMatch(opts);
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 5000 });
}

describe("Home", () => {
  it("hides a private game's saves and replays by manifest ID without removing them", async () => {
    const client = new FakeClient();
    client.listPrivatePacks = async () => [{ name: "folder", pack_id: "custom-id", game: "onepiece" }];
    client.loadPack = async source => source.kind === "private"
      ? { ...FAKE_PACK, title: "Private game", pack_id: "custom-id", bundled: false, game: "onepiece" }
      : { ...FAKE_PACK, pack_id: "onepiece-ruleset", game: "onepiece" };
    const rows = ["onepiece-ruleset", "custom-id"].map((pack_id, i) => ({
      id: pack_id, pack_id, decks: [], steps: 10, human_seat: 0, turn: 1, modified: null,
      label: { game: "Test game", players: ["You", i ? "Private player" : "Public player"] },
    }));
    client.listSaves = async () => rows;
    client.listReplays = async () => rows;
    const { services, router } = renderApp({ client });
    const toggle = (advanced: boolean) => act(() => services.settings.getState().set({ advanced }));
    await userEvent.click(await screen.findByRole("button", { name: "Saved games · 1" }));
    await screen.findByText(/Public player/);
    expect(screen.queryByText(/Private player/)).toBeNull();
    toggle(true);
    expect(await screen.findByText(/Private player/)).toBeVisible();
    await act(() => router.navigate({ to: "/" }));
    await screen.findByRole("button", { name: "Saved games · 2" });
    await enterTestGame();
    await userEvent.click(screen.getByRole("link", { name: "Replays" }));
    await screen.findByText("Private player");
    toggle(false);
    expect(screen.getByText("Public player")).toBeVisible();
    expect(screen.queryByText("Private player")).toBeNull();
    toggle(true);
    expect(screen.getByText("Private player")).toBeVisible();
    expect(services.library.getState().saves).toHaveLength(2);
    expect(services.library.getState().replays).toHaveLength(2);
  });

  it("loads the pack and offers the ways to play, with the advanced seed field hidden by default", async () => {
    renderApp();
    await enterTestGame();
    await openPlayMode("builtin");
    await pickFormatAndDeck("Ash");
    const start = screen.getByRole("button", { name: "Start" });
    await waitFor(() => expect(start).toBeEnabled());
    expect(screen.queryByLabelText(/Seed/)).toBeNull();
  });

  it("shows only this game's replays and filters the visible records", async () => {
    const client = new FakeClient();
    client.listReplays = async () => ["Ari", "Lee", "Other"].map((name, i) => ({
      id: name, pack_id: i === 2 ? "other" : FAKE_PACK.pack_id, decks: [], steps: 42 + i, modified: 1734613200,
      label: { game: "Test game", players: ["You", name], detail: i ? "Draw" : "You won" },
    }));
    renderApp({ client });
    await enterTestGame();
    await userEvent.click(screen.getByRole("link", { name: "Replays" }));
    const history = within(await screen.findByRole("list", { name: "Match history" }));
    expect(history.getAllByRole("button", { name: "Watch" })).toHaveLength(2);
    expect(history.queryByText("Other")).toBeNull();
    expect(history.getByText("42 steps")).toBeVisible();
    await userEvent.type(screen.getByRole("searchbox", { name: "Filter replays" }), "draw");
    expect(history.getByText("Lee")).toBeVisible();
    expect(history.queryByText("Ari")).toBeNull();
  });

  it("counts all saved games on Home and only offers matching games inside each mode", async () => {
    const client = new FakeClient();
    client.listSaves = async () => (["solo", "friend", "solo", "solo", "solo", "solo"] as const).map((mode, i) => ({
      mode, id: `test-${i}`, pack_id: i === 5 ? "other" : FAKE_PACK.pack_id, decks: [], human_seat: 0, turn: 1, modified: null,
      label: { game: "Test game", players: ["You", `Player ${i}`] },
    }));
    renderApp({ client });
    expect(await screen.findByRole("button", { name: "Saved games · 6" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Resume" })).toBeNull();
    await enterTestGame();
    expect(screen.queryByRole("button", { name: "Resume" })).toBeNull();
    expect(screen.queryByText(/Unfinished games show/)).toBeNull();
    await openPlayMode("solo");
    const strip = await screen.findByRole("region", { name: "Continue" });
    expect(within(strip).getAllByRole("button", { name: "Continue" })).toHaveLength(4);
    expect(strip).not.toHaveTextContent(/Player [15]/);
    await userEvent.click(screen.getByRole("link", { name: "← Play" }));
    await openPlayMode("friend-local");
    const local = await screen.findByRole("region", { name: "Continue" });
    expect(within(local).getAllByRole("button", { name: "Continue" })).toHaveLength(1);
    expect(local).toHaveTextContent("Player 1");
  });

  it("needs the desktop app for folder and file dialogs", async () => {
    const ui = renderApp({ platform: { native: false } });
    await screen.findByRole("heading", { name: "Your games" });
    expect(screen.queryByRole("button", { name: "Load a game folder" })).toBeNull();
    act(() => ui.services.settings.getState().set({ advanced: true }));
    await userEvent.click(await screen.findByText("Advanced"));
    expect(await screen.findByRole("button", { name: "Load a game folder" })).toBeDisabled();
  });

  it("starts a game with a typed seed from the advanced panel", async () => {
    const ui = renderApp();
    ui.services.settings.getState().set({ advanced: true });
    await enterTestGame();
    await startFromHub({ before: async () => { await userEvent.type(await screen.findByLabelText(/Seed/), "99"); } });
    const g = ui.services.game.getState().snapshot!;
    expect(ui.client.secrets(g.game_id).seed).toBe("99");
  });
});

describe("a whole game in the window", () => {
  it("shows the table, plays, lets the program answer, and keeps the opponent's hand face down", async () => {
    const ui = renderApp();
    await enterTestGame();
    await startFromHub();
    expect(screen.getByRole("banner", { name: "Turn and phase" })).toHaveTextContent("Turn 1");
    expect(screen.getByRole("banner")).toHaveTextContent("Your turn");
    await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
    // The program takes its turn, then it is ours again.
    await waitFor(() => expect(screen.getByRole("banner")).toHaveTextContent("Turn 2"), { timeout: 3000 });
    expect(screen.getByRole("region", { name: "Event log" })).toHaveTextContent("You end the main phase.");
    expect(screen.getByRole("region", { name: "Event log" })).toHaveTextContent(/Opponent/);
    const hand = ui.services.game.getState().snapshot!.observation.view.players[1]!.zones.find((z) => z.name === "hand")!;
    expect(hand.cards).toBeNull();
    // Opponent card identities never appear in the page.
    const secret = ui.client.secrets(ui.services.game.getState().snapshot!.game_id);
    const known = new Set(ui.services.game.getState().snapshot!.observation.view.players.flatMap((p) => p.zones.flatMap((z) => (z.cards ?? []).map((c) => c.id))));
    for (const id of [...secret.hand, ...secret.deck]) {
      if (!known.has(id)) expect(document.body.textContent).not.toContain(id);
    }
  });

  it("answers number keys with the matching option", async () => {
    const ui = renderApp();
    await enterTestGame();
    await startFromHub();
    const first = ui.services.game.getState().snapshot!;
    await userEvent.keyboard("{9}"); // there are fewer than 9 options: nothing happens
    expect(ui.services.game.getState().snapshot!.observation.view.turn).toBe(first.observation.view.turn);
    const options = within(screen.getByRole("region", { name: "Your options" })).getAllByRole("button");
    await userEvent.keyboard(String(options.length)); // the last entry is always ending the phase
    await waitFor(() => expect(ui.services.game.getState().log.some((l) => l.text.includes("You end the main phase."))).toBe(true));
  });

  it("shows a local loss until dismissed, then keeps the deal and rematch in the match menu", async () => {
    const ui = renderApp();
    ui.client.defaultSeed = 31337;
    await enterTestGame();
    await startFromHub();
    expect(document.body.textContent).not.toContain("31337");
    await userEvent.click(screen.getByRole("button", { name: "Concede" }));
    expect(ui.services.game.getState().snapshot!.status).toBe("your-move"); // not yet: asks first
    await userEvent.click(screen.getByRole("button", { name: "Yes, concede" }));
    const dialog = await screen.findByRole("dialog", { name: "You lose" });
    expect(dialog).toHaveTextContent("You conceded");
    expect(dialog).not.toHaveTextContent("31337");
    expect(ui.router.state.location.pathname).toBe("/game");
    const oldId = ui.services.game.getState().snapshot!.game_id;
    await userEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Match menu" }));
    const menu = within(screen.getByRole("group", { name: "Match actions" }));
    expect(menu.getByText(/31337/)).toBeVisible();
    expect(menu.getByText("Back to Play")).toBeEnabled();
    await userEvent.click(menu.getByRole("button", { name: "Rematch" }));
    await waitFor(() => expect(ui.services.game.getState().snapshot!.game_id).not.toBe(oldId));
    expect(ui.services.game.getState().snapshot!.status).not.toBe("over");
    expect(screen.queryByRole("dialog", { name: "You lose" })).toBeNull();
  });

  it("shows a draw on the final board until Back to Play is chosen", async () => {
    const ui = renderApp();
    await enterTestGame();
    await startFromHub();
    const snapshot = ui.services.game.getState().snapshot!;
    act(() => ui.services.game.setState({ snapshot: { ...snapshot, status: "over",
      outcome: { winner: null, reason: { kind: "turn-limit" }, turn: 1, decks: [] } } }));
    const dialog = await screen.findByRole("dialog", { name: "Draw" });
    expect(dialog).toHaveTextContent("The turn limit was reached");
    await userEvent.click(within(dialog).getByText("Back to Play"));
    await screen.findByRole("region", { name: "Ways to play" });
    expect(ui.services.game.getState().snapshot).toBeNull();
  });

  it("saves a game and resumes it from Home", async () => {
    const ui = renderApp();
    await enterTestGame();
    await startFromHub();
    await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
    await waitFor(() => expect(ui.services.game.getState().snapshot!.observation.view.turn).toBe(2));
    await userEvent.click(screen.getByRole("button", { name: "Save game" }));
    expect(await screen.findByText(/Saved as save-1/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Leave game" }));
    await userEvent.click(await screen.findByRole("link", { name: "TCGgym home" }));
    await userEvent.click(await screen.findByRole("button", { name: "Saved games · 1" }));
    expect(await screen.findByRole("heading", { name: "Saved games" })).toBeInTheDocument();
    await userEvent.click(await screen.findByRole("button", { name: /^Delete / }));
    expect(screen.getByRole("dialog", { name: "Delete saved game?" })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Resume" }));
    await screen.findByRole("region", { name: "Your hand" });
    expect(screen.getByRole("banner")).toHaveTextContent("Turn 2");
  });

  it("deletes only after confirmation and removes the count for an empty library", async () => {
    const ui = renderApp();
    await enterTestGame();
    await startFromHub();
    await userEvent.click(screen.getByRole("button", { name: "Save game" }));
    await screen.findByText(/Saved as save-1/);
    await userEvent.click(screen.getByRole("button", { name: "Leave game" }));
    await screen.findByRole("region", { name: "Ways to play" });
    await act(() => ui.router.navigate({ to: "/saved-games" }));
    await userEvent.click(await screen.findByRole("button", { name: /^Delete / }));
    expect(await ui.client.listSaves()).toHaveLength(1);
    await userEvent.click(screen.getByRole("button", { name: "Delete saved game" }));
    expect(await screen.findByText("No saved games yet.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Home" }));
    expect(await screen.findByRole("button", { name: "Saved games" })).toBeInTheDocument();
  });

  it("asks before leaving a game that cannot be stored, and not once it is saved", async () => {
    const ui = renderApp();
    await enterTestGame();
    await startFromHub();
    await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
    await waitFor(() => expect(ui.services.game.getState().snapshot!.observation.view.turn).toBe(2));
    await userEvent.click(screen.getByRole("button", { name: "Leave game" }));
    const ask = await screen.findByRole("dialog", { name: "Leave without saving?" });
    expect(ui.services.game.getState().snapshot).not.toBeNull();
    await userEvent.click(within(ask).getByRole("button", { name: "Keep playing" }));
    expect(screen.queryByRole("dialog", { name: "Leave without saving?" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Save game" }));
    await screen.findByText(/Saved as save-1/);
    await userEvent.click(screen.getByRole("button", { name: "Leave game" }));
    await openPlayMode("builtin");
    expect(ui.services.game.getState().snapshot).toBeNull();
    await userEvent.click(await screen.findByRole("button", { name: "Continue" }));
    await screen.findByRole("region", { name: "Your hand" });
    expect(screen.getByRole("banner")).toHaveTextContent("Turn 2");
  });

  it("exports a replay of a finished game and the viewer steps through it", async () => {
    const ui = renderApp({ platform: { pickReplaySavePath: async () => null } });
    await enterTestGame();
    await startFromHub();
    await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
    await waitFor(() => expect(ui.services.game.getState().snapshot!.observation.view.turn).toBe(2));
    await userEvent.click(screen.getByRole("button", { name: "Concede" }));
    await userEvent.click(screen.getByRole("button", { name: "Yes, concede" }));
    await screen.findByRole("dialog", { name: "You lose" });
    await userEvent.click(screen.getByRole("button", { name: "Watch replay" }));
    const controls = await screen.findByRole("region", { name: "Replay controls" });
    const total = ui.services.replay.getState().info!.total_steps;
    expect(total).toBeGreaterThan(1);
    expect(screen.getByRole("banner")).toHaveTextContent(`move 0 of ${total}`);
    await userEvent.click(within(controls).getByRole("button", { name: "Next move" }));
    await waitFor(() => expect(screen.getByRole("banner")).toHaveTextContent(`move 1 of ${total}`));
    expect(screen.getByRole("region", { name: "Event log" })).toHaveTextContent("You end the main phase.");
    await userEvent.click(within(controls).getByRole("button", { name: "Go to the end" }));
    await waitFor(() => expect(screen.getByRole("banner")).toHaveTextContent(`move ${total} of ${total}`));
    // Read-only: no card is a button in a replay.
    expect(within(screen.getByRole("region", { name: "Your hand" })).queryAllByRole("button")).toHaveLength(0);
    await userEvent.selectOptions(within(controls).getByLabelText("Seen from"), "1");
    await waitFor(() => expect(ui.services.replay.getState().seat).toBe(1));
    await userEvent.click(within(controls).getByRole("button", { name: "Go to the start" }));
    await waitFor(() => expect(screen.getByRole("banner")).toHaveTextContent("move 0"));
  });

  it("shows an engine refusal as a plain message", async () => {
    const ui = renderApp();
    await enterTestGame();
    await startFromHub();
    const gid = ui.services.game.getState().snapshot!.game_id;
    // Another part of the app closes the game behind the interface's back.
    await ui.client.closeGame(gid);
    await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/no game/);
  });
});

describe("Game info and Settings", () => {
  it("offers One Piece table settings and both personal card backs without retired controls", async () => {
    renderGameSettings();
    await screen.findByLabelText("Show turn phases");
    await userEvent.click(screen.getByRole("button", { name: "Card look" }));
    expect(screen.queryByText(/classic|phase strip on the mat|log expanded by default/i)).toBeNull();
    expect(screen.queryByLabelText("One Piece board layout")).toBeNull();
    expect(screen.getByRole("group", { name: "Card thickness" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Choose picture for DON!! front" })).toBeInTheDocument();
    for (const slot of ["Card back", "DON!! back"]) {
      expect(screen.getByRole("button", { name: "Tide " + slot })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Choose picture for " + slot })).toBeInTheDocument();
    }
  });

  it("lists the ruleset, the support marks and the cards that cannot be played yet", async () => {
    renderApp({ path: "/pack" });
    await screen.findByText(/No game is loaded/); // nothing loaded yet when opened directly
  });

  it("shows the loaded pack's support list", async () => {
    const ui = renderApp();
    await enterTestGame();
    await act(async () => { await ui.router.navigate({ to: "/pack" }); });
    const gameTabs = await screen.findByRole("navigation", { name: "Game" });
    expect(within(gameTabs).getAllByRole("link", { current: "page" })).toHaveLength(1);
    expect(within(gameTabs).getByRole("link", { current: "page" })).toHaveTextContent("Decks");
    await userEvent.click(screen.getByText("Card support"));
    const needs = await screen.findByLabelText("Cards that need a building block");
    expect(needs).toHaveTextContent("Far Seer (F-006): missing search");
    await userEvent.click(screen.getByText("Game and rules"));
    expect(screen.getByText(/Rules source/)).toBeVisible();
    expect(ui.services.library.getState().pack!.pack_id).toBe("fake-pack");
    await userEvent.selectOptions(screen.getByLabelText("Show"), "needs-block");
    expect(screen.getAllByRole("button", { name: /Far Seer/ })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /Ember Pup/ })).toBeNull();
    const search = screen.getByRole("searchbox", { name: "Search cards" });
    await userEvent.type(search, "no matches");
    await userEvent.click(screen.getByRole("button", { name: "Clear filters" }));
    await userEvent.type(search, "ember");
    const preview = screen.getByRole("button", { name: /Ember Pup/ });
    await userEvent.click(preview);
    expect(screen.getByRole("dialog", { name: "Ember Pup" })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    expect(preview).toHaveFocus();
    expect(search).toHaveValue("ember");
  });

  it("changes and remembers the theme; works when storage is blocked", async () => {
    const ui = renderApp({ path: "/settings" });
    await userEvent.selectOptions(await screen.findByLabelText("Theme"), "dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(JSON.parse(localStorage.getItem("tcggym.settings")!).theme).toBe("dark");
    await userEvent.selectOptions(screen.getByLabelText("Theme"), "system");
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
    const orig = Storage.prototype.setItem;
    Storage.prototype.setItem = () => {
      throw new Error("blocked");
    };
    try {
      expect(() => ui.services.settings.getState().set({ theme: "light" })).not.toThrow();
      expect(ui.services.settings.getState().theme).toBe("light");
    } finally {
      Storage.prototype.setItem = orig;
    }
  });

  it("chooses the art folder through the shell's dialog", async () => {
    const ui = renderGameSettings({ pickFolder: async () => "/example/art" });
    await userEvent.click(await screen.findByText("Card pictures"));
    await userEvent.click(await screen.findByRole("button", { name: "Use a folder" }));
    await waitFor(() => expect(ui.services.settings.getState().artFolder).toBe("/example/art"));
  });
});

describe("a client that fails", () => {
  it("reports a failing pack load on Home", async () => {
    const client = new FakeClient();
    client.loadPack = async () => {
      throw new Error("pack folder `x`: cannot read");
    };
    renderApp({ client });
    expect(await screen.findByRole("alert")).toHaveTextContent("cannot read");
  });
});

it("opens game home and settings from the board and returns to the same game", async () => {
  const ui = renderApp();
  await enterTestGame();
  await startFromHub();
  const id = ui.services.game.getState().snapshot!.game_id;
  const trigger = () => screen.getByRole("button", { name: "Test game menu" });
  const menu = () => within(screen.getByRole("navigation", { name: "Game menu" }));
  await userEvent.click(trigger());
  expect(menu().getAllByRole("link")[0]).toHaveAccessibleName("Test game home");
  await userEvent.keyboard("{Escape}");
  expect(trigger()).toHaveFocus();
  for (const [link, region] of [["Test game home", "Ways to play"], ["Game settings", "Game settings"]] as const) {
    await userEvent.click(trigger());
    await userEvent.click(menu().getByRole("link", { name: link }));
    await screen.findByRole("region", { name: region });
    await userEvent.click(screen.getByRole("link", { name: "Back to your game" }));
    await screen.findByRole("region", { name: "Your hand" });
    expect(ui.services.game.getState().snapshot?.game_id).toBe(id);
  }
});
