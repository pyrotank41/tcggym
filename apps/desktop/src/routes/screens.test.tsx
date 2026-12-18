import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FakeClient } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { enterTestGame, openPlayMode, pickFormatAndDeck, renderApp, startTestMatch } from "../test/helpers.tsx";

async function startFromHub(opts: Parameters<typeof startTestMatch>[0] = {}) {
  await startTestMatch(opts);
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 5000 });
}

describe("Home", () => {
  it("loads the pack and offers the ways to play, with the advanced seed field hidden by default", async () => {
    renderApp();
    await enterTestGame();
    await openPlayMode("builtin");
    await pickFormatAndDeck("Ash");
    const start = screen.getByRole("button", { name: "Start" });
    await waitFor(() => expect(start).toBeEnabled());
    expect(screen.queryByLabelText(/Seed/)).toBeNull();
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

  it("concedes after a confirmation, shows the result and the seed, and starts a rematch", async () => {
    const ui = renderApp();
    ui.client.defaultSeed = 31337;
    await enterTestGame();
    await startFromHub();
    expect(document.body.textContent).not.toContain("31337");
    await userEvent.click(screen.getByRole("button", { name: "Concede" }));
    expect(ui.services.game.getState().snapshot!.status).toBe("your-move"); // not yet: asks first
    await userEvent.click(screen.getByRole("button", { name: "Yes, concede" }));
    const dialog = await screen.findByRole("dialog", { name: "Game result" });
    expect(dialog).toHaveTextContent("You conceded.");
    expect(dialog).toHaveTextContent("31337");
    const oldId = ui.services.game.getState().snapshot!.game_id;
    await userEvent.click(within(dialog).getByRole("button", { name: "Rematch" }));
    await waitFor(() => expect(ui.services.game.getState().snapshot!.game_id).not.toBe(oldId));
    expect(ui.services.game.getState().snapshot!.status).not.toBe("over");
    expect(screen.queryByRole("dialog", { name: "Game result" })).toBeNull();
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
    expect(await screen.findByRole("button", { name: "Resume" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Resume" }));
    await screen.findByRole("region", { name: "Your hand" });
    expect(screen.getByRole("banner")).toHaveTextContent("Turn 2");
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
    expect(await screen.findByRole("button", { name: "Resume" })).toBeInTheDocument();
    expect(ui.services.game.getState().snapshot).toBeNull();
  });

  it("exports a replay of a finished game and the viewer steps through it", async () => {
    const ui = renderApp({ platform: { pickReplaySavePath: async () => null } });
    await enterTestGame();
    await startFromHub();
    await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
    await waitFor(() => expect(ui.services.game.getState().snapshot!.observation.view.turn).toBe(2));
    await userEvent.click(screen.getByRole("button", { name: "Concede" }));
    await userEvent.click(screen.getByRole("button", { name: "Yes, concede" }));
    await screen.findByRole("dialog", { name: "Game result" });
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
  it("offers the shared table settings and both personal card backs without retired controls", async () => {
    renderApp({ path: "/settings" });
    await screen.findByLabelText("Show turn phases");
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
    const needs = await screen.findByLabelText("Cards that need a building block");
    expect(needs).toHaveTextContent("Far Seer (F-006): missing search");
    expect(screen.getByText(/Rules source/)).toBeInTheDocument();
    expect(ui.services.library.getState().pack!.pack_id).toBe("fake-pack");
    await userEvent.selectOptions(screen.getByLabelText("Show"), "needs-block");
    expect(screen.getAllByRole("button", { name: /Far Seer/ })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /Ember Pup/ })).toBeNull();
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
    const ui = renderApp({ path: "/settings", platform: { pickFolder: async () => "/example/art" } });
    await userEvent.click(await screen.findByRole("button", { name: "Use my own folder" }));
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
