import { formatChoices } from "../lib/formats.ts";
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type Choice, type GameSnapshot, type RoomDeck, type RoomGame, type RoomStatus, type RoomTimer } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { enterTestGame, renderApp } from "../test/helpers.tsx";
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
    return { game_id: start.game_id, code: "ABCDEFGHIJKL", seat: 0 };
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

it("gates test rooms, waits for the other seat and watches a personal replay", async () => {
  const client = new RoomClient();
  const { services } = renderApp({ client });
  await enterTestGame();
  await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
  expect(screen.queryByText("Play online (test)")).toBeNull();
  act(() => services.settings.getState().set({ advanced: true }));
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
  expect(screen.queryByRole("button", { name: "Save game" })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "End main phase" }));
  await waitFor(() => expect(services.game.getState().snapshot?.status).toBe("waiting-for-opponent"));
  expect(client.programMove).not.toHaveBeenCalled();
  client.position = { ...client.position, online: { revision: 2 }, status: "over",
    outcome: { winner: 0, reason: { kind: "conceded" }, turn: 1, decks: [] } };
  await act(async () => services.game.getState().pollRoom());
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
  const { services } = renderApp({ client });
  await enterTestGame();
  act(() => services.settings.getState().set({ advanced: true }));
  await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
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
  const watch = await screen.findByRole("button", { name: "Watch replay" });
  expect(!!button()).toBe(enabled);
  await userEvent.click(watch);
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

it("submits only the selected saved deck's public card IDs and counts", async () => {
  const client = new RoomClient();
  const { services } = renderApp({ client });
  await enterTestGame();
  const cards: [string, number][] = [[FAKE_PACK.cards[0]!.id, 2]];
  act(() => {
    services.settings.getState().set({ advanced: true });
    services.profile.getState().putDeck(FAKE_PACK.game, { id: "local-test", name: "My test list", cards });
  });
  await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
  const select = screen.getByRole("combobox", { name: "Your deck" });
  await userEvent.selectOptions(select, "local-test");
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  await screen.findByText("Your deck · My test list");
  expect(client.entered).toHaveBeenCalledWith("127.0.0.1:8787", FAKE_PACK.pack_id, { cards }, undefined, false, { version: FAKE_PACK.pack_version, format: undefined });
});

it("reserves the program seat before sending the invitation", async () => {
  const client = new RoomClient();
  const { services } = renderApp({ client });
  await enterTestGame();
  act(() => services.settings.getState().set({ advanced: true }));
  await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
  await userEvent.click(screen.getByRole("button", { name: "Create room for a program" }));
  await screen.findByText(/Catalog abc/);
  expect(client.entered).toHaveBeenCalledWith("127.0.0.1:8787", FAKE_PACK.pack_id, FAKE_PACK.decks[0]!.id, undefined, true, { version: FAKE_PACK.pack_version, format: undefined });
});

it("offers a named program choice and switches replay seats only after the record opens", async () => {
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
  const { services } = renderApp({ client });
  await enterTestGame();
  act(() => services.settings.getState().set({ advanced: true }));
  await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
  await userEvent.selectOptions(await screen.findByLabelText("Registered program"), "sample-4");
  expect(screen.getByText(/the seed, both decks and hidden cards/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Create room for a program" }));
  const choose = await screen.findByRole("button", { name: "Choose sample-4 and ready" });
  expect(client.entered.mock.calls[0]![5].requested_program).toBe("sample-4");
  expect(ready).not.toHaveBeenCalled();
  expect(screen.getByText(/including both decks and all moves/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Ready" })).toBeTruthy();
  await userEvent.click(choose);
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 3500 });
  expect(ready).toHaveBeenCalledWith(client.position.game_id, 3, "sample-4");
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
  renderApp({ client });
  await enterTestGame();
  expect(screen.getByRole("button", { name: "Built-in program" })).toHaveAttribute("aria-pressed", "true");
  await userEvent.click(screen.getByRole("button", { name: "Connect a program" }));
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
  await userEvent.click(screen.getByRole("button", { name: "Built-in program" }));
  await waitFor(() => expect(client.closeGame).toHaveBeenCalledWith(123));
});

it("downloads only available history entries to the selected file and leaves expired results visible", async () => {
  const client = new FakeClient();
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
  const { services } = renderApp({ client });
  await enterTestGame();
  act(() => {
    services.settings.getState().set({ advanced: true });
    services.library.getState().select({ ...FAKE_PACK, game: "onepiece", formats: [
      { id: "standard-previous", version: "1", effective_on: "2000-01-01", banned: [] },
      { id: "standard-now", version: "2", effective_on: "2001-01-01", banned: [] },
      { id: "standard-future", version: "3", effective_on: "2999-01-01", banned: [] },
    ] });
  });
  await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
  const select = screen.getByLabelText(/^Format/);
  expect(select).toHaveValue("standard-now");
  await userEvent.selectOptions(select, "standard-previous");
  await userEvent.click(screen.getByRole("button", { name: "Create room" }));
  expect(client.entered.mock.lastCall?.at(-1)).toEqual({ version: FAKE_PACK.pack_version, format: "standard-previous" });
});

const queued = "Online play is busy right now. You're in the queue; we'll keep trying.";

it("uses the hosted address only when enabled and returns control after a queue response", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  try {
    const client = new RoomClient();
    const enter = vi.spyOn(client, "enterRoom").mockRejectedValueOnce(queued);
    renderApp({ client });
    await enterTestGame();
    await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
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
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    const client = new RoomClient();
    const enter = vi.spyOn(client, "enterRoom").mockRejectedValueOnce(queued).mockRejectedValueOnce(queued);
    renderApp({ client });
    await enterTestGame();
    await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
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
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  try {
    const client = new RoomClient();
    const trouble = "Online play is having trouble right now. Offline play still works.";
    const enter = vi.spyOn(client, "enterRoom").mockRejectedValueOnce(queued).mockRejectedValueOnce(trouble);
    renderApp({ client });
    await enterTestGame();
    await userEvent.click(screen.getByRole("button", { name: "Play with a friend" }));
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
