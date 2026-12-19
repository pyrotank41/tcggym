import { formatChoices } from "../lib/formats.ts";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type Choice, type GameSnapshot, type RoomDeck, type RoomGame, type RoomStatus, type RoomTimer } from "@tcggym/engine-client";
import { afterEach, expect, it, vi } from "vitest";
import { ProgramWait } from "./play/ProgramWait.tsx";
import { createServices, ServicesProvider } from "../app/context.tsx";
import type { Updater } from "../stores/updates.ts";
import { testPlatform, enterTestGame, pickFormatAndDeck, renderApp } from "../test/helpers.tsx";
import { programsFor } from "./play/usePrograms.ts";
import { QUEUE_RETRY_MS } from "./OnlineRoom.tsx";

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

type App = ReturnType<typeof renderApp>;
/** Play tab -> Play a friend -> Online room (signed in): format, then deck, then the room panel. */
async function openRoom(app: App, deck = "Ash", format?: RegExp, hosted = false) {
  if (hosted) vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  else act(() => app.services.settings.getState().set({ advanced: true }));
  if (!screen.queryByRole("region", { name: "Ways to play" })) await enterTestGame();
  app.services.account.setState({ status: { signed_in: true } as never });
  await act(() => app.router.navigate({ to: "/play/$mode", params: { mode: "friend-online" } as never }));
  if (format) {
    const more = screen.queryByRole("button", { name: "More formats" });
    if (more) await userEvent.click(more);
  }
  await pickFormatAndDeck(deck, format);
}

it("gates test rooms, waits for the other seat and watches a personal replay", async () => {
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
  await screen.findByText("Clock · Championship (30 min)");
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
  await userEvent.click(await screen.findByRole("button", { name: "Ready" }));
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

it("keeps the result and final board after a room closes, until the player leaves", async () => {
  const client = new RoomClient();
  const app = renderApp({ client });
  const { services, router } = app;
  await openRoom(app);
  client.setup = { ...client.setup, generation: 3, programs: [null, null] };
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await userEvent.click(await screen.findByRole("button", { name: "Ready" }));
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
  const confirm = await screen.findByRole("button", { name: "Ready" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText(/shared with|and ready/i)).toBeNull();
  expect(client.entered.mock.calls[0]!.slice(4)).toEqual([false, { version: FAKE_PACK.pack_version, format: undefined }]);
  expect(ready).not.toHaveBeenCalled();
  await userEvent.click(confirm);
  expect(ready).toHaveBeenCalledWith(client.position.game_id, 3);
});

it("reserves a program seat by code from the advanced app page", async () => {
  const client = Object.assign(new RoomClient(), { connectProgram: vi.fn() });
  const app = renderApp({ client });
  await enterTestGame();
  act(() => {
    app.services.account.setState({ status: { signed_in: true } as never });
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

async function openApp(app: App, format?: RegExp, name = /^Sparring Partner/) {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  await enterTestGame();
  act(() => app.services.account.setState({ status: { signed_in: true } as never }));
  await userEvent.click(await screen.findByRole("button", { name }));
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
    await openApp(app);
    act(() => app.services.account.setState({ status: { public_id: player } as never }));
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
  expect(screen.getByText("Number 2 in line")).toBeVisible();
  ui.rerender(view({ state: "queued", message: "You are on the list." }));
  expect(screen.getByText("You are on the list.")).toBeVisible();
  ui.rerender(view({ state: "declined", reason: "at_capacity", message: "No more tables." }));
  expect(screen.getByText("No more tables.")).toBeVisible();
  expect(screen.queryByText("Try again")).toBeNull();
  ui.rerender(view({ state: "declined", reason: "unavailable" }));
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
  act(() => app.services.account.setState({ status: { signed_in: true } as never }));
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
  const checkGames = vi.fn(async () => "New One Piece card list 1.1.0");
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
  await panel.findByText("Number 2 in line", {}, { timeout: 3000 });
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
  Object.assign(client, { openRoomRecord: open, roomRecordFrame: frame });
  const app = renderApp({ client });
  const { services } = app;
  act(() => services.settings.getState().set({ advanced: true }));
  await openApp(app, undefined, /^sample-4/);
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
  await userEvent.click(await screen.findByRole("button", { name: "Watch replay" }));
  const select = await screen.findByRole("combobox", { name: "Seen from" });
  await userEvent.selectOptions(select, "1");
  await waitFor(() => expect(services.replay.getState().seat).toBe(1));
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
  const entry = { code: "ABCDEFGHIJKL", seat: 0, pack: "onepiece-ruleset", has_program_seat: false, replay_available: true,
    result: { winner: 0, reason: "conceded" }, finished_at: "2026-12-17T12:00:00Z" };
  const history = vi.fn(async () => [entry, { ...entry, code: "OLD", replay_available: false, result: { winner: 1, reason: "abandoned" } }]);
  const download = vi.fn(async () => {});
  Object.assign(client, { onlineHistory: history, downloadReplay: download });
  const pick = vi.fn().mockResolvedValueOnce(null).mockResolvedValueOnce("/chosen/game.replay.json");
  renderApp({ path: "/replays", client, platform: { pickReplaySavePath: pick } });
  await userEvent.click(await screen.findByRole("button", { name: "Show online games" }));
  await screen.findByText("Replay expired");
  expect(screen.getByText("Win · Player · One Piece")).toBeVisible();
  expect(screen.getByText(/abandoned/)).toBeVisible();
  const button = screen.getByRole("button", { name: "Download replay" });
  await userEvent.click(button);
  expect(download).not.toHaveBeenCalled();
  await userEvent.click(button);
  expect(download).toHaveBeenCalledWith(entry.code, "/chosen/game.replay.json");
  expect(await screen.findByText(/Replay saved to/)).toBeVisible();
});

it.each([false, true])("opens a downloaded file as seat two without room calls (both sides %s)", async both => {
  const client = new FakeClient();
  const start = await client.startGame({ pack_id: FAKE_PACK.pack_id, decks: FAKE_PACK.decks.slice(0,2).map(d => d.id), human_seat: 0 });
  const file = { manifest: { ...new RoomClient().setup.manifest, rules_version: "older-1" },
    board: FAKE_PACK, finished_at: "2026-12-17T12:00:00Z", timer: { preset: "store" } };
  const history = vi.fn();
  const remote = vi.fn();
  const read = vi.fn(async (id: number, step: number, seat: number) => ({
    replay_id: id, step, total_steps: 2, log: [],
    observation: { ...start.observation, view: { ...start.observation.view, viewer: seat } },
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
    await userEvent.selectOptions(screen.getByLabelText("Seen from"), "0");
    await waitFor(() => expect(read).toHaveBeenCalledWith(0, 2, 0));
  } else {
    expect(screen.queryByLabelText("Seen from")).toBeNull();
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
