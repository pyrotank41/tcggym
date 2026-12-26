import { formatChoices } from "../lib/formats.ts";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type Choice, type GameSnapshot, type RoomDeck, type RoomGame, type RoomStatus, type RoomTimer } from "@tcggym/engine-client";
import { afterEach, expect, it, vi } from "vitest";
import { ProgramWait } from "./play/ProgramWait.tsx";
import { createServices, ServicesProvider } from "../app/context.tsx";
import type { Updater } from "../stores/updates.ts";
import { testPlatform, enterTestGame, pickFormatAndDeck, renderApp as renderTestApp } from "../test/helpers.tsx";
import { programsFor } from "./play/usePrograms.ts";
import { QUEUE_RETRY_MS } from "./OnlineRoom.tsx";

const eligible = { public_id: "test-player", accepted: true, online: true, blocked: false, invited: false, community_stats: false, one_piece: true };

class RoomClient extends FakeClient {
  position!: GameSnapshot;
  entered = vi.fn();
  setup: RoomStatus = {
    own_deck: FAKE_PACK.decks[0]!.id, generation: 2, joined: [true, true], ready: [false, true], invite: null, started: false,
    programs: [null, { program_name: "random", level: "rookie" }],
    manifest: { protocol: 2, engine: "1", pack: FAKE_PACK.pack_id, pack_version: "1.0.0", catalog: "abc", ruleset: "test", rules_version: "1", format: null },
    clock: { timer: { preset: "off" }, elapsed_ms: 0, spent_ms: [0, 0], grace_ms: [90000, 90000], paused: false, overtime_turn: null },
    time_budget_ms: null,
  };
  async roomStatus() { return this.setup; }
  async configureRoom(_id: number, generation: number, deck: RoomDeck, timer: RoomTimer) {
    expect(generation).toBe(2);
    this.setup = { ...this.setup, own_deck: deck, generation: 3, clock: { ...this.setup.clock, timer }, ready: [false, false] };
    return this.setup;
  }
  async readyRoom(_id: number, generation: number) {
    expect(generation).toBe(3);
    this.setup = { ...this.setup, started: true };
    return this.setup;
  }
  override programMove = vi.fn(super.programMove.bind(this));
  async enterRoom(address: string, pack: string, deck: RoomDeck, code?: string, hasProgramSeat?: boolean, selection?: RoomGame) {
    this.entered(address, pack, deck, code, hasProgramSeat, selection);
    this.setup.own_deck = deck;
    const start = await this.startGame({ pack_id: pack, human_seat: 0, decks: FAKE_PACK.decks.slice(0, 2).map(d => d.id) });
    this.position = { ...start, online: { revision: 0 } };
    return { game_id: start.game_id, code: "ABCDEFGHIJKL", seat: 0,
      ...(selection?.requested_program && { board: { ...FAKE_PACK, bundled: false } }) };
  }
  async roomPosition() { return this.position; }
  override async snapshot() { return this.position; }
  override async choose(id: number, choice: Choice, revision?: number) {
    expect(revision).toBe(0);
    return this.position = { ...await super.choose(id, choice), online: { revision: 1 } };
  }
  override async replayFrame(id: number, step: number, seat: number) {
    expect(seat).toBe(0);
    return { replay_id: id, step, total_steps: 2, observation: this.position.observation, log: [],
      ...(step === 2 && { post_game_reveal: this.position.post_game_reveal }) };
  }
}

afterEach(() => { vi.unstubAllEnvs(); });

type App = ReturnType<typeof renderTestApp>;

// These tests start with the available directory fixtures already saved on Play.
function renderApp(opts: Parameters<typeof renderTestApp>[0] = {}): App {
  const directory = opts.platform?.appsDirectory;
  return renderTestApp({ ...opts, platform: {
    ...(directory && { playShortcuts: async () => (await directory()).map(app => app.id) }),
    ...opts.platform,
  } });
}
/** Play tab -> Play a friend -> Online room (signed in): format, then deck, then the room panel. */
async function openRoom(app: App, deck = "Ash", format?: RegExp, hosted = false) {
  if (hosted) vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  else act(() => app.services.settings.getState().set({ advanced: true }));
  if (!screen.queryByRole("region", { name: "Ways to play" })) await enterTestGame();
  app.services.account.setState({ status: eligible });
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "friend-online" } as never }));
  if (format) {
    const more = screen.queryByRole("button", { name: "More formats" });
    if (more) await userEvent.click(more);
  }
  await pickFormatAndDeck(deck, format);
}

it("disables rooms up front and blocks direct links without a declaration", async () => {
  const client = Object.assign(new RoomClient(), { registeredPrograms: vi.fn(async () => []) });
  const app = renderApp({ client });
  await enterTestGame();
  act(() => {
    app.services.settings.getState().set({ advanced: true });
    app.services.account.setState({ status: eligible });
    app.services.library.getState().select({ ...FAKE_PACK, online_rooms: false });
  });
  await userEvent.click(screen.getByRole("button", { name: /^Play a friend/ }));
  const note = "This game doesn't support online rooms yet. You can play it on this computer.";
  expect(screen.getByRole("button", { name: /^Online room/ })).toBeDisabled();
  expect(screen.getByText(note)).toBeVisible();
  expect(screen.getByRole("button", { name: /^On this computer/ })).toBeEnabled();
  await userEvent.click(screen.getByText("Cancel"));
  for (const mode of ["friend-online", "app"] as const) {
    await act(() => app.router.navigate({ to: "/play/$mode", params: { mode } }));
    expect(screen.getByText(note)).toBeVisible();
    expect(screen.queryByLabelText("Join code")).toBeNull();
    expect(screen.queryByRole("button", { name: "Create room" })).toBeNull();
  }
  expect(client.entered).not.toHaveBeenCalled();
  expect(client.registeredPrograms).not.toHaveBeenCalled();
});

it("allows a folder game with a declared room capability to create and join", async () => {
  const client = new RoomClient();
  const app = renderApp({ client });
  await enterTestGame();
  act(() => {
    app.services.settings.getState().set({ advanced: true });
    app.services.library.getState().select({ ...FAKE_PACK, bundled: false, online_rooms: true });
  });
  await openRoom(app);
  expect(screen.getByLabelText("Join code")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  expect(client.entered).toHaveBeenCalledOnce();
});

it("gates test rooms, waits for the other seat and watches a personal replay", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "0");
  const client = new RoomClient();
  const app = renderApp({ client });
  const { services } = app;
  await openRoom(app);
  await userEvent.type(screen.getByLabelText("Join code"), "abcdefghijkl");
  await userEvent.click(screen.getByRole("button", { name: "Join room" }));
  await screen.findByText(/Catalog abc/);
  expect(screen.getByText(/random · rookie/)).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Your hand" })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Change settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Clock"), "championship");
  await userEvent.click(screen.getByRole("button", { name: "Apply and clear ready" }));
  await screen.findByText("Clock · 30 min + 5 min extra");
  await userEvent.click(screen.getByRole("button", { name: "Ready" }));
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  expect(client.entered).toHaveBeenCalledWith("127.0.0.1:8787", FAKE_PACK.pack_id, FAKE_PACK.decks[0]!.id, "ABCDEFGHIJKL", false, undefined);
  expect(services.game.getState().clock).toBeNull();
  const board = services.game.getState().snapshot?.observation;
  client.position = { ...client.position, online: { revision: 0, clock: client.setup.clock,
    messages: [{ seat: 1, after: 0, revision: 0, timestamp_ms: 5, turn: 1, message: { id: 1, text: "Welcome!" } }] } };
  await act(async () => services.game.getState().pollRoom());
  await act(async () => services.game.getState().pollRoom());
  expect(screen.getAllByText("Welcome!")).toHaveLength(1);
  expect(services.game.getState().snapshot?.observation).toBe(board);
  expect(screen.queryByRole("button", { name: "Save game" })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
  await waitFor(() => expect(services.game.getState().snapshot?.status).toBe("waiting-for-opponent"));
  expect(client.programMove).not.toHaveBeenCalled();
  client.position = { ...client.position, online: { revision: 2 }, status: "over",
    outcome: { winner: 0, reason: { kind: "conceded" }, turn: 1, decks: [] } };
  await act(async () => services.game.getState().pollRoom());
  expect(screen.getByRole("dialog", { name: "You win" })).toHaveTextContent("Your opponent conceded");
  expect(app.router.state.location.pathname).toBe("/game");
  expect(screen.queryByText(/Seed for this game/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Rematch" })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Watch replay" }));
  await screen.findByRole("button", { name: "Next move" });
  expect(screen.queryByLabelText("Seen from")).toBeNull();
  expect(screen.queryByRole("button", { name: "Review final cards" })).toBeNull();
  await services.replay.getState().setSeat(1);
  expect(services.replay.getState().seat).toBe(0);
});

it.each([true, false])("shows the room reveal only at the result and final replay step (enabled %s)", async (enabled) => {
  const client = new RoomClient();
  client.setup.programs = [null, null];
  client.setup.generation = 3;
  client.setup.post_game_reveal = enabled;
  const app = renderApp({ client });
  const { services } = app;
  await openRoom(app);
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  const button = () => screen.queryByRole("button", { name: "Opponent’s cards" });
  expect(button()).toBeNull();
  const card = FAKE_PACK.cards[0]!.id;
  client.position = { ...client.position, online: { revision: 2, programs: client.setup.programs }, status: "over",
    outcome: { winner: 0, reason: { kind: "conceded" }, turn: 1, decks: [] },
    ...(enabled && { post_game_reveal: { hand: [card], life: [], deck: [card, card] } }) };
  await act(async () => services.game.getState().pollRoom());
  await screen.findByRole("dialog", { name: "You win" });
  await userEvent.keyboard("{Escape}");
  await userEvent.click(screen.getByRole("button", { name: "Match menu" }));
  expect(!!button()).toBe(enabled);
  await userEvent.click(screen.getByRole("button", { name: "Show result" }));
  await userEvent.click(screen.getByRole("button", { name: "Watch replay" }));
  const end = await screen.findByRole("button", { name: "Go to the end" });
  expect(button()).toBeNull();
  await userEvent.click(end);
  await waitFor(() => expect(services.replay.getState().frame?.step).toBe(2));
  expect(!!button()).toBe(enabled);
  expect(screen.queryByLabelText("Seen from")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Previous move" }));
  await waitFor(() => expect(services.replay.getState().frame?.step).toBe(1));
  expect(button()).toBeNull();
});

it("returns from a conceded game’s replay to Rematch and uses the finished seat for the next Ready step", async () => {
  const next = { game_id: 82, code: "ABCDEFGHIJKL", seat: 0 };
  const rematchRoom = vi.fn(async (_id: number) => next);
  const client = Object.assign(new RoomClient(), { rematchRoom });
  client.setup = { ...client.setup, generation: 3, programs: [null, null] };
  const app = renderApp({ client });
  await openRoom(app);
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  const close = vi.spyOn(client, "closeGame");
  const finished = client.position.game_id;
  client.position = { ...client.position, status: "over", online: { revision: 2, programs: [null, null] },
    outcome: { winner: 1, conceded_by: 0, reason: { kind: "conceded" }, turn: 1, decks: [] } };
  await act(async () => app.services.game.getState().pollRoom());
  const result = async () => within(await screen.findByRole("dialog", { name: "You lose" }));
  const popup = await result();
  expect(popup.getByText("You conceded")).toBeVisible();
  expect(popup.getByRole("button", { name: "Rematch" })).toBeEnabled();
  expect(popup.getByRole("button", { name: "Back to Play" })).toHaveTextContent("Leaves the room");
  await userEvent.click(popup.getByRole("button", { name: "Watch replay" }));
  const replay = await screen.findByRole("region", { name: "Replay controls" });
  await userEvent.click(within(replay).getByRole("button", { name: "Close" }));
  const returned = await result();
  expect(close).not.toHaveBeenCalled();
  expect(rematchRoom).not.toHaveBeenCalled();
  act(() => app.services.room.setState({ connecting: true }));
  expect(returned.queryByRole("button", { name: "Rematch" })).toBeNull();
  act(() => app.services.room.setState({ connecting: false }));
  client.setup = { ...client.setup, started: false, ready: [false, false] };
  rematchRoom.mockRejectedValueOnce(new Error("Room closed."));
  await userEvent.click(returned.getByRole("button", { name: "Rematch" }));
  expect(await returned.findByRole("alert")).toHaveTextContent("Room closed.");
  expect(returned.getByRole("button", { name: "Watch replay" })).toBeEnabled();
  await userEvent.click(returned.getByRole("button", { name: "Rematch" }));
  expect(await screen.findByRole("button", { name: "Ready" })).toBeEnabled();
  expect(rematchRoom.mock.calls).toEqual([[finished], [finished]]);
  expect(app.services.room.getState().lobby?.admission).toEqual(next);
  expect(screen.queryByRole("dialog", { name: "You lose" })).toBeNull();
});

it("keeps the result and final board after a room closes, until the player leaves", async () => {
  const client = new RoomClient();
  const app = renderApp({ client });
  const { services, router } = app;
  await openRoom(app);
  client.setup = { ...client.setup, generation: 3, programs: [null, null] };
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  client.position = { ...client.position, status: "over",
    outcome: { winner: 1, reason: { kind: "timeout", cutoff: "Overtime", comparison: "Life" }, turn: 3, decks: [] } };
  await act(async () => services.game.getState().pollRoom());
  const read = vi.spyOn(client, "snapshot").mockRejectedValue(new Error("Room closed."));
  await act(async () => { await services.game.getState().pollRoom(); await services.game.getState().reconnect(); });
  expect(read).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog", { name: "You lose" })).toHaveTextContent("Time ran out");
  expect(screen.queryByText(/Play .* again/)).toBeNull();
  vi.spyOn(client, "replayFrame").mockRejectedValue(new Error("Room closed."));
  await userEvent.click(screen.getByRole("button", { name: "Watch replay" }));
  await screen.findByRole("region", { name: "Replay controls" });
  expect(screen.queryByLabelText("Seen from")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Go to the end" }));
  expect(services.replay.getState().frame?.observation).toBe(client.position.observation);
  await userEvent.click(screen.getByRole("button", { name: "Close" }));
  await screen.findByRole("dialog", { name: "You lose" });
  await userEvent.keyboard("{Escape}");
  expect(router.state.location.pathname).toBe("/game");
  expect(services.game.getState().snapshot).toBe(client.position);
  expect(screen.getByRole("region", { name: "Your hand" })).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Match menu" }));
  await userEvent.click(screen.getByRole("button", { name: "Back to Play" }));
  await screen.findByRole("region", { name: "Ways to play" });
});

it("submits only the selected saved deck's public card IDs and counts", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "0");
  const client = new RoomClient();
  const app = renderApp({ client });
  const { services } = app;
  const cards: [string, number][] = [["F-001", 3], ["F-002", 3], ["F-003", 3], ["F-005", 3]];
  act(() => {
    services.profile.getState().putDeck(FAKE_PACK.game, { id: "local-test", name: "My test list", cards });
  });
  await openRoom(app, "My test list");
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByText("Your deck · My test list");
  expect(client.entered).toHaveBeenCalledWith("127.0.0.1:8787", FAKE_PACK.pack_id, { cards }, undefined, false, { version: FAKE_PACK.pack_version, format: undefined });
});

it("keeps online friend rooms limited to creating and joining by code", async () => {
  const client = Object.assign(new RoomClient(), { registeredPrograms: async () => [listing.program] });
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await openRoom(app);
  expect(screen.getByRole("button", { name: "Create room" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "Join room" })).toBeDisabled();
  expect(screen.getByLabelText("Join code")).toBeVisible();
  expect(screen.queryByText("Who are you playing?")).toBeNull();
  expect(screen.queryByText(listing.name)).toBeNull();
  expect(screen.queryByText("A friend")).toBeNull();
  expect(screen.queryByText("Create room for a program")).toBeNull();
  client.setup.programs = [null, null];
  client.setup.generation = 3;
  const ready = vi.spyOn(client, "readyRoom");
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await waitFor(() => expect(ready).toHaveBeenCalledTimes(1));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText(/shared with|and ready/i)).toBeNull();
  expect(client.entered.mock.calls[0]!.slice(4)).toEqual([false, { version: FAKE_PACK.pack_version, format: undefined }]);
  expect(screen.queryByRole("button", { name: "Ready" })).toBeNull();
  expect(ready).toHaveBeenCalledWith(client.position.game_id, 3);
});

it("copies the invite and waits for a second seat before confirming, even with a manual-ready peer", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], ready: [false, false], programs: [null, null], invite: "ABCDEFGHIJKL" };
  const format = { id: "event-2021-04-01", name: "Test event", beta: true, version: "1", effective_on: "2021-04-01", banned: [] };
  client.loadPack = async () => ({ ...FAKE_PACK, formats: [format] });
  client.setup.manifest.format = format.id;
  const ready = vi.spyOn(client, "readyRoom").mockImplementation(async () =>
    client.setup = { ...client.setup, ready: [true, false] });
  const configure = vi.spyOn(client, "configureRoom");
  await openRoom(renderApp({ client }), "Ash", /Test event/);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByText("Waiting for your friend…");
  expect(screen.getByRole("navigation", { name: "Steps" })).toHaveTextContent("In a room");
  expect(screen.queryByText("Pick an opponent")).toBeNull();
  expect(screen.getByText("0 – 0")).toBeVisible();
  expect(screen.getByText("Waiting…")).toBeVisible();
  expect(screen.getByText("Your games will appear here.")).toBeVisible();
  for (const name of ["Offer rematch", "Watch replay", "Watch together"]) {
    const action = screen.getByRole("button", { name });
    expect(action).toBeDisabled();
    expect(action).toHaveAttribute("title", "Available after your first game");
  }
  expect(screen.getByRole("button", { name: "Change clock" })).toBeEnabled();
  expect(screen.getByText("Details").closest("details")).not.toHaveAttribute("open");
  expect(screen.getByText(/Test event \(beta\) · Clock off/)).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Copy" }));
  expect(await navigator.clipboard.readText()).toBe("ABCDEFGHIJKL");
  expect(ready).not.toHaveBeenCalled();
  client.setup = { ...client.setup, joined: [true, true], invite: null };
  await waitFor(() => expect(ready).toHaveBeenCalledWith(client.position.game_id, 2), { timeout: 2500 });
  expect(screen.getByText("Both in room")).toBeVisible();
  expect(screen.getByText("ABCD EFGH IJKL")).toBeVisible();
  expect(screen.getByText("Friend")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Copy" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Change clock" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Change deck" }));
  expect(screen.queryByLabelText("Clock")).toBeNull();
  await screen.findByText("Not ready");
  expect(configure).toHaveBeenCalledWith(client.position.game_id, 2, client.setup.own_deck, { preset: "off" });
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("button", { name: "Ready" })).toBeEnabled();
  expect(client.setup.ready).toEqual([false, false]);
  expect(ready).toHaveBeenCalledTimes(1);
});

it("lets the creator change the clock while waiting and returns to setup on Leave room", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], ready: [false, false], programs: [null, null], invite: "ROOMCODE0001" };
  const configure = vi.spyOn(client, "configureRoom");
  const close = vi.spyOn(client, "closeGame");
  await openRoom(renderApp({ client }));
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await userEvent.click(await screen.findByRole("button", { name: "Change clock" }));
  await userEvent.selectOptions(screen.getByLabelText("Clock"), "championship");
  const deck = FAKE_PACK.decks[1]!;
  await userEvent.selectOptions(screen.getByLabelText("Your deck"), deck.id);
  await userEvent.click(screen.getByRole("button", { name: "Apply settings" }));
  expect(configure).toHaveBeenCalledWith(client.position.game_id, 2, deck.id, { preset: "championship" });
  expect(await screen.findByText(/Open · 30 min/)).toBeVisible();
  expect(screen.getByText(deck.name)).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Leave room" }));
  expect(close).toHaveBeenCalledWith(client.position.game_id);
  expect(screen.getByRole("navigation", { name: "Steps" })).toHaveTextContent("Pick an opponent");
  expect(screen.getByText("Create room")).toBeVisible();
});

it("drops an unsubmitted clock edit if the friend joins, keeping the room clock on deck changes", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], ready: [false, false], programs: [null, null], invite: "ROOMCODE0001" };
  const configure = vi.spyOn(client, "configureRoom");
  await openRoom(renderApp({ client }));
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await userEvent.click(await screen.findByRole("button", { name: "Change deck" }));
  await userEvent.selectOptions(screen.getByLabelText("Clock"), "custom");
  client.setup = { ...client.setup, joined: [true, true], invite: null, clock: { ...client.setup.clock, timer: { preset: "store" } } };
  await screen.findByText("Both in room", {}, { timeout: 2500 });
  expect(screen.queryByLabelText("Clock")).toBeNull();
  expect(screen.queryByLabelText("Minutes")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Apply settings" }));
  expect(configure).toHaveBeenCalledWith(client.position.game_id, 2, client.setup.own_deck, { preset: "store" });
});

it("uses the invitation the guest entered and only a name shared by the opposite seat", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, true], ready: [true, true], started: true, programs: [null, null],
    messages: [1, 0].map(seat => ({ seat, revision: 0, after: 0, turn: 0, timestamp_ms: 0,
      message: { id: 1, text: "Hi", name: seat === 0 ? "River" : "Me" } })) };
  const enter = client.enterRoom.bind(client);
  vi.spyOn(client, "enterRoom").mockImplementation(async (...args) => ({ ...await enter(...args), seat: 1, code: "private-match-id" }));
  vi.spyOn(client, "roomPosition").mockImplementation(async () => new Promise(() => {}));
  await openRoom(renderApp({ client }));
  await userEvent.click(screen.getByLabelText("Join code"));
  await userEvent.paste("room code 0002");
  await userEvent.click(screen.getByRole("button", { name: "Join room" }));
  await screen.findByText("Starting match…");
  expect(screen.getByText("ROOM CODE 0002")).toBeVisible();
  expect(screen.queryByText(/private-match-id/)).toBeNull();
  expect(screen.getByText("River")).toBeVisible();
  expect(screen.queryByText("Me")).toBeNull();
  expect(screen.queryByRole("button", { name: "Copy" })).toBeNull();
  expect(screen.getByRole("button", { name: "Change deck" })).toBeDisabled();
});

it("cancels automatic readiness when the host opens settings before a friend joins", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], ready: [false, false], programs: [null, null] };
  const ready = vi.spyOn(client, "readyRoom");
  await openRoom(renderApp({ client }));
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await userEvent.click(await screen.findByRole("button", { name: "Change deck" }));
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  client.setup = { ...client.setup, generation: 3, joined: [true, true], ready: [false, true] };
  await screen.findByText(/Opponent ready/, {}, { timeout: 2500 });
  expect(ready).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Ready" }));
  expect(ready).toHaveBeenCalledTimes(1);
});

it("confirms the joining seat once using the room generation and no program choice", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, generation: 3, programs: [null, null], ready: [true, false] };
  const enter = client.enterRoom.bind(client);
  vi.spyOn(client, "enterRoom").mockImplementation(async (...args) => ({ ...await enter(...args), seat: 1 }));
  const ready = vi.spyOn(client, "readyRoom");
  await openRoom(renderApp({ client }));
  await userEvent.type(screen.getByLabelText("Join code"), "abcdefghijkl");
  await userEvent.click(screen.getByRole("button", { name: "Join room" }));
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  expect(ready.mock.calls).toEqual([[client.position.game_id, 3]]);
});

it("reserves a program seat by code from the advanced app page", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "0");
  const client = Object.assign(new RoomClient(), { connectProgram: vi.fn() });
  const app = renderApp({ client });
  await enterTestGame();
  act(() => {
    app.services.account.setState({ status: eligible });
    app.services.settings.getState().set({ advanced: true });
  });
  await userEvent.click(await screen.findByRole("button", { name: /^Play a program/ }));
  await pickFormatAndDeck();
  expect(screen.queryByLabelText("Join code")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Create room for a program" }));
  await screen.findByText(/Catalog abc/);
  expect(client.entered).toHaveBeenCalledWith("127.0.0.1:8787", FAKE_PACK.pack_id, FAKE_PACK.decks[0]!.id, undefined, true, { version: FAKE_PACK.pack_version, format: undefined });
});

const listing = {
  id: "partner", name: "Sparring Partner", program: "program-9", maker: "Example", games: [FAKE_PACK.game],
  description: "An online opponent.", action: { label: "Join the waitlist", link: "https://example.com/join" },
};

async function openApp(app: App, format?: RegExp, name = /^Sparring Partner/, player = eligible.public_id) {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  await enterTestGame();
  act(() => app.services.account.setState({ status: { ...eligible, public_id: player } }));
  const shortcut = await screen.findByRole("button", { name });
  await waitFor(() => expect(shortcut).toBeEnabled());
  await userEvent.click(shortcut);
  await screen.findByRole("region", { name: "Pick a format" });
  await pickFormatAndDeck("Ash", format);
}

it.each([undefined, "https://example.com.invalid/", "http://example.com/", "https://play.example.com/"])(
  "links the maker on the opponent step only for an approved homepage (%s)", async homepage => {
    const openProgramLink = vi.fn(async () => {});
    const client = Object.assign(new RoomClient(), { registeredPrograms: async () => [listing.program] });
    const app = renderApp({ client, platform: { openProgramLink,
      appsDirectory: async () => [{ ...listing, link_domains: ["example.com"], homepage }] } });
    await openApp(app);
    await screen.findByRole("button", { name: "Start" });
    expect(screen.getByText("by Example")).toBeVisible();
    const maker = screen.queryByRole("link", { name: "by Example" });
    expect(openProgramLink).not.toHaveBeenCalled();
    if (homepage === "https://play.example.com/") {
      await userEvent.click(maker!);
      expect(openProgramLink).toHaveBeenCalledWith(listing.program, homepage);
    } else expect(maker).toBeNull();
    expect(client.entered).not.toHaveBeenCalled();
  });

it("asks before inviting, cancels without saving and remembers only the current terms for this program", async () => {
  const entry = { ...listing, link_domains: ["example.com"], terms_url: "https://play.example.com/terms/" };
  const client = Object.assign(new RoomClient(), { registeredPrograms: async () => [entry.program] });
  const openProgramLink = vi.fn(async () => {});
  const start = async () => {
    const app = renderApp({ client, platform: { appsDirectory: async () => [entry], openProgramLink } });
    await openApp(app);
    await userEvent.click(await screen.findByRole("button", { name: "Start" }));
    return app;
  };
  const app = await start();
  const popup = () => screen.getByRole("dialog", { name: "Play Sparring Partner" });
  expect(popup()).toHaveTextContent("Sparring Partner is an app made by Example. To play it, you agree to Example's terms. During the game, TCGgym never shares anything an opponent isn't allowed to see. The complete game is shared with Sparring Partner only when it ends.");
  expect(popup()).not.toHaveTextContent(/seed|decks|hidden cards|chat/i);
  await userEvent.click(within(popup()).getByRole("link", { name: "Read the terms" }));
  expect(openProgramLink).toHaveBeenCalledWith(entry.program, entry.terms_url);
  for (const dismiss of ["Not now", "Close", "Escape"]) {
    if (dismiss === "Escape") await userEvent.keyboard("{Escape}");
    else await userEvent.click(within(popup()).getByRole("button", { name: dismiss }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(client.entered).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Start" }));
    expect(popup()).toBeVisible();
  }
  expect(client.entered).not.toHaveBeenCalled();
  await userEvent.click(within(popup()).getByRole("button", { name: "Agree and play" }));
  expect(client.entered).toHaveBeenCalledOnce();
  app.unmount();
  const next = await start();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(client.entered).toHaveBeenCalledTimes(2);
  next.unmount();
  entry.program = "another";
  const another = await start();
  expect(popup()).toBeVisible();
  another.unmount();
  entry.program = listing.program;
  entry.terms_url = "https://example.com/new-terms/";
  await start();
  expect(popup()).toBeVisible();
  expect(client.entered).toHaveBeenCalledTimes(2);
});

it("remembers agreement without a URL separately for each player", async () => {
  const client = Object.assign(new RoomClient(), { registeredPrograms: async () => [listing.program] });
  const start = async (player: string) => {
    const app = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
    await openApp(app, undefined, undefined, player);
    await userEvent.click(await screen.findByRole("button", { name: "Start" }));
    return app;
  };
  const first = await start("first");
  await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
  first.unmount();
  const next = await start("first");
  expect(client.entered).toHaveBeenCalledTimes(2);
  next.unmount();
  await start("second");
  expect(screen.getByRole("dialog", { name: "Play Sparring Partner" })).toBeVisible();
  expect(client.entered).toHaveBeenCalledTimes(2);
});

it.each([undefined, "https://example.com.invalid/", "https://otherexample.com/", "http://example.com/"])(
  "still asks without offering an unapproved terms link (%s)", async terms_url => {
    const client = Object.assign(new RoomClient(), { registeredPrograms: async () => [listing.program] });
    const app = renderApp({ client, platform: { openProgramLink: vi.fn(),
      appsDirectory: async () => [{ ...listing, link_domains: ["example.com"], terms_url }] } });
    await openApp(app);
    await userEvent.click(await screen.findByRole("button", { name: "Start" }));
    expect(screen.getByRole("dialog", { name: "Play Sparring Partner" })).toBeVisible();
    expect(screen.queryByText("Read the terms")).toBeNull();
    expect(client.entered).not.toHaveBeenCalled();
  });

it("matches only verified programs for this game and keeps unlisted IDs in Advanced", () => {
  expect(programsFor(["other"], [listing], FAKE_PACK.game, false)).toEqual([]);
  expect(programsFor(["other"], [listing], FAKE_PACK.game, true)).toEqual([{ id: "other", name: "other" }]);
  expect(programsFor([listing.program], [listing], "another-game", true)).toEqual([]);
  expect(programsFor([listing.program], [{ ...listing, games: ["any"] }], "another-game", false))
    .toEqual([{ id: listing.program, name: listing.name, maker: listing.maker, action: listing.action }]);
});

it("keeps program replies separate from the app and checks the link domain", async () => {
  const openLink = vi.fn(async () => {});
  const openProgramLink = vi.fn(async () => {});
  const program = { ...listing, id: listing.program, link_domains: ["example.com"] };
  const services = createServices(new FakeClient(), testPlatform({ openLink, openProgramLink }));
  const retry = vi.fn();
  const view = (reply: RoomStatus["invite_status"]) =>
    <ServicesProvider services={services}>
      <ProgramWait program={program} reply={reply} busy={false} cancel={() => {}} retry={retry} />
    </ServicesProvider>;
  const ui = render(view({ state: "queued", position: 2, message: "Waiting for a table." }));
  expect(ui.container.querySelector(".play-status-spinner")).not.toBeNull();
  expect(screen.getByText("#2")).toBeVisible();
  expect(screen.getByText("1 player ahead of you")).toBeVisible();
  ui.rerender(view({ state: "queued", position: 1 }));
  expect(screen.getByText("You’re next")).toBeVisible();
  expect(screen.queryByText("#2")).toBeNull();
  ui.rerender(view({ state: "queued", message: "You are on the list." }));
  expect(screen.getByText("Waiting for a position update")).toBeVisible();
  expect(screen.queryByText("#1")).toBeNull();
  expect(screen.getByText("You are on the list.")).toBeVisible();
  ui.rerender(view({ state: "declined", reason: "at_capacity", message: "No more tables." }));
  expect(screen.getByText("No more tables.")).toBeVisible();
  expect(screen.queryByText("Try again")).toBeNull();
  ui.rerender(view({ state: "declined", reason: "unavailable" }));
  expect(ui.container.querySelector(".play-status-unavailable")).not.toBeNull();
  expect(ui.container.querySelector(".play-status-spinner")).toBeNull();
  expect(screen.getByText("Sparring Partner isn't available right now. Try again later.")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(retry).toHaveBeenCalledOnce();
  ui.rerender(view({ state: "declined", reason: "daily_limit", message: "No plays left." }));
  expect(screen.getByText("No plays left.")).toBeVisible();
  ui.rerender(view({ state: "declined", reason: "not_invited", message: "You need an invitation." }));
  const invitation = screen.getByRole("button", { name: "Join the waitlist" });
  expect(invitation.nextElementSibling).toBe(screen.getByRole("button", { name: "Close" }));
  fireEvent.click(invitation);
  expect(openProgramLink).toHaveBeenCalledWith("program-9", listing.action.link);
  expect(openLink).not.toHaveBeenCalled();
  const custom = (url: string) => view({ state: "declined", reason: "not_invited",
    message: "<b>Access is limited.</b>", action: { label: "More details", url } });
  for (const url of ["https://otherexample.com/", "https://example.com.invalid/", "http://example.com/"]) {
    ui.rerender(custom(url));
    expect(screen.getByText("From Sparring Partner")).toBeVisible();
    expect(screen.getByText("<b>Access is limited.</b>")).toBeVisible();
    expect(screen.queryByText("More details")).toBeNull();
    expect(screen.queryByText("Join the waitlist")).toBeNull();
  }
  ui.rerender(custom("https://join.example.com/plans/"));
  fireEvent.click(screen.getByRole("button", { name: "More details" }));
  expect(openProgramLink).toHaveBeenCalledWith("program-9", "https://join.example.com/plans/");
  ui.rerender(view({ state: "declined", reason: "unsupported", message: "Choose a different format.",
    action: { label: "More details", url: "https://example.com/" } }));
  expect(screen.getByText("Choose a different format.")).toBeVisible();
  expect(screen.getAllByRole("button")).toEqual([screen.getByRole("button", { name: "Close" })]);
  expect(screen.queryByRole("alert")).toBeNull();
});

it("checks the minimum version at both entry points and updates through the safe lobby", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const client = Object.assign(new RoomClient(), { registeredPrograms: async () => [listing.program] });
  const updater = { appVersion: async () => "0.3.4", confirm: async () => {}, check: vi.fn<Updater["check"]>(async () => null),
    download: vi.fn(async () => {}), apply: vi.fn(async () => false), restart: vi.fn(async () => {}) };
  const app = renderApp({ client, platform: { updater, appsDirectory: async () => [{ ...listing, min_app_version: "0.3.10" }] } });
  await enterTestGame();
  act(() => app.services.account.setState({ status: eligible }));
  await userEvent.click(await screen.findByRole("button", { name: /^Sparring Partner/ }));
  const dialog = await screen.findByRole("dialog", { name: "Update TCGgym to play Sparring Partner" });
  expect(dialog).toHaveTextContent("Sparring Partner needs TCGgym 0.3.10 or newer. You have 0.3.4.");
  await userEvent.click(within(dialog).getByRole("button", { name: "Update" }));
  expect(await screen.findByText("No newer release is available yet.")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Not now" }));
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "app" }, search: { program: listing.program } }));
  await screen.findByRole("region", { name: "Pick a format" });
  await pickFormatAndDeck();
  await userEvent.click(await screen.findByRole("button", { name: "Start" }));
  expect(client.entered).not.toHaveBeenCalled();
  updater.check.mockResolvedValue({ version: "0.3.10", currentVersion: "0.3.4", notes: null, date: null });
  await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Update" }));
  await waitFor(() => expect(updater.restart).toHaveBeenCalledOnce());
  expect(updater.download).toHaveBeenCalledOnce();
  expect(updater.apply).toHaveBeenCalledWith(true);
});

it.each([undefined, "card_list"] as const)("offers the matching update on a program decline (%s)", async component => {
  const client = Object.assign(new RoomClient(), {
    registeredPrograms: async () => [listing.program], closeGame: vi.fn(async () => {}),
  });
  if (component) client.loadPack = async () => ({ ...FAKE_PACK, pack_id: "onepiece-ruleset" });
  client.setup = { ...client.setup, joined: [true, false], invite_status: {
    state: "declined", reason: "update_required", component, message: "Please update before playing.",
  } };
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await openApp(app);
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
  const dialog = await screen.findByRole("dialog", { name: "Update" });
  expect(client.closeGame).toHaveBeenCalledOnce();
  expect(within(dialog).getByText("From Sparring Partner")).toBeVisible();
  expect(within(dialog).getByText("Please update before playing.")).toBeVisible();
  const checkGames = vi.fn(async () => "New card list 1.1.0");
  app.services.platform.updater = { checkGames } as unknown as Updater;
  await userEvent.click(within(dialog).getByRole("button", { name: component ? "Update card list" : "Update" }));
  if (component) expect(checkGames).toHaveBeenCalledOnce();
  else expect(await screen.findByText("No newer release is available yet.")).toBeVisible();
});

it("keeps the named opponent in its panel and allows retry after an unanswered invitation", async () => {
  const openLink = vi.fn(async () => {});
  const client = Object.assign(new RoomClient(), {
    registeredPrograms: async () => [listing.program, "unlisted"], closeGame: vi.fn(async () => {}),
  });
  client.setup = { ...client.setup, joined: [true, false], ready: [false, false], programs: [null, null] };
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing], openLink } });
  await openApp(app);
  expect(screen.queryByText("unlisted")).toBeNull();
  await screen.findByRole("button", { name: "Start" });
  vi.useFakeTimers();
  try {
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByRole("button", { name: "Agree and play" }));
    await act(() => vi.advanceTimersByTimeAsync(1));
    await act(() => vi.advanceTimersByTimeAsync(29_000));
    expect(screen.queryByText(/invite-only/)).toBeNull();
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    expect(screen.getByText("Sparring Partner isn't available right now. Try again later.")).toBeVisible();
    expect(openLink).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await act(() => vi.advanceTimersByTimeAsync(1));
    expect(client.entered).toHaveBeenCalledTimes(2);
    expect(screen.getByText("Waiting for Sparring Partner…")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(client.closeGame).toHaveBeenCalledWith(client.position.game_id);
    expect(screen.queryByText(/invite-only/)).toBeNull();
  } finally { vi.useRealTimers(); }
});

it.each([
  ["standard-2026-11-27", "Standard", false],
  ["extra-2026-11-27", "Extra Regulation", false],
  ["event-2026-11-27", "Test event", true],
] as const)("uses the selected referee's program registry for %s", async (id, name, beta) => {
  const registeredPrograms = vi.fn(async (channel?: boolean) => channel === beta ? [listing.program] : []);
  const onlinePrograms = vi.fn(async () => beta ? [] : [listing.program]);
  const client = Object.assign(new RoomClient(), { registeredPrograms, onlinePrograms });
  client.loadPack = async () => ({ ...FAKE_PACK,
    formats: [{ id, name, beta, version: "1", effective_on: "2026-11-27", banned: [] }],
  });
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await openApp(app, new RegExp("^" + name));
  await screen.findByRole("button", { name: "Start" });
  expect(registeredPrograms).toHaveBeenLastCalledWith(beta);
  expect(await screen.findByText(beta ? "Offline right now" : "Online")).toBeVisible();
  expect(onlinePrograms).toHaveBeenCalledWith(beta);
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
  await waitFor(() => expect(client.entered.mock.calls[0]?.[5]).toMatchObject({ format: id, requested_program: listing.program }));
});

it("shows one entry across referees and no active choice on an unregistered channel", async () => {
  const client = Object.assign(new RoomClient(), { registeredPrograms: async (beta?: boolean) => beta ? [] : [listing.program] });
  client.loadPack = async () => ({ ...FAKE_PACK, formats: [
    { id: "event-2026-11-27", name: "Test event", beta: true, version: "1", effective_on: "2026-11-27", banned: [] },
  ] });
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await openApp(app, /^Test event/);
  expect(await screen.findByText("Sparring Partner isn't available right now. Try again later.")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
  expect(programsFor([listing.program, listing.program], [listing], FAKE_PACK.game, false)).toHaveLength(1);
});

it("keeps the chosen app through breadcrumb changes even with other programs installed", async () => {
  const other = { ...listing, id: "second", program: "program-2", name: "Second opponent", maker: "Another maker" };
  const client = Object.assign(new RoomClient(), { registeredPrograms: async () => [listing.program, other.program] });
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing, other] } });
  await openApp(app, undefined, /^Second opponent/);
  const trail = within(screen.getByRole("navigation", { name: "Steps" }));
  await userEvent.click(trail.getByRole("button", { name: "Open" }));
  await pickFormatAndDeck();
  expect(screen.getByRole("heading", { name: other.name })).toBeVisible();
  expect(screen.queryByText(listing.name)).toBeNull();
  expect(screen.getByText("by Another maker")).toBeVisible();
  await userEvent.click(await screen.findByRole("button", { name: "Start" }));
  await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
  expect(client.entered.mock.calls[0]?.[5]).toMatchObject({ requested_program: other.program });
});

it("cancels a pending create and withdraws a late admission without readying", async () => {
  const client = Object.assign(new RoomClient(), {
    registeredPrograms: async () => [listing.program], closeGame: vi.fn(async () => {}),
  });
  const create = client.enterRoom.bind(client);
  let resume!: () => void;
  const hold = new Promise<void>(resolve => { resume = resolve; });
  vi.spyOn(client, "enterRoom").mockImplementation(async (...args) => { await hold; return create(...args); });
  const ready = vi.spyOn(client, "readyRoom");
  await openApp(renderApp({ client, platform: { appsDirectory: async () => [listing] } }));
  await userEvent.click(await screen.findByText("Start"));
  await userEvent.click(screen.getByText("Agree and play"));
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  resume();
  await waitFor(() => expect(client.closeGame).toHaveBeenCalledOnce());
  expect(screen.getByText("Start")).toBeEnabled();
  expect(ready).not.toHaveBeenCalled();
});

it("shows create and join failures in the panel and closes a failed invitation", async () => {
  const client = Object.assign(new RoomClient(), {
    registeredPrograms: async () => [listing.program], closeGame: vi.fn(async () => {}),
    onlinePrograms: async () => { throw new Error("Old referee"); },
  });
  vi.spyOn(client, "enterRoom").mockRejectedValueOnce(new Error("Cannot create room."));
  client.setup = { ...client.setup, program_id: listing.program, generation: 3 };
  vi.spyOn(client, "readyRoom").mockRejectedValueOnce(new Error("Cannot confirm seat."));
  await openApp(renderApp({ client, platform: { appsDirectory: async () => [listing] } }));
  const panel = within(screen.getByRole("region", { name: "Pick an opponent" }));
  expect(panel.queryByText(/Online|Offline right now/)).toBeNull();
  await userEvent.click(await panel.findByText("Start"));
  await userEvent.click(screen.getByText("Agree and play"));
  expect(await panel.findByRole("alert")).toHaveTextContent("Cannot create room.");
  await userEvent.click(panel.getByText("Try again"));
  expect(await panel.findByText("Cannot confirm seat.")).toBeVisible();
  expect(panel.getByText("Try again")).toBeEnabled();
  await userEvent.click(panel.getByText("Close"));
  expect(client.closeGame).toHaveBeenCalledWith(client.position.game_id);
  expect(panel.getByText("Start")).toBeEnabled();
});

it("goes directly from Start through the app queue to the board without a review step", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const client = Object.assign(new RoomClient(), { registeredPrograms: async () => ["program-9", "unlisted"] });
  const format = "standard-2026-11-27";
  const version = "0.1.1+cards.1.0.0";
  client.loadPack = async () => ({ ...FAKE_PACK, pack_version: version, formats: [
    { id: format, name: "Standard Regulation", version: "1", effective_on: "2026-11-27", banned: [] },
  ] });
  client.listSaves = async () => [{ id: "offline", pack_id: FAKE_PACK.pack_id, mode: "program", decks: [],
    human_seat: 0, turn: 1, modified: null }];
  client.setup = { ...client.setup, joined: [true, false], ready: [false, false], programs: [null, null] };
  const ready = vi.spyOn(client, "readyRoom");
  const { services } = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await enterTestGame();
  expect(screen.queryByRole("button", { name: /^Sparring Partner/ })).toBeNull();
  act(() => services.account.setState({ status: { public_id: "player", accepted: true, invited: false,
    online: true, one_piece: true, community_stats: false } }));
  const tile = await screen.findByRole("button", { name: "Sparring Partner by Example" });
  expect(within(tile).getByText("S")).toBeVisible();
  await userEvent.click(tile);
  await screen.findByRole("region", { name: "Pick a format" });
  expect(screen.getByRole("heading", { name: listing.name })).toBeVisible();
  expect(screen.getByText("Your app")).toBeVisible();
  expect(screen.queryByRole("region", { name: "Continue" })).toBeNull();
  await pickFormatAndDeck("Ash", /^Standard/);
  expect(screen.queryByLabelText("Server address")).toBeNull();
  expect(screen.queryByRole("button", { name: "Create room" })).toBeNull();
  const panel = within(screen.getByRole("region", { name: "Pick an opponent" }));
  expect(panel.getByText("by Example")).toBeVisible();
  expect(panel.getByText("S")).toBeVisible();
  expect(panel.getByText("TCGgym shares nothing hidden during the game. The complete game goes to Example only when it ends.")).toBeVisible();
  expect(panel.queryByText("Read the terms")).toBeNull();
  expect(panel.queryByText("Their deck")).toBeNull();
  expect(panel.queryByText("Clock")).toBeNull();
  expect(screen.queryByText("unlisted")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
  await panel.findByText("Waiting for Sparring Partner…");
  expect(panel.queryByText("Start")).toBeNull();
  expect(panel.queryByRole("heading", { name: /Play online/ })).toBeNull();
  expect(client.entered).toHaveBeenCalledWith("https://tcggym-rooms.fly.dev", FAKE_PACK.pack_id,
    FAKE_PACK.decks[0]!.id, undefined, true, { version, format, requested_program: "program-9" });
  client.setup = { ...client.setup, joined: [true, true], generation: 3, program_id: "program-9",
    programs: [null, { program_name: "Example app", level: "regular" }] };
  const joined = client.setup;
  client.setup = { ...joined, joined: [true, false], invite_status: { state: "queued", position: 2, message: "Waiting for a table." } };
  await panel.findByText("#2", {}, { timeout: 3000 });
  expect(panel.getByText("Waiting for a table.")).toBeVisible();
  expect(ready).not.toHaveBeenCalled();
  ready.mockImplementationOnce(async () => client.setup = { ...joined, ready: [true, false] });
  client.setup = joined;
  await waitFor(() => expect(ready).toHaveBeenCalledWith(client.position.game_id, 3), { timeout: 3000 });
  expect(panel.getByText("Waiting for Sparring Partner…")).toBeVisible();
  expect(panel.queryByText(/ready|review the match|change settings|protocol|engine|catalog|game version|regular|Example app/i)).toBeNull();
  client.setup = { ...client.setup, started: true, ready: [true, true] };
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  expect(ready).toHaveBeenCalledOnce();
  client.position = { ...client.position, online: { revision: 2 }, status: "over",
    outcome: { winner: 0, reason: { kind: "effect" }, turn: 5, decks: [] } };
  await act(async () => services.game.getState().pollRoom());
  const result = within(await screen.findByRole("dialog", { name: "You win" }));
  expect(result.getByText("A card effect decided the game")).toBeVisible();
  act(() => services.profile.getState().remember(FAKE_PACK.game, { deckId: "moss", format: "" }));
  await userEvent.click(result.getByRole("button", { name: "Play Sparring Partner again" }));
  await screen.findByRole("region", { name: "Pick an opponent" });
  expect(screen.queryByRole("region", { name: "Pick a format" })).toBeNull();
  expect(client.entered).toHaveBeenCalledOnce();
  await userEvent.click(await screen.findByRole("button", { name: "Start" }));
  expect(client.entered).toHaveBeenLastCalledWith("https://tcggym-rooms.fly.dev", FAKE_PACK.pack_id,
    FAKE_PACK.decks[0]!.id, undefined, true, { version, format, requested_program: "program-9" });
});

it("discloses sharing for an unlisted ID and switches replay seats only after the record opens", async () => {
  const client = new RoomClient();
  Object.assign(client, { registeredPrograms: async () => ["sample-4"] });
  client.setup.program_id = "sample-4";
  client.setup.generation = 3;
  const ready = vi.spyOn(client, "readyRoom");
  const open = vi.fn(async (_id: number) => 8);
  const frame = vi.fn(async (id: number, step: number, seat: number) => ({
    replay_id: id, step, observation: { ...client.position.observation,
      view: { ...client.position.observation.view, viewer: seat } }, log: [],
  }));
  Object.assign(client, { openRoomRecord: open, roomRecordFrame: frame, rematchRoom: vi.fn() });
  const app = renderApp({ client });
  const { services } = app;
  await enterTestGame();
  act(() => {
    services.settings.getState().set({ advanced: true });
    services.account.setState({ status: eligible });
  });
  expect(screen.queryByRole("button", { name: /^sample-4/ })).toBeNull();
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "app" }, search: { program: "sample-4" } }));
  await screen.findByRole("region", { name: "Pick a format" });
  await pickFormatAndDeck();
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(screen.getByRole("dialog")).toHaveTextContent("The complete game is shared with sample-4 only when it ends.");
  await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
  expect(client.entered.mock.calls[0]![5].requested_program).toBe("sample-4");
  expect(screen.queryByText(/and ready|seat-only/i)).toBeNull();
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  expect(ready).toHaveBeenCalledWith(client.position.game_id, 3);
  expect(open).not.toHaveBeenCalled();
  client.position = { ...client.position, online: { revision: 2, programs: client.setup.programs }, status: "over",
    outcome: { winner: 0, reason: { kind: "conceded" }, turn: 1, decks: [] } };
  await act(async () => services.game.getState().pollRoom());
  expect(screen.queryByRole("button", { name: "Rematch" })).toBeNull();
  await userEvent.click(await screen.findByRole("button", { name: "Watch replay" }));
  await userEvent.click(await screen.findByRole("checkbox", { name: "Reveal both sides" }));
  await waitFor(() => expect(services.replay.getState().otherFrame?.observation.view.viewer).toBe(1));
  expect(services.replay.getState().seat).toBe(0);
  expect(services.replay.getState().info?.total_steps).toBe(8);
  expect(frame).toHaveBeenLastCalledWith(client.position.game_id, 0, 1);
});

it("opens a local program seat only on request and closes it when switching back", async () => {
  const client = Object.assign(new RoomClient(), {
    connectProgram: vi.fn(async () => ({ game_id: 123, address: "127.0.0.1:45678", code: "SESSION", seat: 0 })),
    closeGame: vi.fn(async () => {}),
  });
  client.setup.joined = [true, false];
  client.setup.invite = "ONETIME";
  client.setup.programs = [null, null];
  const app = renderApp({ client });
  await enterTestGame();
  act(() => app.services.settings.getState().set({ advanced: true }));
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "app" } as never }));
  await pickFormatAndDeck("Ash");
  expect(screen.queryByLabelText("Join code")).toBeNull();
  await userEvent.click(screen.getByText("Connect a program (Advanced)"));
  expect(screen.getByText(/only its seat view/)).toBeVisible();
  expect(screen.getByText(/only after the game ends/)).toBeVisible();
  expect(screen.queryByLabelText("Server address")).toBeNull();
  expect(client.connectProgram).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Open connection" }));
  expect(await screen.findByText("ONETIME")).toBeVisible();
  expect(screen.getByText("http://127.0.0.1:45678/rooms/v2")).toBeVisible();
  expect(client.connectProgram).toHaveBeenCalledWith(FAKE_PACK.pack_id, FAKE_PACK.decks[0]!.id, undefined);
  expect(client.entered).not.toHaveBeenCalled();
  client.setup = { ...client.setup, invite: null, joined: [true, true], program_id: "SESSION",
    programs: [null, { program_name: "random", level: "rookie" }] };
  expect(await screen.findByText("SESSION")).toBeVisible();
  expect(screen.queryByText("ONETIME")).toBeNull();
  expect(screen.getByRole("button", { name: "Choose SESSION and ready" })).toBeEnabled();
  await userEvent.click(screen.getByRole("button", { name: "Leave room" }));
  await waitFor(() => expect(client.closeGame).toHaveBeenCalledWith(123));
});

it("downloads only available history entries to the selected file and leaves expired results visible", async () => {
  const client = new FakeClient();
  client.loadPack = async () => ({ ...FAKE_PACK, game: "onepiece", pack_id: "onepiece-ruleset" });
  const entry = { code: "ABCDEFGHIJKL", beta: false, seat: 0, pack: "onepiece-ruleset", has_program_seat: false, replay_available: true,
    result: { winner: 0, reason: "conceded" }, finished_at: "2026-12-17T12:00:00Z" };
  const history = vi.fn(async () => [entry, entry, { ...entry, beta: true, rewind_enabled: true, replay_available: false,
    result: { winner: 1, reason: "abandoned" }, finished_at: "2026-12-19T12:00:00Z" }]);
  const download = vi.fn(async () => {});
  Object.assign(client, { onlineHistory: history, downloadReplay: download });
  const pick = vi.fn().mockResolvedValueOnce(null).mockResolvedValueOnce("/chosen/game.replay.json");
  client.listReplays = async () => [{ id: "local", pack_id: "onepiece-ruleset", decks: [], steps: 42,
    modified: Date.parse("2026-12-18T12:00:00Z") / 1000, label: { game: "One Piece", players: ["You", "Ari"], detail: "Win" } }];
  const ui = renderApp({ path: "/replays", client, platform: { pickReplaySavePath: pick } });
  act(() => ui.services.account.setState({ status: eligible }));
  await screen.findByText("Replay expired");
  const rows = within(await screen.findByRole("list", { name: "Match history" })).getAllByRole("listitem");
  expect(rows).toHaveLength(3);
  for (const label of ["Online", "Beta", "Practice"]) expect(rows[0]).toHaveTextContent(label);
  expect(rows[1]).toHaveTextContent("Offline");
  expect(rows[2]).toHaveTextContent("Online");
  expect(screen.getByText(/abandoned/)).toBeVisible();
  const button = screen.getByRole("button", { name: "Download replay" });
  await userEvent.click(button);
  expect(download).not.toHaveBeenCalled();
  await userEvent.click(button);
  expect(download).toHaveBeenCalledWith(entry.code, "/chosen/game.replay.json", false);
  expect(await screen.findByText("Replay saved.")).toBeVisible();
});

it("keeps local history through sign-out and ignores the old account's delayed page", async () => {
  const client = new FakeClient();
  client.loadPack = async () => ({ ...FAKE_PACK, game: "onepiece", pack_id: "onepiece-ruleset" });
  client.listReplays = async () => [{ id: "local", pack_id: "onepiece-ruleset", decks: [], steps: 1,
    modified: 1797630000, label: { game: "One Piece", players: ["You", "Ari"], detail: "Win" } }];
  const old = { code: "ABCDEFGHIJKL", pack: "onepiece-ruleset", seat: 0, has_program_seat: true,
    replay_available: true, result: { winner: 0, reason: "conceded" }, finished_at: "2026-12-20T12:00:00Z" };
  let resolveOld!: (page: typeof old[]) => void;
  const onlineHistory = vi.fn()
    .mockImplementationOnce(() => new Promise<typeof old[]>(resolve => { resolveOld = resolve; }))
    .mockRejectedValueOnce(new Error("Denied"));
  Object.assign(client, { onlineHistory });
  const { services } = renderApp({ path: "/replays", client });
  expect(await screen.findByText("Ari")).toBeVisible();
  expect(onlineHistory).not.toHaveBeenCalled();
  act(() => services.account.setState({ status: eligible }));
  await waitFor(() => expect(onlineHistory).toHaveBeenCalledOnce());
  act(() => services.account.setState({ status: null }));
  await act(async () => resolveOld([old]));
  expect(screen.queryByText("conceded")).toBeNull();
  expect(onlineHistory).toHaveBeenCalledOnce();
  act(() => services.account.setState({ status: { ...eligible, public_id: "another-account" } }));
  expect(await screen.findByText(/Online history couldn’t load/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Watch" })).toBeEnabled();
  expect(screen.queryByRole("dialog")).toBeNull();
});

it.each([false, true])("opens a downloaded file as seat two without room calls (both sides %s)", async both => {
  const client = new FakeClient();
  const start = await client.startGame({ pack_id: FAKE_PACK.pack_id, decks: FAKE_PACK.decks.slice(0,2).map(d => d.id), human_seat: 0 });
  const file = { manifest: { ...new RoomClient().setup.manifest, rules_version: "older-1" },
    board: FAKE_PACK, finished_at: "2026-12-17T12:00:00Z", timer: { preset: "store" } };
  const [top, bottom] = FAKE_PACK.cards;
  const piles = { hand: [top!.id], deck: [top!.id, bottom!.id], life: [bottom!.id, top!.id], deck_list: [top!.id] };
  const history = vi.fn();
  const remote = vi.fn();
  const read = vi.fn(async (id: number, step: number, seat: number) => ({
    replay_id: id, step, total_steps: 2, log: [],
    observation: { ...start.observation, view: { ...start.observation.view, viewer: seat } },
    ...(both && step === 2 && { final_zones: [piles, piles] }),
    ...(!both && step === 2 && { post_game_reveal: { hand: [], deck: [], life: [] } }),
  }));
  Object.assign(client, {
    onlineHistory: history, roomRecordFrame: remote, replayFrame: read,
    openReplay: async () => ({ replay_id: 0, pack_id: FAKE_PACK.pack_id, total_steps: 2, players: 2,
      decks: [], onlineSeat: 1, fullRoom: both, downloaded: file,
      outcome: { winner: 1, reason: { kind: "conceded" }, turn: 1, decks: [] } }),
  });
  const { services } = renderApp({ path: "/replays", client, platform: { pickReplayFile: async () => "/chosen/download.replay.json" } });
  await userEvent.click(await screen.findByRole("button", { name: "Open a replay file" }));
  await screen.findByText(/Your installed game/);
  expect(read).toHaveBeenCalledWith(0, 0, 1);
  expect(screen.queryByRole("button", { name: "Opponent’s cards" })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Go to the end" }));
  await waitFor(() => expect(services.replay.getState().frame?.step).toBe(2));
  if (both) {
    await userEvent.click(screen.getByRole("checkbox", { name: "Reveal both sides" }));
    await waitFor(() => expect(read).toHaveBeenCalledWith(0, 2, 0));
    expect(services.replay.getState().seat).toBe(1);
    const dialog = document.querySelector<HTMLDialogElement>("dialog.final-cards")!;
    dialog.showModal = () => { dialog.open = true; };
    dialog.close = () => { dialog.open = false; dialog.dispatchEvent(new Event("close")); };
    await userEvent.click(screen.getByRole("button", { name: "Opponent’s cards" }));
    const cards = within(screen.getByRole("dialog", { name: "Opponent’s cards" }));
    await userEvent.click(cards.getByRole("button", { name: "Deck 2" }));
    expect(cards.getByText("Next draw first")).toBeVisible();
    expect(cards.getByRole("button", { name: `1. ${top!.name}` })).toBeVisible();
    await userEvent.click(cards.getByRole("button", { name: "Life 2" }));
    expect(cards.getByText("Top card first")).toBeVisible();
    expect(cards.getByRole("button", { name: `1. ${bottom!.name}` })).toBeVisible();
    await userEvent.click(cards.getByRole("button", { name: "Deck list 1" }));
    expect(cards.queryByText("Next draw first")).toBeNull();
    await userEvent.click(cards.getByRole("button", { name: "Close" }));
    await userEvent.click(screen.getByRole("checkbox", { name: "Reveal both sides" }));
    expect(screen.queryByRole("button", { name: "Opponent’s cards" })).toBeNull();
  } else {
    expect(screen.queryByRole("checkbox", { name: "Reveal both sides" })).toBeNull();
    expect(screen.getByRole("button", { name: "Opponent’s cards" })).toBeVisible();
  }
  expect(remote).not.toHaveBeenCalled();
  expect(history).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Close" }));
  await screen.findByRole("button", { name: "Open a replay file" });
});

it("uses dated formats in calendar order and changes Current on the effective date", () => {
  const pack = { ...FAKE_PACK, formats: ["2027-01-01", "2026-10-12", "2026-11-27"].map(date =>
    ({ id: "standard-" + date, version: date, effective_on: date, banned: [] })) };
  expect(formatChoices(pack, "2026-12-17")).toEqual([
    { id: "standard-2026-11-27", label: "Current" },
    { id: "standard-2026-10-12", label: "Previous ban list" },
    { id: "standard-2027-01-01", label: "Upcoming from 2027-01-01" },
  ]);
  expect(formatChoices(pack, "2027-01-01").map(f => f.id)).toEqual(["standard-2027-01-01", "standard-2026-11-27"]);
});

it("sends the creator’s chosen format as a fixed ID", async () => {
  const client = new RoomClient();
  const app = renderApp({ client });
  const { services } = app;
  await enterTestGame();
  act(() => {
    services.library.getState().select({ ...FAKE_PACK, game: "onepiece", formats: [
      { id: "standard-previous", version: "1", effective_on: "2000-01-01", banned: [] },
      { id: "standard-now", version: "2", effective_on: "2001-01-01", banned: [] },
      { id: "standard-future", version: "3", effective_on: "2999-01-01", banned: [] },
    ] });
  });
  await openRoom(app, "Ash", /previous/i);
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  expect(client.entered.mock.lastCall?.at(-1)).toEqual({ version: FAKE_PACK.pack_version, format: "standard-previous" });
});

const queued = "Online play is busy right now. You're in the queue; we'll keep trying.";

it("uses the hosted address only when enabled and returns control after a queue response", async () => {
  try {
    const client = new RoomClient();
    const enter = vi.spyOn(client, "enterRoom").mockRejectedValueOnce(queued);
    await openRoom(renderApp({ client }), "Ash", undefined, true);
    expect(screen.queryByLabelText("Server address")).toBeNull();
    const create = screen.getByRole("button", { name: "Create room" });
    await userEvent.click(create);
    await screen.findByText(queued);
    expect(enter.mock.calls[0]?.[0]).toBe("https://tcggym-rooms.fly.dev");
    expect(create.hasAttribute("disabled")).toBe(false);
    await userEvent.click(create);
    await screen.findByText(/Catalog abc/);
  } finally {
    vi.unstubAllEnvs();
  }
});

it("keeps trying while queued, shows busy and trouble messages, and can stop waiting", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    const client = new RoomClient();
    const enter = vi.spyOn(client, "enterRoom").mockRejectedValueOnce(queued).mockRejectedValueOnce(queued);
    await openRoom(renderApp({ client }), "Ash", undefined, true);
    await userEvent.click(screen.getByRole("button", { name: "Create room" }));
    await screen.findByText(queued);
    expect(enter).toHaveBeenCalledTimes(1);
    await act(() => vi.advanceTimersByTimeAsync(QUEUE_RETRY_MS));
    await waitFor(() => expect(enter).toHaveBeenCalledTimes(2));
    await screen.findByText(queued);
    await act(() => vi.advanceTimersByTimeAsync(QUEUE_RETRY_MS));
    await screen.findByText(/Catalog abc/);
    expect(enter).toHaveBeenCalledTimes(3);
  } finally {
    vi.useRealTimers();
    vi.unstubAllEnvs();
  }
});

it("stops retrying when asked and shows outage wording as is", async () => {
  try {
    const client = new RoomClient();
    const trouble = "Online play is having trouble right now. Offline play still works.";
    const enter = vi.spyOn(client, "enterRoom").mockRejectedValueOnce(queued).mockRejectedValueOnce(trouble);
    await openRoom(renderApp({ client }), "Ash", undefined, true);
    await userEvent.click(screen.getByRole("button", { name: "Create room" }));
    await screen.findByText(queued);
    await userEvent.click(screen.getByRole("button", { name: "Stop waiting" }));
    expect(screen.queryByText(queued)).toBeNull();
    expect(screen.queryByRole("button", { name: "Stop waiting" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Create room" }));
    await screen.findByText(trouble);
    expect(screen.queryByRole("button", { name: "Stop waiting" })).toBeNull();
    expect(enter).toHaveBeenCalledTimes(2);
  } finally {
    vi.unstubAllEnvs();
  }
});

it("keeps one waiting seat across pages, allows practice and offers Return or Leave for another room", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], programs: [null, null], invite: "ROOMCODE0001" };
  const close = vi.spyOn(client, "closeGame");
  const app = renderApp({ client });
  await openRoom(app);
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByText("Waiting for your friend…");
  for (const to of ["/", "/settings", "/hub"] as const) {
    await act(() => app.router.navigate({ to, search: to === "/hub" ? { tab: "decks" } : {} }));
    expect(screen.getByRole("button", { name: "Test game room · Waiting for friend" })).toBeVisible();
    expect(app.services.updates.getState().roomActive).toBe(true);
  }
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "solo" } }));
  expect(await screen.findByRole("region", { name: "Pick a format" })).toBeVisible();
  for (const mode of ["friend-online", "app"]) {
    await act(() => app.router.navigate({ to: "/play/$mode", params: { mode } }));
    const conflict = screen.getByRole("dialog", { name: "You're already in a room" });
    expect(conflict).toHaveTextContent("Return to it, or leave it before making or joining another one.");
    expect(screen.queryByLabelText("Join code")).toBeNull();
    expect(screen.queryByText("Create room")).toBeNull();
    await userEvent.click(within(conflict).getByRole("button", { name: "Return to room" }));
    expect(await screen.findByText("ROOM CODE 0001")).toBeVisible();
  }
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "friend-online" } }));
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.getByRole("button", { name: "Test game room · Waiting for friend" })).toBeVisible();
  expect(close).not.toHaveBeenCalled();
  expect(client.entered).toHaveBeenCalledOnce();
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "friend-online" } }));
  await userEvent.click(screen.getByRole("button", { name: "Leave room" }));
  expect(close).toHaveBeenCalledWith(client.position.game_id);
  expect(screen.queryByRole("button", { name: /room ·/ })).toBeNull();
  expect(app.services.updates.getState().roomActive).toBe(false);
});

it("returns to a playing seat across games, blocks replacing it and clears the pill on completion", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, ready: [true, true], started: true, programs: [null, null] };
  const app = renderApp({ client });
  await openRoom(app);
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  const original = app.services.game.getState().snapshot!.game_id;
  await userEvent.click(screen.getByRole("button", { name: "Test game menu" }));
  await userEvent.click(within(screen.getByRole("navigation", { name: "Game menu" })).getByRole("link", { name: "Game settings" }));
  await screen.findByRole("region", { name: "Game settings" });
  await userEvent.click(screen.getByRole("button", { name: /Test game room · Playing/ }));
  await screen.findByRole("region", { name: "Your hand" });
  expect(app.services.game.getState().snapshot?.game_id).toBe(original);
  await act(() => app.router.navigate({ to: "/" }));
  act(() => {
    app.services.game.setState({ pack: { ...FAKE_PACK, unofficial: true } });
    app.services.library.getState().select({ ...FAKE_PACK, pack_id: "another" });
  });
  const room = screen.getByRole("button", { name: /Test game room · Playing/ });
  expect(within(room).getByText("Unofficial")).toBeVisible();
  await userEvent.click(room);
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  expect(app.services.library.getState().pack?.pack_id).toBe(FAKE_PACK.pack_id);
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "solo" } }));
  expect(screen.getByText(/Leave the online match/)).toBeVisible();
  const load = vi.spyOn(client, "loadGame");
  await act(async () => { expect(await app.services.game.getState().resume("some-save")).toBe(false); });
  expect(load).not.toHaveBeenCalled();
  act(() => app.services.game.setState({ error: "Offline" }));
  expect(screen.getByRole("button", { name: /Test game room · Reconnecting/ })).toBeVisible();
  expect(screen.getByRole("button", { name: /Test game room · Reconnecting/ })).toHaveAttribute("data-reconnecting");
  client.position = { ...client.position, status: "over", online: { revision: 2 } };
  await act(() => app.services.game.getState().reconnect());
  expect(screen.queryByRole("button", { name: /room ·/ })).toBeNull();
});

it.each([true, false])("recovers only a still-live seat for the signed-in player on launch (%s)", async alive => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], programs: [null, null], invite: "ROOMCODE0001" };
  const restoreRoom = vi.fn(async () => alive ? { game_id: 7, code: "private", seat: 0, board: FAKE_PACK, status: client.setup } : null);
  const app = renderApp({ client: Object.assign(client, { restoreRoom }) });
  await screen.findByRole("button", { name: "Test game" });
  act(() => app.services.account.setState({ status: { ...eligible, public_id: "player" } }));
  await waitFor(() => expect(restoreRoom).toHaveBeenCalledOnce());
  if (alive) {
    await userEvent.click(await screen.findByRole("button", { name: "Test game room · Waiting for friend" }));
    expect(await screen.findByText("ROOM CODE 0001")).toBeVisible();
    expect(screen.queryByText(/private/)).toBeNull();
  } else expect(screen.queryByRole("button", { name: /room ·/ })).toBeNull();
  expect(client.entered).not.toHaveBeenCalled();
});

it("keeps local practice on screen when a waiting room starts, and returns to the same seat", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], programs: [null, null], invite: "ROOMCODE0001" };
  const app = renderApp({ client });
  await openRoom(app);
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByText("Waiting for your friend…");
  await act(() => app.router.navigate({ to: "/" }));
  const local = { ...client.position, game_id: 102, online: undefined };
  act(() => app.services.game.setState({ snapshot: local, pack: FAKE_PACK, autosave: "saved" }));
  const ready = vi.spyOn(client, "readyRoom").mockImplementation(async () =>
    client.setup = { ...client.setup, ready: [true, true], started: true });
  client.setup = { ...client.setup, joined: [true, true], ready: [false, true], invite: null };
  await screen.findByRole("button", { name: "Test game room · Playing" }, { timeout: 3000 });
  expect(ready).toHaveBeenCalledOnce();
  expect(app.services.game.getState().snapshot).toBe(local);
  await userEvent.click(screen.getByRole("button", { name: "Test game room · Playing" }));
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 2500 });
  expect(app.services.game.getState().snapshot?.game_id).toBe(client.position.game_id);
  expect(client.entered).toHaveBeenCalledOnce();
});

it("never attaches a late recovery reply to another account", async () => {
  const client = new RoomClient();
  let release!: () => void;
  const hold = new Promise<void>(r => { release = r; });
  const restoreRoom = vi.fn(async () => {
    await hold;
    return { game_id: 7, code: "private", seat: 0, board: FAKE_PACK, status: client.setup };
  });
  const close = vi.spyOn(client, "closeGame");
  const app = renderApp({ client: Object.assign(client, { restoreRoom }) });
  await screen.findByRole("button", { name: "Test game" });
  act(() => app.services.account.setState({ status: { ...eligible, public_id: "first" } }));
  await waitFor(() => expect(restoreRoom).toHaveBeenCalledOnce());
  act(() => app.services.account.setState({ status: null }));
  await act(async () => { release(); await hold; });
  await waitFor(() => expect(close).toHaveBeenCalledWith(7));
  expect(screen.queryByRole("button", { name: /room ·/ })).toBeNull();
});

it("opens the waiting room menu from the keyboard and copies only an unclaimed invitation", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], programs: [null, null], invite: "ROOMCODE0001" };
  const close = vi.spyOn(client, "closeGame");
  const user = userEvent.setup();
  await openRoom(renderApp({ client }));
  await user.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByText("Waiting for your friend…");
  const pill = screen.getByRole("button", { name: /room · Waiting for friend/ });
  pill.focus();
  await user.keyboard("{Enter}");
  expect(screen.getByRole("menuitem", { name: "Copy room code" })).toHaveFocus();
  await user.keyboard("{ArrowUp}");
  expect(screen.getByRole("menuitem", { name: "Leave room…" })).toHaveFocus();
  await user.keyboard("{ArrowDown}{Enter}");
  expect(await navigator.clipboard.readText()).toBe("ROOMCODE0001");
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(pill).toHaveFocus();
  await user.click(pill);
  await user.click(screen.getByText("Games in this room"));
  expect(screen.queryByRole("menu")).toBeNull();
  client.setup = { ...client.setup, joined: [true, true], ready: [true, false] };
  await screen.findByText("· Waiting to start", {}, { timeout: 2500 });
  await user.click(pill);
  expect(screen.queryByRole("menuitem", { name: "Copy room code" })).toBeNull();
  await user.click(screen.getByRole("menuitem", { name: "Leave room…" }));
  expect(screen.getByRole("dialog")).toHaveTextContent("You’ll give up your seat");
  expect(close).not.toHaveBeenCalled();
  await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Leave room" }));
  expect(close).toHaveBeenCalledExactlyOnceWith(client.position.game_id);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(screen.getByRole("button", { name: "Create room" })).toBeVisible();
});

it("dismisses a pending lobby exit at the deal and requires confirmation to concede from the pill", async () => {
  const client = new RoomClient();
  client.setup = { ...client.setup, joined: [true, false], programs: [null, null], invite: "ROOMCODE0001" };
  const concede = vi.spyOn(client, "concede");
  const user = userEvent.setup();
  const app = renderApp({ client });
  await openRoom(app);
  await user.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByText("Waiting for your friend…");
  await user.click(screen.getByRole("button", { name: /room · Waiting for friend/ }));
  await user.click(screen.getByRole("menuitem", { name: "Leave room…" }));
  expect(screen.getByRole("dialog")).toBeVisible();
  client.setup = { ...client.setup, joined: [true, true], ready: [true, true], started: true };
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  expect(screen.queryByRole("dialog")).toBeNull();
  const pill = screen.getByRole("button", { name: /room · Playing/ });
  await user.click(pill);
  expect(screen.getAllByRole("menuitem")).toHaveLength(1);
  await user.keyboard("{Enter}");
  expect(screen.getByRole("dialog")).toHaveTextContent("Leaving concedes this game.");
  await user.keyboard("{Escape}");
  expect(concede).not.toHaveBeenCalled();
  await user.click(pill);
  await user.click(screen.getByRole("menuitem", { name: "Leave room…" }));
  await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Leave room" }));
  expect(concede).toHaveBeenCalledExactlyOnceWith(client.position.game_id, 0);
  expect(app.services.game.getState().snapshot?.status).toBe("over");
  expect(screen.queryByRole("button", { name: /room · Playing/ })).toBeNull();
}, 10000);

it("keeps practice off by default and previews the invitation before accepting rewind", async () => {
  const client = Object.assign(new RoomClient(), {
    rewindRoom: vi.fn(async () => {}),
    previewRoom: vi.fn(async () => ({ rewind: true, manifest: { ...new RoomClient().setup.manifest }, timer: { preset: "store" as const } })),
  });
  const enter = vi.spyOn(client, "enterRoom");
  const app = renderApp({ client });
  await enterTestGame();
  act(() => app.services.library.getState().select({ ...FAKE_PACK, supports_rewind: true }));
  await openRoom(app);
  expect(screen.getByRole("checkbox", { name: /Allow rewind/ })).not.toBeChecked();
  await userEvent.type(screen.getByLabelText("Join code"), "abcdefghijkl");
  await userEvent.click(screen.getByRole("button", { name: "Check room" }));
  expect(await screen.findByText(/Joining accepts take-backs/)).toBeVisible();
  expect(enter).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Join room" }));
  expect(enter).toHaveBeenCalledWith(expect.anything(), FAKE_PACK.pack_id, expect.anything(), "ABCDEFGHIJKL", false, undefined, true);
});

it("joins a friend by code and waits for Play before marking the guest ready", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  const code = "ABCDEFGHIJKL";
  base.setup = { ...base.setup, ready: [true, false], programs: [null, null], session_id: code };
  const enter = base.enterRoom.bind(base);
  const client = Object.assign(base, {
    sessionCatalog: async () => [base.setup.manifest],
    previewRoom: async () => ({ rewind: false, manifest: base.setup.manifest, timer: base.setup.clock.timer }),
    enterRoom: async (...args: Parameters<typeof enter>) => ({ ...await enter(...args), seat: 1 }),
    readyRoom: vi.fn(async () => ({ ...base.setup, ready: [true, true] })),
  });
  const app = renderApp({ client });
  await enterTestGame();
  act(() => app.services.account.setState({ status: eligible }));
  await userEvent.click(await screen.findByRole("button", { name: /^Play a friend/ }));
  await userEvent.type(await screen.findByLabelText("Join code"), code);
  await userEvent.click(screen.getByRole("button", { name: "Join" }));
  const play = await screen.findByRole("button", { name: "Play" });
  expect(screen.queryByText("Send this code to your friend")).toBeNull();
  expect(client.readyRoom).not.toHaveBeenCalled();
  await userEvent.click(play);
  await waitFor(() => expect(client.readyRoom).toHaveBeenCalledTimes(1));
});

it("creates a friend session from one page and edits the empty seat without losing the invite", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  const code = "ABCDEFGHIJKL";
  base.setup = { ...base.setup, joined: [true, false], ready: [false, false], programs: [null, null], invite: code, session_id: code };
  const client = Object.assign(base, {
    sessionCatalog: vi.fn(async () => [base.setup.manifest]),
    editSession: vi.fn(async (_id: number, _revision: number, setup: import("@tcggym/engine-client").SessionSetup) => {
      base.setup = { ...base.setup, clock: { ...base.setup.clock, timer: setup.timer } };
      return { game_id: 42, seat: 0, code };
    }),
  });
  const app = renderApp({ client });
  await enterTestGame();
  act(() => app.services.account.setState({ status: { ...eligible, public_id: "alpha" } }));
  await userEvent.click(await screen.findByRole("button", { name: /^Play a friend/ }));
  expect(await screen.findByRole("heading", { name: "Play a friend" })).toBeVisible();
  expect(screen.queryByLabelText("Opponent’s deck")).toBeNull();
  await screen.findByLabelText("Format");
  expect(screen.queryByLabelText("Card list")).toBeNull();
  expect(screen.getByLabelText("Format").closest(".game-page-body")).toHaveAttribute("data-tab", "play");
  await userEvent.click(screen.getByRole("button", { name: "Create session" }));
  expect((await screen.findByText("Waiting for a friend…")).closest(".play-status-pending")).toBeVisible();
  const invite = screen.getByRole("region", { name: "Invite your friend" });
  expect(invite.closest(".game-page-body")).toHaveAttribute("data-tab", "play");
  expect(invite).toHaveTextContent("Send this code to your friend");
  expect(within(invite).getByRole("button", { name: "Copy code" })).toBeVisible();
  expect(invite).toHaveTextContent("The game starts when they press Play");
  expect(screen.queryByText(/rematch/i)).toBeNull();
  // A newer list becomes available after creation. Editing the clock must not migrate this room.
  client.sessionCatalog.mockResolvedValue([{ ...base.setup.manifest, catalog: "newer",
    pack_version: base.setup.manifest.pack_version.split("+cards.")[0] + "+cards.2.0.0" }]);
  await userEvent.click(screen.getByText("Edit setup"));
  const sheet = within(screen.getByRole("dialog"));
  await userEvent.selectOptions(sheet.getByLabelText("Clock"), "championship");
  const previewDeck = sheet.getByRole("button", { name: "Preview your deck" });
  await userEvent.click(previewDeck);
  expect(screen.getAllByRole("dialog")).toHaveLength(2);
  await userEvent.keyboard("{Escape}");
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  expect(previewDeck).toHaveFocus();
  expect(sheet.getByLabelText("Clock")).toHaveValue("championship");
  expect(client.editSession).not.toHaveBeenCalled();
  await userEvent.click(sheet.getByText("Save setup"));
  await waitFor(() => expect(client.editSession).toHaveBeenCalledOnce());
  expect(sheet.queryByLabelText("Card list")).toBeNull();
  expect(client.editSession.mock.calls[0]![2].manifest).toEqual(base.setup.manifest);
  expect(client.editSession.mock.calls[0]![2].timer.preset).toBe("championship");
  expect(app.services.room.getState().lobby?.invitation).toBe(code);
});

it("shows program replies inside the session and sends the requested list separately", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  base.setup = { ...base.setup, joined: [true, false], ready: [false, false], programs: [null, null], session_id: "ABCDEFGHIJKL",
    invite_status: { state: "queued", position: 3, message: "Waiting for a table." } };
  const suggested = { id: "example", name: "Example deck", deck: { cards: FAKE_PACK.decks[1]!.cards } };
  const client = Object.assign(base, {
    registeredPrograms: async () => [listing.program],
    sessionCatalog: vi.fn(async () => [base.setup.manifest]),
    programDecks: vi.fn(async () => [suggested]),
  });
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await enterTestGame();
  act(() => app.services.account.setState({ status: { ...eligible, public_id: "beta" } }));
  await userEvent.click(await screen.findByRole("button", { name: /^Sparring Partner/ }));
  expect(await screen.findByRole("heading", { name: "Play Sparring Partner" })).toBeVisible();
  expect(screen.queryByLabelText("Join code")).toBeNull();
  expect(screen.queryByLabelText(/Share the finished game/)).toBeNull();
  expect(screen.getByText(/receives the complete game after it ends/)).toBeVisible();
  await screen.findByRole("option", { name: suggested.name });
  expect(screen.getByLabelText("Opponent’s deck").closest(".game-page-body")).toHaveAttribute("data-tab", "play");
  expect(client.programDecks).toHaveBeenCalledWith(listing.program, base.setup.manifest, false);
  const picker = screen.getByLabelText("Opponent’s deck");
  expect(picker).toHaveValue("");
  expect(within(picker).getAllByRole("option").map(o => o.textContent))
    .toEqual(["Their choice", suggested.name, "Paste a list · Experimental"]);
  await userEvent.selectOptions(picker, "paste");
  expect(screen.getByText(/Sparring Partner may decline this deck/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Preview opponent’s deck" })).toBeNull();
  await userEvent.selectOptions(picker, "rec:example");
  await userEvent.click(screen.getByRole("button", { name: "Preview opponent’s deck" }));
  expect(screen.getByRole("dialog", { name: suggested.name })).toBeVisible();
  await userEvent.keyboard("{Escape}");
  expect(picker).toHaveValue("rec:example");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  const agree = screen.queryByRole("button", { name: "Agree and play" });
  if (agree) await userEvent.click(agree);
  expect(await screen.findByText("#3")).toBeVisible();
  expect(screen.getByText("2 players ahead of you")).toBeVisible();
  expect(base.entered.mock.calls[0]![5]).toMatchObject({ requested_program: listing.program, program_deck: suggested.deck });
  base.setup = { ...base.setup, invite_status: { state: "declined", reason: "update_required", component: "card_list", message: "Please update." } };
  expect((await screen.findByText("Update your card list to play", {}, { timeout: 4000 })).closest(".play-status-unavailable")).toBeVisible();
  expect(document.querySelector(".play-status-spinner")).toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("requires agreement before inviting and always signs Ready for the verified app", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  base.setup = { ...base.setup, joined: [true, true], ready: [false, false], generation: 8,
    session_id: "ABCDEFGHIJKL", program_id: listing.program };
  const ready = vi.fn(async (_id: number, _generation: number, _program?: string) => {
    base.setup = { ...base.setup, ready: [true, false] };
    return base.setup;
  });
  const client = Object.assign(base, {
    readyRoom: ready,
    registeredPrograms: async () => [listing.program, "unlisted-example"],
    sessionCatalog: async () => [base.setup.manifest],
  });
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await enterTestGame();
  act(() => {
    app.services.settings.getState().set({ advanced: true });
    app.services.account.setState({ status: { ...eligible, public_id: "session-terms" } });
  });
  const start = await screen.findByRole("button", { name: /^Sparring Partner/ });
  expect(screen.queryByText("unlisted-example")).toBeNull();
  await userEvent.click(start);
  await userEvent.click(await screen.findByRole("button", { name: "Start" }));
  expect(await screen.findByRole("dialog")).toHaveTextContent("The complete game is shared with Sparring Partner only when it ends.");
  await userEvent.click(screen.getByRole("button", { name: "Not now" }));
  expect(base.entered).not.toHaveBeenCalled();
  expect(ready).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  await userEvent.click(await screen.findByRole("button", { name: "Agree and play" }));
  await waitFor(() => expect(ready).toHaveBeenCalledOnce());
  expect(ready.mock.calls[0]).toEqual([expect.any(Number), 8, listing.program]);
});

async function completedSession(incoming = false, legacy = false, program = false, download?: "missing" | "error" | "retry" | "ready") {
  const base = new RoomClient();
  const code = "ABCDEFGHIJKL";
  const pack = { ...FAKE_PACK, supports_rewind: true, formats: [
    { id: "event", name: "Event", beta: true, version: "1", effective_on: "2021-04-01", banned: [] },
  ] };
  const setup = { manifest: base.setup.manifest, timer: base.setup.clock.timer, rewind: false, rewind_limit: 0, post_game_reveal: false };
  const beta = { ...setup.manifest, pack_version: "1.1.0+cards.1.2.0", format: "event", catalog: "def" };
  const view: import("@tcggym/engine-client").SessionView = {
    program_id: program ? listing.program : null, id: code, names: ["Ocean", "River"], score: [1, 0], games: [{ code, setup, winner: 0, reason: "conceded", beta: false }],
    setup, beta: false, present: true, ending: null, idle_ms: 94000, break_ms: 1800000, offer_ms: 88000, next: null,
    offer: incoming ? { from: 1, beta: true, id: "new", setup: { ...setup, manifest: beta, rewind: true, rewind_limit: null } } : null,
  };
  const client = Object.assign(base, {
    sessionRead: vi.fn(async () => structuredClone(view)),
    sessionCatalog: vi.fn(async (_pack: string, channel: boolean) => channel ? [beta] : [setup.manifest]),
    sessionAct: vi.fn(async (_id: number, a: import("@tcggym/engine-client").SessionAction, channel: boolean) => {
      if (a.kind === "offer") view.offer = { from: 0, beta: channel, setup: a.setup, id: "sent" };
      if (a.kind === "cancel") view.offer = null;
      if (a.kind === "stay") view.idle_ms = 600000;
      if (a.kind === "accept") {
        view.setup = view.offer!.setup;
        view.beta = channel;
        view.offer = null;
        view.next = "MLKJIHGFEDCB";
      }
    }),
    sessionNext: vi.fn(async () => {
      const a = await base.enterRoom("", pack.pack_id, base.setup.own_deck);
      base.position.online!.session_id = code;
      base.setup = { ...base.setup, started: true, session_id: code, manifest: beta, programs: [null, null] };
      return { ...a, code: view.next!, board: pack };
    }),
    abandonRoom: vi.fn(async () => base.position),
  });
  const app = renderApp({ client });
  await enterTestGame();
  const a = await client.enterRoom("", pack.pack_id, base.setup.own_deck);
  const old = a.game_id;
  const card = FAKE_PACK.cards[0]!.id;
  const cards = { hand: [card], life: [card], deck: [card], deck_list: [card, card] };
  const final_zones = [{ ...cards, deck: [] }, cards];
  let attempts = 0;
  if (download) Object.assign(client, {
    finishedReplayCards: vi.fn(async () => {
      if (download === "error") throw new Error("Older referee download unavailable");
      return { cards: download === "ready" ? final_zones : null };
    }),
  });
  const recordReader = vi.fn(async () => {
    if (download === "retry" && attempts++ === 0) throw new Error("Record not saved yet");
    return 2;
  });
  if (program) Object.assign(client, {
    openRoomRecord: recordReader,
    roomRecordFrame: async () => ({ final_zones }),
  });
  act(() => app.services.library.getState().select(pack));
  await act(async () => {
    await app.services.game.getState().openRoom(client.position, pack, program ? {
      id: listing.program, name: listing.name, packId: pack.pack_id, deckId: FAKE_PACK.decks[0]!.id,
    } : undefined);
    await app.router.navigate({ to: "/game" });
  });
  client.position = { ...client.position, online: { revision: 2, session_id: legacy ? undefined : code }, status: "over",
    ...(!legacy && !program && { final_zones, post_game_reveal: { ...cards, deck: cards.deck_list } }),
    outcome: { winner: 0, reason: { kind: "conceded" }, turn: 1, decks: [] } };
  await act(async () => app.services.game.getState().pollRoom());
  if (!legacy) {
    const result = await screen.findByRole("dialog", { name: "You win" });
    expect(app.router.state.location.pathname).toBe("/game");
    await userEvent.click(within(result).getByText("View board"));
    if (download === "retry") {
      await userEvent.click(await screen.findByRole("button", { name: "Retry loading cards" }));
    }
    const dialog = await waitFor(() => {
      const element = document.querySelector<HTMLDialogElement>("dialog.final-cards");
      expect(element).not.toBeNull();
      return element!;
    });
    dialog.showModal = () => { dialog.open = true; };
    dialog.close = () => { dialog.open = false; dialog.dispatchEvent(new Event("close")); };
    await userEvent.click(await screen.findByRole("button", { name: "Opponent’s cards" }));
    const piles = within(screen.getByRole("dialog", { name: "Opponent’s cards" }));
    await userEvent.click(piles.getByRole("button", { name: /Deck 1/ }));
    expect(piles.getByText("Next draw first")).toBeVisible();
    await userEvent.click(piles.getByRole("button", { name: /Life 1/ }));
    expect(piles.getByText("Top card first")).toBeVisible();
    await userEvent.click(piles.getByRole("button", { name: /Deck list.*2/ }));
    expect(piles.queryByText("Next draw first")).toBeNull();
    await userEvent.click(piles.getByText("See your cards"));
    await userEvent.click(piles.getByRole("button", { name: /Deck 0/ }));
    expect(piles.getByText("No cards left in Deck.")).toBeVisible();
    await userEvent.click(piles.getByText("Close"));
    await userEvent.click(screen.getByRole("button", { name: "Back to session" }));
    await screen.findByRole("region", { name: program ? "Program session" : "Friend session" });
  }
  return { client, app, old, setup, beta, recordReader };
}

it.each(["missing", "error", "retry", "ready"] as const)("loads finished program cards through the authorized record when download is %s", async download => {
  const { recordReader } = await completedSession(false, false, true, download);
  expect(recordReader).toHaveBeenCalledTimes(download === "ready" ? 0 : download === "retry" ? 2 : 1);
});

it("hides the finished game shortcut and lets you change deck without sending a rematch", async () => {
  const { client } = await completedSession(false, false, true);
  expect(screen.queryByText("Back to your game")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Change deck" }));
  const dialog = screen.getByRole("dialog", { name: "Change deck" });
  expect(dialog).toHaveClass("setup-dialog");
  expect(within(dialog).getByRole("combobox", { name: "Your deck" }).closest(".session-row")).toBeTruthy();
  await userEvent.click(within(dialog).getByText("Use deck"));
  expect(client.sessionAct).not.toHaveBeenCalled();
});

it("uses the exact referee’s recommendations when editing the next game and ignores late replies", async () => {
  const { client, old, setup, beta } = await completedSession(false, false, true);
  const deck = { cards: FAKE_PACK.decks[1]!.cards };
  const main = { id: "same", name: "Main list", deck };
  let finish!: (rows: typeof main[]) => void;
  const menu = vi.fn(async (_program: string, _manifest: typeof beta | typeof setup.manifest, channel: boolean) =>
    channel ? [{ ...main, name: "Event list" }] : new Promise<typeof main[]>(resolve => { finish = resolve; }));
  Object.assign(client, { programDecks: menu });
  await userEvent.click(screen.getByRole("button", { name: "Edit next game" }));
  const sheet = within(screen.getByRole("dialog"));
  await waitFor(() => expect(menu).toHaveBeenCalledWith(listing.program, setup.manifest, false));
  await userEvent.selectOptions(sheet.getByLabelText("Format"), "event");
  await sheet.findByRole("option", { name: "Event list" });
  expect(menu).toHaveBeenLastCalledWith(listing.program, beta, true);
  await act(async () => finish([main]));
  expect(sheet.queryByRole("option", { name: "Main list" })).toBeNull();
  await userEvent.selectOptions(sheet.getByLabelText("Opponent’s deck"), "rec:same");
  await userEvent.click(sheet.getByText("Play again"));
  expect(client.sessionAct).toHaveBeenCalledWith(old, expect.objectContaining({ program_deck: deck }), true, undefined);
});

it("keeps the default available if recommendations fail and retries without stale decks", async () => {
  const { client, old } = await completedSession(false, false, true);
  const menu = vi.fn(async (): Promise<import("@tcggym/engine-client").ProgramDeck[]> => [])
    .mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce([
    { id: "app", name: "Available now", deck: { cards: FAKE_PACK.decks[1]!.cards } },
  ]);
  Object.assign(client, { programDecks: menu });
  await userEvent.click(screen.getByRole("button", { name: "Edit next game" }));
  const sheet = within(screen.getByRole("dialog"));
  await userEvent.click(await sheet.findByRole("button", { name: "Try again" }));
  await sheet.findByRole("option", { name: "Available now" });
  await userEvent.selectOptions(sheet.getByLabelText("Opponent’s deck"), "rec:app");
  await userEvent.selectOptions(sheet.getByLabelText("Format"), "event");
  expect(sheet.getByLabelText("Opponent’s deck")).toHaveValue("");
  expect(sheet.queryByRole("option", { name: "Available now" })).toBeNull();
  await userEvent.click(sheet.getByText("Play again"));
  expect(client.sessionAct).toHaveBeenCalledWith(old, expect.not.objectContaining({ program_deck: expect.anything() }), true, undefined);
});

it("includes sharing on app rematches and setup changes without asking again", async () => {
  const { client, old, setup } = await completedSession(false, false, true);
  await userEvent.click(screen.getByText("Play again"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(client.sessionAct).toHaveBeenLastCalledWith(old,
    { kind: "offer", setup, deck: client.setup.own_deck, share_record: true }, false, undefined);
  await userEvent.click(await screen.findByText("Cancel offer"));
  await userEvent.click(await screen.findByRole("button", { name: "Edit next game" }));
  const sheet = within(screen.getByRole("dialog"));
  expect(sheet.queryByLabelText(/Share the finished game/)).toBeNull();
  await userEvent.selectOptions(sheet.getByLabelText("Clock"), "championship");
  await userEvent.click(sheet.getByText("Play again"));
  expect(client.sessionAct).toHaveBeenLastCalledWith(old,
    { kind: "offer", setup: { ...setup, timer: { preset: "championship" } }, deck: client.setup.own_deck, share_record: true }, false, undefined);
});

it("keeps the session after a result and proposes a new release, clock and shared practice limit", async () => {
  const { client, old, setup, beta } = await completedSession();
  expect(await screen.findByText("River")).toBeVisible();
  expect(screen.getByText("1 – 0")).toBeVisible();
  await userEvent.click(screen.getByText("Stay in session"));
  await waitFor(() => expect(screen.queryByText("Stay in session")).toBeNull());
  await userEvent.click(screen.getByRole("button", { name: "Offer rematch" }));
  expect(client.sessionAct).toHaveBeenLastCalledWith(old, { kind: "offer", deck: client.setup.own_deck, setup }, false, undefined);
  await userEvent.click(await screen.findByText("Cancel offer"));
  await userEvent.click(await screen.findByRole("button", { name: "Edit next game" }));
  const sheet = within(screen.getByRole("dialog"));
  await userEvent.selectOptions(sheet.getByRole("combobox", { name: "Format" }), "event");
  await userEvent.selectOptions(sheet.getByRole("combobox", { name: "Clock" }), "custom");
  fireEvent.change(sheet.getByLabelText("Minutes"), { target: { value: "17" } });
  await userEvent.click(sheet.getByLabelText(/Allow rewind/));
  expect(sheet.getByRole("combobox", { name: /Accepted rewinds/ })).toHaveValue("5");
  await userEvent.selectOptions(sheet.getByRole("combobox", { name: /Accepted rewinds/ }), "unlimited");
  await userEvent.click(sheet.getByText("Offer rematch"));
  expect(client.sessionAct).toHaveBeenLastCalledWith(old, { kind: "offer", deck: client.setup.own_deck,
    setup: { ...setup, manifest: beta, timer: { preset: "custom", minutes: 17 }, rewind: true, rewind_limit: null } }, true, undefined);
  await waitFor(() => expect(screen.getByText("Waiting for River to accept")).toBeVisible());
});

it("accepts one named proposal and keeps Concede without Leave session in an active match", async () => {
  const { app, client, old, beta } = await completedSession(true);
  expect(await screen.findByText(/Unlimited accepted rewinds/)).toBeVisible();
  await userEvent.click(screen.getByText("Accept and play"));
  await screen.findByRole("region", { name: "Your hand" });
  expect(app.router.state.location.pathname).toBe("/game");
  expect(app.services.room.getState().lobby).toBeNull();
  expect(client.sessionNext).toHaveBeenCalledExactlyOnceWith(old, "MLKJIHGFEDCB", true, beta);
  const id = app.services.game.getState().snapshot!.game_id;
  expect(id).not.toBe(old);
  expect(screen.queryByText("Leave session…")).toBeNull();
  expect(screen.queryByRole("button", { name: "Leave session" })).toBeNull();
  expect(screen.getByRole("button", { name: "Concede" })).toBeVisible();
  const position = app.services.game.getState().snapshot;
  await userEvent.click(screen.getByRole("button", { name: /^Profile:/ }));
  await userEvent.keyboard("{Escape}");
  expect(app.services.game.getState().snapshot).toBe(position);
  expect(app.router.state.location.pathname).toBe("/game");
  expect(client.abandonRoom).not.toHaveBeenCalled();
});

it("keeps legacy games single and explains how to unlock sessions", async () => {
  const { client } = await completedSession(false, true);
  expect(await screen.findByText("Both players need to update TCGgym for sessions")).toBeVisible();
  expect(client.sessionRead).not.toHaveBeenCalled();
});

it("keeps the proposal and clock reachable after a move races the other seat", async () => {
  const client = new RoomClient();
  const services = createServices(client, testPlatform());
  await client.enterRoom("", FAKE_PACK.pack_id, FAKE_PACK.decks[0]!.id);
  const status = { revision: 10, timeline: [3, 4], remaining: 2, cooldown_ms: 0, pending: null };
  client.position = { ...client.position, online: { revision: 10, rewind: true, clock: client.setup.clock, take_back: status } };
  await services.game.getState().openRoom(client.position, FAKE_PACK);
  services.game.setState({ error: "Room full or position changed. Read the position again." });
  const pending = { mine: false, request: "new", target_revision: 4, left_ms: 30000, description: "1 move" };
  const online = client.position.online!;
  client.position = { ...client.position, online: { ...online, clock: { ...client.setup.clock, paused: true }, take_back: { ...status, pending } } };
  await services.game.getState().pollRoom();
  expect(services.game.getState().error).toBeNull();
  expect(services.game.getState().snapshot?.online?.take_back?.pending).toEqual(pending);
  client.position = { ...client.position, online };
  await services.game.getState().pollRoom();
  expect(services.game.getState().snapshot?.online?.clock?.paused).toBe(false);
});

async function startProgramSessionSetup() {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  base.setup = { ...base.setup, joined: [true, false], ready: [false, false], programs: [null, null], session_id: "ABCDEFGHIJKL" };
  const client = Object.assign(base, {
    registeredPrograms: async () => [listing.program],
    sessionCatalog: async () => [base.setup.manifest],
    closeGame: vi.fn(async () => {}),
  });
  const app = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await enterTestGame();
  act(() => app.services.account.setState({ status: { ...eligible, public_id: "session-setup" } }));
  await userEvent.click(await screen.findByRole("button", { name: /^Sparring Partner/ }));
  await screen.findByLabelText("Format");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  return { app, client };
}

it("withdraws a late app admission when the player has left setup", async () => {
  const { client, app } = await startProgramSessionSetup();
  const create = client.enterRoom.bind(client);
  let resume!: () => void;
  const hold = new Promise<void>(resolve => { resume = resolve; });
  vi.spyOn(client, "enterRoom").mockImplementation(async (...args) => { await hold; return create(...args); });
  const ready = vi.spyOn(client, "readyRoom");
  await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
  await act(async () => app.router.navigate({ to: "/hub" }));
  resume();
  await waitFor(() => expect(client.closeGame).toHaveBeenCalledOnce());
  expect(app.router.state.location.pathname).toBe("/hub");
  expect(app.services.room.getState().lobby).toBeNull();
  expect(ready).not.toHaveBeenCalled();
});

it("keeps the room wait stable across retries and stops when cancelled", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    const { client } = await startProgramSessionSetup();
    const enter = vi.spyOn(client, "enterRoom").mockRejectedValue(new Error(queued));
    await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
    const stop = await screen.findByRole("button", { name: "Stop waiting" });
    for (const count of [2, 3]) {
      await act(() => vi.advanceTimersByTimeAsync(QUEUE_RETRY_MS));
      expect(enter).toHaveBeenCalledTimes(count);
      expect(stop).toBeEnabled();
      expect(screen.getByRole("button", { name: "Stop waiting" })).toBe(stop);
    }
    await userEvent.click(stop);
    await act(() => vi.advanceTimersByTimeAsync(QUEUE_RETRY_MS));
    expect(enter).toHaveBeenCalledTimes(3);
  } finally {
    vi.useRealTimers();
  }
});

it("keeps the queued setup visible and fixed until Stop waiting releases it", async () => {
  const { client } = await startProgramSessionSetup();
  const enter = vi.spyOn(client, "enterRoom").mockRejectedValueOnce(new Error("You're in the queue"));
  await userEvent.click(screen.getByRole("button", { name: "Agree and play" }));
  const stop = await screen.findByRole("button", { name: "Stop waiting" });
  expect(document.querySelector(".play-status-spinner")).toBeVisible();
  expect(screen.getByText("Waiting for a game room")).toBeVisible();
  expect(screen.getByText(/automatically every 20 seconds/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Back" })).toBeNull();
  const controls = ["Your deck", "Clock", "Opponent’s deck", "Format"];
  for (const name of controls) expect(screen.getByLabelText(name)).toBeDisabled();
  await userEvent.click(stop);
  for (const name of controls) expect(screen.getByLabelText(name)).toBeEnabled();
  await userEvent.selectOptions(screen.getByLabelText("Your deck"), FAKE_PACK.decks[1]!.id);
  await userEvent.selectOptions(screen.getByLabelText("Clock"), "championship");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  await waitFor(() => expect(enter).toHaveBeenCalledTimes(2));
  expect(enter.mock.calls[1]![2]).toBe(FAKE_PACK.decks[1]!.id);
  expect(enter.mock.calls[1]!.at(-1)).toEqual({ preset: "championship" });
});

it.each([null, { ...eligible, online: false }, { ...eligible, blocked: true }])(
  "keeps an ineligible account out of named setup and direct links (%s)", async status => {
    vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
    const client = Object.assign(new RoomClient(), {
      registeredPrograms: vi.fn(async () => [listing.program]),
      sessionCatalog: vi.fn(async () => []),
    });
    const ui = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
    await enterTestGame();
    act(() => ui.services.account.setState({ status }));
    expect(screen.queryByRole("button", { name: /^Sparring Partner/ })).toBeNull();
    expect(screen.getByRole("button", { name: /^Play both sides/ })).toBeEnabled();
    await act(() => ui.router.navigate({ to: "/play/$mode", params: { mode: "app" }, search: { program: listing.program } }));
    expect(screen.getByText(/play online|Confirm your agreement/)).toBeVisible();
    expect(screen.queryByLabelText("Your deck")).toBeNull();
    expect(client.registeredPrograms).not.toHaveBeenCalled();
    expect(client.sessionCatalog).not.toHaveBeenCalled();
    expect(client.entered).not.toHaveBeenCalled();
  });

it.each([["1.1.0", "1.1.0"], ["2.0.0", "1.10.0"]])(
  "automatically selects a supported Standard list for installed %s, expecting %s", async (installed, expected) => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  const make = (suffix: string) => ({ ...base.setup.manifest, format: "standard", pack_version: "0.1.1" + suffix, catalog: "id" + suffix });
  const client = Object.assign(base, {
    registeredPrograms: async () => [listing.program],
    sessionCatalog: async (_id: string, beta: boolean) => beta ? [] : [make(""), make("+cards.1.9.0"), make("+cards.1.10.0"), make("+cards.1.1.0")],
    programDecks: vi.fn(async () => []),
  });
  const ui = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await enterTestGame();
  act(() => {
    ui.services.library.getState().select({ ...FAKE_PACK, pack_version: "0.1.2-beta.1+cards." + installed, formats: [
      { id: "standard", name: "Standard", version: "1", effective_on: "2026-01-01", banned: [] },
      { id: "event", name: "Event", beta: true, version: "1", effective_on: "2026-01-01", banned: [] }
    ] });
    ui.services.account.setState({ status: eligible });
  });
  await userEvent.click(await screen.findByRole("button", { name: /^Sparring Partner/ }));
  await waitFor(() => expect(client.programDecks).toHaveBeenCalledWith(listing.program, make("+cards." + expected), false));
  expect(screen.queryByLabelText("Card list")).toBeNull();
  expect(screen.queryByText("Advanced")).toBeNull();
  expect(screen.getByRole("option", { name: "30 min + 5 min extra" })).toBeVisible();
  act(() => ui.services.account.setState({ status: null }));
  expect(screen.queryByLabelText("Your deck")).toBeNull();
  expect(client.entered).not.toHaveBeenCalled();
});

it("defaults hosted setup to current Standard, with one Extra and no rulebook or archived lists", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  const formats = [
    ["cr-1.2.1", "", ""],
    ["extra-2021-01-01", "Extra Regulation", "2021-01-01"],
    ["standard-2020-01-01", "Standard Regulation", "2020-01-01"],
    ["standard-2021-01-01", "Standard Regulation", "2021-01-01"],
    ["standard-2099-01-01", "Standard Regulation", "2099-01-01"],
  ] as const;
  const catalog = formats.map(([format]) => ({ ...base.setup.manifest, format, catalog: format }));
  const client = Object.assign(base, {
    registeredPrograms: async () => [listing.program],
    sessionCatalog: async () => catalog,
    programDecks: vi.fn(async () => []),
  });
  const ui = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await enterTestGame();
  act(() => {
    ui.services.library.getState().select({ ...FAKE_PACK, formats: formats.map(([id, name, effective_on]) =>
      ({ id, name, effective_on, version: "1", banned: [] })) });
    ui.services.profile.getState().remember(FAKE_PACK.game, { format: "standard-2020-01-01" });
    ui.services.account.setState({ status: eligible });
  });
  await userEvent.click(await screen.findByRole("button", { name: /^Sparring Partner/ }));
  const field = await screen.findByLabelText("Format");
  expect(within(field).getAllByRole("option").map(o => o.textContent)).toEqual(["Standard Regulation", "Extra Regulation"]);
  expect(field).toHaveValue("standard-2021-01-01");
  expect(client.programDecks).toHaveBeenCalledWith(listing.program, catalog[3], false);
  await userEvent.selectOptions(field, "extra-2021-01-01");
  expect(client.programDecks).toHaveBeenLastCalledWith(listing.program, catalog[1], false);
});

it("previews either same-named saved list without entering a program session", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  const client = Object.assign(base, {
    registeredPrograms: async () => [listing.program],
    sessionCatalog: async () => [base.setup.manifest],
    programDecks: async () => [],
  });
  const ui = renderApp({ client, platform: { appsDirectory: async () => [listing] } });
  await enterTestGame();
  act(() => {
    ui.services.account.setState({ status: eligible });
    for (const [i, deck] of FAKE_PACK.decks.slice(0, 2).entries()) {
      ui.services.profile.getState().putDeck(FAKE_PACK.game, { ...deck, name: "Dawn", id: "local-" + i });
    }
  });
  await userEvent.click(await screen.findByRole("button", { name: /^Sparring Partner/ }));
  const mine = await screen.findByLabelText("Your deck");
  expect(within(mine).getByText("Dawn · 1 of 2")).toBeInTheDocument();
  expect(within(mine).getByText("Dawn · 2 of 2")).toBeInTheDocument();
  for (const i of [0, 1]) {
    await userEvent.selectOptions(mine, "local-" + i);
    await userEvent.click(screen.getByRole("button", { name: "Preview your deck" }));
    const viewer = within(screen.getByRole("dialog", { name: "Dawn" }));
    const first = FAKE_PACK.decks[i]!.cards[0]![0];
    const card = FAKE_PACK.cards.find(c => c.id === first)!;
    expect(await viewer.findByRole("button", { name: new RegExp("^" + card.name + ", ") })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    expect(mine).toHaveValue("local-" + i);
    expect(client.entered).not.toHaveBeenCalled();
  }
});

const disconnected = "Can't reach online play right now. Check your connection. Offline play still works.";
const accountsDown = "Cannot reach TCGgym accounts. Try again or play offline.";
const expired = "Room unavailable or expired.";
const replaced = "Room access denied or seat replaced.";

async function liveSeat(session: boolean) {
  const client = Object.assign(new RoomClient(), { abandonRoom: vi.fn(async (): Promise<GameSnapshot> => client.position) });
  const app = renderApp({ client });
  await enterTestGame();
  await client.enterRoom("", FAKE_PACK.pack_id, client.setup.own_deck);
  if (session) client.position.online!.session_id = "SESSION";
  await act(async () => {
    await app.services.game.getState().openRoom(client.position, FAKE_PACK);
    await app.router.navigate({ to: "/game" });
  });
  return { app, client, game: app.services.game };
}

async function waitingSeat() {
  const client = Object.assign(new RoomClient(), { leaveLobby: vi.fn(async () => {}) });
  client.setup = { ...client.setup, joined: [true, false], programs: [null, null], session_id: "SESSION" };
  const app = renderApp({ client });
  await enterTestGame();
  const admission = await client.enterRoom("", FAKE_PACK.pack_id, client.setup.own_deck);
  await act(async () => {
    app.services.room.setState({ lobby: { admission, status: client.setup, pack: FAKE_PACK, modern: true,
      invitation: admission.code, automatic: false, deck: FAKE_PACK.decks[0]!.id } });
    await app.router.navigate({ to: "/room" });
  });
  return { app, client };
}

async function onlineAgain() {
  await act(async () => { window.dispatchEvent(new Event("online")); });
}

async function leaveFromMenu(session: boolean) {
  const label = session ? "session" : "room";
  fireEvent.click(screen.getByTitle(session ? "Session menu" : "Room menu"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Leave " + label + "…" }));
  const button = within(screen.getByRole("dialog")).getByRole("button", { name: "Leave " + label });
  expect(button).toBeEnabled();
  await act(async () => { fireEvent.click(button); });
}

it.each([true, false])("connection recovery reads again without replaying a move (session %s)", async session => {
  const { client, game } = await liveSeat(session);
  const failure = session ? accountsDown : disconnected;
  const choose = vi.spyOn(client, "choose").mockRejectedValue(new Error(failure));
  const read = vi.spyOn(client, "snapshot").mockRejectedValue(new Error(failure));
  await act(() => game.getState().choose(client.position.observation.view.legal_choices[0]!));
  expect(game.getState().error).toBe(failure);
  read.mockResolvedValue({ ...client.position, online: { ...client.position.online!, revision: 3 } });
  await onlineAgain();
  expect(game.getState().snapshot?.online?.revision).toBe(3);
  expect(game.getState().error).toBeNull();
  expect(choose).toHaveBeenCalledOnce();
});

it.each([true, false])("connection recovery keeps retrying a live game without browser events (session %s)", async session => {
  const { client, game } = await liveSeat(session);
  const read = vi.spyOn(client, "snapshot").mockRejectedValue(new Error(accountsDown));
  await act(() => game.getState().pollRoom());
  expect(game.getState().error).toBe(accountsDown);
  expect(screen.getByText("Connection lost. Reconnecting…")).toBeVisible();
  expect(screen.queryByText(accountsDown)).toBeNull();
  vi.useFakeTimers();
  try {
    await act(async () => { game.setState({ snapshot: { ...client.position, status: "waiting-for-opponent" } }); });
    await act(() => vi.advanceTimersByTimeAsync(8500));
    expect(read.mock.calls.length).toBeGreaterThanOrEqual(3);
    read.mockResolvedValue(client.position);
    await act(() => vi.advanceTimersByTimeAsync(4000));
    expect(game.getState().error).toBeNull();
  } finally { vi.useRealTimers(); }
});

it.each([true, false])("connection recovery lets a disconnected player leave (session %s)", async session => {
  const { client, game, app } = await liveSeat(session);
  client.abandonRoom.mockRejectedValue(new Error(disconnected));
  vi.spyOn(client, "concede").mockRejectedValue(new Error(disconnected));
  vi.spyOn(client, "snapshot").mockRejectedValue(new Error(disconnected));
  await leaveFromMenu(session);
  expect(game.getState().snapshot).toBeNull();
  expect(app.router.state.location.pathname).toBe("/hub");
});

it("connection recovery allows leaving during a pending reconnect and discards its reply", async () => {
  const { client, game } = await liveSeat(true);
  let resolve!: (board: GameSnapshot) => void;
  vi.spyOn(client, "snapshot").mockReturnValue(new Promise(done => { resolve = done; }));
  act(() => { game.setState({ error: disconnected }); void game.getState().reconnect(); });
  await leaveFromMenu(true);
  await act(async () => resolve(client.position));
  expect(game.getState().snapshot).toBeNull();
});

it.each([[expired, "This session has ended."], [replaced, "This seat is open somewhere else."]] as const)(
  "connection recovery stops for %s and returns to Play", async (failure, message) => {
    const { client, game, app } = await liveSeat(true);
    vi.spyOn(client, "snapshot").mockRejectedValue(new Error(failure));
    await act(() => game.getState().pollRoom());
    expect(screen.getByText(message)).toBeVisible();
    expect(screen.queryByText("Reconnect to match")).toBeNull();
    await act(async () => { fireEvent.click(screen.getByText("Back to Play")); });
    expect(app.router.state.location.pathname).toBe("/hub");
    expect(game.getState().snapshot).toBeNull();
    expect(client.abandonRoom).not.toHaveBeenCalled();
  });

it.each(["lobby", "between games"])("connection recovery resumes %s on network return", async phase => {
  const { app, client } = phase === "lobby" ? await waitingSeat() : await completedSession();
  const read = "sessionRead" in client ? client.sessionRead : vi.spyOn(client, "roomStatus");
  read.mockRejectedValueOnce(new Error(accountsDown));
  await onlineAgain();
  expect(app.services.room.getState().failed).toBe(true);
  await onlineAgain();
  expect(app.services.room.getState().failed).toBe(false);
});

it.each(["lobby", "between games"])("connection recovery leaves offline from %s", async phase => {
  const { app, client } = phase === "lobby" ? await waitingSeat() : await completedSession();
  if ("sessionAct" in client) client.sessionAct.mockRejectedValue(new Error(accountsDown));
  else client.leaveLobby.mockRejectedValue(new Error(disconnected));
  fireEvent.click(screen.getByRole("button", { name: "Leave session" }));
  if ("sessionAct" in client) fireEvent.click(within(screen.getByRole("dialog")).getByText("Leave session"));
  await act(async () => {});
  expect(app.services.room.getState().lobby).toBeNull();
  expect(app.router.state.location.pathname).toBe("/hub");
});

it.each(["lobby", "between games"])("connection recovery stops for a replaced seat in %s", async phase => {
  const { app, client } = phase === "lobby" ? await waitingSeat() : await completedSession();
  const read = "sessionRead" in client ? client.sessionRead : vi.spyOn(client, "roomStatus");
  read.mockRejectedValue(new Error(replaced));
  await onlineAgain();
  expect(screen.getByText("This seat is open somewhere else.")).toBeVisible();
  await act(async () => { fireEvent.click(screen.getByText("Back to Play")); });
  expect(app.services.room.getState().lobby).toBeNull();
  expect(app.router.state.location.pathname).toBe("/hub");
});

it("connection recovery retries failed startup restore without another online event", async () => {
  const restoreRoom = vi.fn(async () => null).mockRejectedValueOnce(new Error(accountsDown));
  const app = renderApp({ client: Object.assign(new RoomClient(), { restoreRoom }) });
  await enterTestGame();
  vi.useFakeTimers();
  try {
    await act(async () => { app.services.account.setState({ status: eligible }); });
    await act(() => vi.advanceTimersByTimeAsync(8000));
    expect(restoreRoom).toHaveBeenCalledTimes(2);
  } finally { vi.useRealTimers(); }
});

it.each(["lobby", "between games"])("connection recovery keeps reading through an outage in %s", async phase => {
  const { app, client } = phase === "lobby" ? await waitingSeat() : await completedSession();
  const read = "sessionRead" in client ? client.sessionRead : vi.spyOn(client, "roomStatus");
  read.mockRejectedValueOnce(new Error(disconnected)).mockRejectedValueOnce(new Error(accountsDown));
  vi.useFakeTimers();
  try {
    await onlineAgain();
    expect(app.services.room.getState().failed).toBe(true);
    await act(() => vi.advanceTimersByTimeAsync(4000));
    expect(app.services.room.getState().failed).toBe(true);
    await act(() => vi.advanceTimersByTimeAsync(4000));
    expect(app.services.room.getState().failed).toBe(false);
    if ("sessionAct" in client) expect(client.sessionAct).not.toHaveBeenCalled();
  } finally { vi.useRealTimers(); }
});

it("connection recovery bounds the wait for an unanswered departure", async () => {
  const { client, game } = await liveSeat(true);
  client.abandonRoom.mockImplementation(() => new Promise(() => {}));
  vi.useFakeTimers();
  try {
    await act(async () => {
      void game.getState().abandonSession();
      await vi.advanceTimersByTimeAsync(2050);
    });
    expect(game.getState().snapshot).toBeNull();
  } finally { vi.useRealTimers(); }
});

it("connection recovery leaves a room after an unknown error without repeating the failed action", async () => {
  const { client, game } = await liveSeat(false);
  const read = vi.spyOn(client, "snapshot").mockRejectedValue(new Error("Unsupported operation."));
  await act(() => game.getState().pollRoom());
  await onlineAgain();
  expect(read).toHaveBeenCalledOnce();
  await leaveFromMenu(false);
  expect(game.getState().snapshot).toBeNull();
});

it.each(["lost", "confirmed", "changed", "slow", "stale"])("connection recovery checks fresh app readiness after a %s request", async result => {
  const client = new RoomClient();
  client.setup = { ...client.setup, generation: 8, ready: [false, false], program_id: listing.program, session_id: "SESSION" };
  const ready = vi.spyOn(client, "readyRoom").mockImplementation(async () =>
    client.setup = { ...client.setup, ready: [true, false] });
  if (result === "stale") ready.mockImplementationOnce(async () => {
    client.setup = { ...client.setup, generation: 9 };
    throw Error("Room full or position changed. Read the position again.");
  });
  else if (result !== "slow") ready.mockRejectedValueOnce(Error(disconnected));
  const status = vi.spyOn(client, "roomStatus");
  const app = renderApp({ client });
  await enterTestGame();
  const admission = await client.enterRoom("", FAKE_PACK.pack_id, client.setup.own_deck);
  await act(async () => {
    app.services.room.setState({ lobby: { admission, status: null, pack: FAKE_PACK, modern: true,
      invitation: admission.code, automatic: false, deck: "", opponent: { id: listing.program, name: listing.name } } });
    await app.router.navigate({ to: "/room" });
  });
  expect(ready).toHaveBeenCalledOnce();
  if (result === "confirmed") client.setup.ready = [true, true];
  const reads = status.mock.calls.length;
  if (result === "slow") {
    vi.useFakeTimers();
    try {
      await onlineAgain();
      await act(() => vi.advanceTimersByTimeAsync(90_000));
      expect(ready).toHaveBeenCalledOnce();
      client.setup = { ...client.setup, generation: 9, ready: [false, false] };
      await act(() => vi.advanceTimersByTimeAsync(1500));
      expect(ready).toHaveBeenCalledTimes(2);
    } finally { vi.useRealTimers(); }
  } else {
    if (result === "changed") client.setup.generation++;
    await onlineAgain();
  }
  expect(status.mock.calls.length).toBeGreaterThan(reads);
  await onlineAgain();
  expect(ready).toHaveBeenCalledTimes(result === "confirmed" ? 1 : 2);
  expect(ready).toHaveBeenNthCalledWith(1, admission.game_id, 8, listing.program);
  expect(ready).toHaveBeenLastCalledWith(admission.game_id, client.setup.generation, listing.program);
});

it("connection recovery leaves while Play is in flight", async () => {
  const { app, client } = await waitingSeat();
  client.setup = { ...client.setup, joined: [true, true] };
  vi.spyOn(client, "readyRoom").mockReturnValue(new Promise(() => {}));
  await onlineAgain();
  fireEvent.click(screen.getByRole("button", { name: "Play" }));
  const leave = screen.getByRole("button", { name: "Leave session" });
  expect(leave).toBeEnabled();
  await act(async () => { fireEvent.click(leave); });
  expect(client.leaveLobby).toHaveBeenCalledOnce();
  expect(app.services.room.getState().lobby).toBeNull();
});

it("connection recovery leaves while a rematch is in flight", async () => {
  const { app, client } = await completedSession();
  client.sessionAct.mockReturnValueOnce(new Promise(() => {}));
  fireEvent.click(screen.getByRole("button", { name: "Offer rematch" }));
  const leave = screen.getByRole("button", { name: "Leave session" });
  expect(leave).toBeEnabled();
  fireEvent.click(leave);
  await act(async () => { fireEvent.click(within(screen.getByRole("dialog")).getByText("Leave session")); });
  expect(client.sessionAct).toHaveBeenLastCalledWith(expect.any(Number), { kind: "leave" }, false, undefined);
  expect(app.services.room.getState().lobby).toBeNull();
});

it("connection recovery withdraws a late friend admission at the referee", async () => {
  const client = Object.assign(new RoomClient(), { leaveLobby: vi.fn(async () => {}) });
  const app = renderApp({ client });
  await openRoom(app);
  const enter = client.enterRoom.bind(client);
  let release!: () => void;
  vi.spyOn(client, "enterRoom").mockImplementation(async (...args) => {
    await new Promise<void>(done => { release = done; });
    return enter(...args);
  });
  fireEvent.click(screen.getByRole("button", { name: "Create room" }));
  await act(() => app.router.navigate({ to: "/hub" }));
  await act(async () => release());
  expect(client.leaveLobby).toHaveBeenCalledWith(client.position.game_id);
  expect(app.services.room.getState().lobby).toBeNull();
});

it.each(["lobby", "between"])("connection recovery reports expiry while browsing from %s", async phase => {
  const { app, client } = phase === "lobby" ? await waitingSeat() : await completedSession();
  await act(() => app.router.navigate({ to: "/hub" }));
  const read = "sessionRead" in client ? client.sessionRead : vi.spyOn(client, "roomStatus");
  read.mockRejectedValue(Error(expired));
  await onlineAgain();
  expect(screen.getByText("This session has ended.")).toBeVisible();
});

it("connection recovery reports a saved seat that expired at startup", async () => {
  const restoreRoom = vi.fn(async () => null).mockRejectedValue(Error(expired));
  const app = renderApp({ client: Object.assign(new RoomClient(), { restoreRoom }) });
  await enterTestGame();
  await act(async () => { app.services.account.setState({ status: eligible }); });
  expect(screen.getByText("This session has ended.")).toBeVisible();
  await onlineAgain();
  expect(restoreRoom).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByText("This session has ended."));
  expect(screen.queryByText("This session has ended.")).toBeNull();
});

it("connection recovery keeps a slow concession result", async () => {
  const { client, game } = await liveSeat(false);
  vi.useFakeTimers();
  try {
    vi.spyOn(client, "concede").mockImplementation(async () => {
      await new Promise(done => setTimeout(done, 3200));
      return { ...client.position, status: "over" };
    });
    await act(async () => {
      void game.getState().concede();
      await vi.advanceTimersByTimeAsync(3500);
    });
    expect(game.getState().snapshot?.status).toBe("over");
    expect(client.abandonRoom).not.toHaveBeenCalled();
  } finally { vi.useRealTimers(); }
});

it("connection recovery answers a new forced prompt once after reconnect", async () => {
  const { client, game } = await liveSeat(true);
  const latest = structuredClone(client.position);
  latest.online!.revision++;
  latest.status = "your-move";
  const view = latest.observation.view;
  view.legal_choices = [{ type: "mode", index: 0 }];
  view.prompt = { purpose: "end-phase-order", options: [{ kind: "mode", process: "expire", index: 0 }] } as typeof view.prompt;
  vi.spyOn(client, "snapshot").mockResolvedValue(latest);
  const choice = vi.spyOn(client, "choose").mockRejectedValue(Error(disconnected));
  await act(async () => { game.setState({ error: disconnected }); });
  await onlineAgain();
  expect(choice).toHaveBeenCalledOnce();
  await onlineAgain();
  expect(choice).toHaveBeenCalledOnce();
});

it("connection recovery shows a referee refusal instead of leaving on a rejected concession", async () => {
  const { client, game } = await liveSeat(false);
  vi.spyOn(client, "concede").mockRejectedValue(Error("Room full or position changed. Read the position again."));
  await act(() => game.getState().concede());
  expect(client.abandonRoom).not.toHaveBeenCalled();
  expect(game.getState().snapshot).not.toBeNull();
  expect(game.getState().error).toMatch(/position changed/);
});

it("connection recovery discards a late rematch seat after leaving during the claim", async () => {
  const { app, client } = await completedSession(true);
  const leaveLobby = vi.fn(async () => {});
  Object.assign(client, { leaveLobby });
  const next = client.sessionNext.getMockImplementation()!;
  let finish!: () => void;
  client.sessionNext.mockImplementation(async () => {
    await new Promise<void>(resolve => { finish = resolve; });
    return next();
  });
  await act(async () => { fireEvent.click(screen.getByText("Accept and play")); });
  expect(client.sessionNext).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByRole("button", { name: "Leave session" }));
  await act(async () => { fireEvent.click(within(screen.getByRole("dialog")).getByText("Leave session")); });
  await act(async () => finish());
  expect(leaveLobby).toHaveBeenCalledWith(client.position.game_id);
  expect(app.services.room.getState().lobby).toBeNull();
  expect(app.router.state.location.pathname).toBe("/hub");
});

it("connection recovery offers to leave a saved seat when its game version is missing", async () => {
  const restoreRoom = vi.fn(async () => ({ unavailable: 42, error: "Game version unavailable." }));
  const leaveLobby = vi.fn(async () => {});
  const app = renderApp({ client: Object.assign(new RoomClient(), { restoreRoom, leaveLobby }) });
  await enterTestGame();
  await act(async () => { app.services.account.setState({ status: eligible }); });
  await onlineAgain();
  expect(restoreRoom).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByText("Couldn’t reopen your room"));
  await act(async () => { fireEvent.click(screen.getByText("Try again")); });
  expect(restoreRoom).toHaveBeenCalledTimes(2);
  fireEvent.click(screen.getByText("Couldn’t reopen your room"));
  expect(leaveLobby).not.toHaveBeenCalled();
  fireEvent.click(within(screen.getByRole("dialog")).getByText("Leave room"));
  expect(leaveLobby).toHaveBeenCalledWith(42);
  expect(app.services.room.getState().notice).toBeUndefined();
});

it("connection recovery lets the player retry when a saved seat cannot be read", async () => {
  const restoreRoom = vi.fn(async () => null).mockRejectedValueOnce(Error("Cannot access the saved room."));
  const app = renderApp({ client: Object.assign(new RoomClient(), { restoreRoom }) });
  await enterTestGame();
  await act(async () => { app.services.account.setState({ status: eligible }); });
  fireEvent.click(screen.getByText("Couldn’t reopen your room"));
  expect(within(screen.getByRole("dialog")).queryByText("Leave room")).toBeNull();
  await act(async () => { fireEvent.click(screen.getByText("Try again")); });
  expect(restoreRoom).toHaveBeenCalledTimes(2);
  expect(screen.queryByText("Couldn’t reopen your room")).toBeNull();
});

it("connection recovery keeps the final score and reason when a friend leaves during an outage", async () => {
  const { client } = await completedSession();
  const view = await client.sessionRead();
  client.sessionRead.mockRejectedValueOnce(Error(disconnected)).mockResolvedValue({ ...view, ending: "left" });
  await onlineAgain();
  await onlineAgain();
  expect(screen.getByText("Final score")).toBeVisible();
  expect(screen.getByText("1 – 0")).toBeVisible();
  expect(screen.getByText("River left the session")).toBeVisible();
});

it("connection recovery cancels a new session while the referee is still replying", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const base = new RoomClient();
  const client = Object.assign(base, {
    sessionCatalog: async () => [base.setup.manifest],
    leaveLobby: vi.fn(async () => {}),
  });
  const enter = client.enterRoom.bind(client);
  let finish!: () => void;
  vi.spyOn(client, "enterRoom").mockImplementation(async (...args) => {
    await new Promise<void>(done => { finish = done; });
    return enter(...args);
  });
  const app = renderApp({ client });
  await enterTestGame();
  act(() => app.services.account.setState({ status: eligible }));
  await userEvent.click(await screen.findByRole("button", { name: /^Play a friend/ }));
  await userEvent.click(await screen.findByRole("button", { name: "Create session" }));
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await act(async () => finish());
  expect(client.leaveLobby).toHaveBeenCalledWith(client.position.game_id);
  expect(app.services.room.getState().lobby).toBeNull();
  expect(app.router.state.location.pathname).toBe("/hub");
});
