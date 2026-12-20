import { act, fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type RoomAnnotation } from "@tcggym/engine-client";
import { beforeEach, expect, it, vi } from "vitest";
import { createServices } from "../app/context.tsx";
import { createSettingsStore } from "../stores/settings.ts";
import { renderWith, testPlatform } from "../test/helpers.tsx";
import { LogPanel } from "./LogPanel.tsx";
import { chatLines } from "./RoomChat.tsx";

const moves = [{ seat: 0, text: "First move." }, { seat: 1, text: "Second move." }];
const entry = (seat: number, id: number, text: string, after = 1): RoomAnnotation =>
  ({ seat, revision: after, after, timestamp_ms: 100, turn: 1, message: { id, text } });
const messages = [entry(0, 1, "Hello"), entry(1, 1, "Hi there")];
const panel = (lines = messages, roomId?: number, over = false) =>
  <LogPanel pack={FAKE_PACK} log={moves} viewer={0} messages={lines} roomId={roomId} over={over} />;
function setup() {
  const sendRoomMessage = vi.fn(async (_room: number, _id: number, _text: string) => {});
  const openProgramLink = vi.fn(async () => {});
  const client = Object.assign(new FakeClient(), { sendRoomMessage });
  const services = createServices(client, testPlatform({ openProgramLink, appsDirectory: async () => [
    { id: "app", program: "sample", name: "Example", games: ["any"], description: "", maker: "", link_domains: ["example.org"] },
  ] }));
  return { services, sendRoomMessage, openProgramLink };
}
beforeEach(() => localStorage.clear());

it("remembers log height and preview placement per game, independently of chat and the collapsible log", async () => {
  const { services } = setup();
  const settings = services.settings.getState();
  settings.selectPack("first");
  renderWith(<LogPanel pack={FAKE_PACK} log={moves} viewer={0} roomId={42} resizable />, services);
  await userEvent.type(screen.getByLabelText("Message"), "Hello");
  const height = screen.getByLabelText("Match log height");
  expect(height).toHaveValue("three-quarters");
  await userEvent.selectOptions(height, "full");
  expect(height).toHaveValue("full");
  height.focus();
  await userEvent.keyboard("{ArrowDown}");
  expect(services.settings.getState().logHeight).toBe("three-quarters");
  await userEvent.keyboard("{ArrowDown}{ArrowDown}");
  expect(height).toHaveValue("half");
  await userEvent.keyboard("{ArrowUp}");
  expect(height).toHaveValue("three-quarters");
  await userEvent.selectOptions(height, "half");
  expect(screen.getByLabelText("Message")).toHaveValue("Hello");
  expect(services.settings.getState()).toMatchObject({ logHeight: "half", logLayout: "adjustable", logExpanded: true });
  act(() => { settings.set({ logLayout: "full" }); });
  expect(screen.queryByLabelText("Match log height")).toBeNull();
  act(() => { settings.set({ logLayout: "adjustable" }); });
  expect(screen.getByLabelText("Match log height")).toHaveValue("half");
  act(() => { settings.selectPack("second"); settings.set({ logLayout: "split" }); });
  expect(screen.queryByRole("option", { name: "¾" })).toBeNull();
  await userEvent.selectOptions(screen.getByLabelText("Match log height"), "full");
  const restored = createSettingsStore();
  restored.getState().selectPack("second");
  expect(restored.getState()).toMatchObject({ logLayout: "split", splitLogExpanded: true });
  restored.getState().selectPack("first");
  expect(restored.getState()).toMatchObject({ logHeight: "half", logLayout: "adjustable" });
  restored.getState().selectPack("third");
  expect(restored.getState()).toMatchObject({ logHeight: "three-quarters", logLayout: "adjustable" });
});

it("keeps old short logs and separate preview spots when loading a game", () => {
  localStorage.setItem("tcggym.settings.game.full", JSON.stringify({ logLayout: "full", logHeight: "full" }));
  localStorage.setItem("tcggym.settings.game.first", JSON.stringify({ halfLog: true, previewBelowLog: true }));
  localStorage.setItem("tcggym.settings.game.second", JSON.stringify({ logHeight: "three-quarters", previewBelowLog: false }));
  const restored = createSettingsStore();
  restored.getState().selectPack("full");
  expect(restored.getState()).toMatchObject({ logLayout: "full", logHeight: "full" });
  restored.getState().selectPack("first");
  expect(restored.getState()).toMatchObject({ logLayout: "split", splitLogExpanded: false });
  restored.getState().selectPack("second");
  expect(restored.getState()).toMatchObject({ logLayout: "adjustable", logHeight: "three-quarters" });
});

it("merges cumulative chat once at each public log position and skips malformed entries", () => {
  const lines = chatLines(moves, [entry(1, 0, "Before", 0), ...messages, entry(0, 2, "After", 2),
    entry(1, 3, "Missing move", 3), entry(2, 4, "Bad seat", 2), entry(0, 5, " ", 2)], 0, false);
  expect(lines.map(l => l.text)).toEqual(["Before", "First move.", "Hello", "Hi there", "Second move.", "After"]);
  expect(chatLines(moves, undefined, 0, false)).toBe(moves);
});

it("recovers delayed room lines without replacing the selected board or duplicating chat", async () => {
  const { services } = setup();
  const { client, game } = services;
  const start = await client.startGame({ pack_id: FAKE_PACK.pack_id, decks: ["ash", "moss"], human_seat: 0 });
  const clock = { timer: { preset: "off" as const }, elapsed_ms: 0, spent_ms: [0, 0] as [number, number],
    grace_ms: [0, 0] as [number, number], paused: false, overtime_turn: null };
  const snapshot = { ...start, log: [], online: { revision: 2, clock, messages } };
  await game.getState().openRoom(snapshot, FAKE_PACK);
  const read = vi.spyOn(client, "snapshot").mockResolvedValue({ ...snapshot, log: moves });
  await game.getState().pollRoom();
  await game.getState().pollRoom();
  expect(game.getState().snapshot?.observation).toBe(start.observation);
  expect(game.getState().log).toEqual(moves);
  expect(chatLines(game.getState().log, game.getState().snapshot?.online?.messages, 0, false).map(l => l.text))
    .toEqual(["First move.", "Hello", "Hi there", "Second move."]);
  const finalMessages = [...messages, { ...entry(1, 3, "Good game!", 2), revision: 6 }];
  read.mockResolvedValue({ ...snapshot, status: "over", log: moves, online: { revision: 7, messages: finalMessages } });
  await game.getState().pollRoom();
  const frames = game.getState().visibleFrames();
  expect(frames).toHaveLength(2);
  expect(frames[0]?.log).toEqual(moves);
  expect(frames[0]?.messages).toEqual(messages);
  expect(frames[1]?.messages).toEqual(finalMessages);
});

it("asks before sending, remembers confirmation locally and sends future messages directly", async () => {
  const { services, sendRoomMessage } = setup();
  const user = userEvent.setup();
  const view = renderWith(panel([], 23), services);
  const input = screen.getByPlaceholderText("Message");
  const button = screen.getByRole("button", { name: "Send" });
  expect(button).toBeDisabled();
  await user.type(input, "   ");
  expect(button).toBeDisabled();
  await user.type(input, "Hello");
  expect(button).toBeEnabled();
  await user.click(button);
  const dialog = screen.getByRole("dialog", { name: "Chat is saved" });
  expect(dialog).toHaveTextContent("Messages are saved with the game and appear in replays. Other players and apps in the room can read them.");
  expect(sendRoomMessage).not.toHaveBeenCalled();
  expect(createSettingsStore().getState().chatAcknowledged).toBe(false);
  await user.click(within(dialog).getByRole("button", { name: "Send" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(createSettingsStore().getState().chatAcknowledged).toBe(true);
  expect(sendRoomMessage).toHaveBeenCalledExactlyOnceWith(23, expect.any(Number), "Hello", undefined);
  expect(input).toHaveValue("");
  expect(button).toBeDisabled();
  expect(screen.getAllByRole("listitem")).toHaveLength(moves.length);
  await user.type(input, "Thanks{Enter}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(sendRoomMessage).toHaveBeenCalledTimes(2);
  view.unmount();

  const next = setup();
  renderWith(panel([], 24), next.services);
  await user.type(screen.getByRole("textbox"), "Hi{Enter}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(next.sendRoomMessage).toHaveBeenCalledExactlyOnceWith(24, expect.any(Number), "Hi", undefined);
});

it.each(["Not now", "Close", "Escape"])("keeps the draft and asks again after %s", async dismissal => {
  const { services, sendRoomMessage } = setup();
  const user = userEvent.setup();
  renderWith(panel([], 23), services);
  const input = screen.getByRole("textbox");
  await user.type(input, "Hello{Enter}");
  const dialog = screen.getByRole("dialog", { name: "Chat is saved" });
  if (dismissal === "Escape") await user.keyboard("{Escape}");
  else await user.click(within(dialog).getByRole("button", { name: dismissal }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(input).toHaveValue("Hello");
  expect(input).toHaveFocus();
  expect(createSettingsStore().getState().chatAcknowledged).toBe(false);
  await user.keyboard("{Enter}");
  expect(screen.getByRole("dialog")).toBeVisible();
  expect(sendRoomMessage).not.toHaveBeenCalled();
});

it("blocks both Send and Enter until this seat regains a message credit", async () => {
  vi.useFakeTimers();
  try {
    const { services, sendRoomMessage } = setup();
    services.settings.getState().set({ chatAcknowledged: true });
    renderWith(panel(messages.map(m => ({ ...m, timestamp_ms: Date.now() })), 23), services);
    const input = screen.getByRole("textbox");
    const button = screen.getByRole("button", { name: "Send" });
    fireEvent.change(input, { target: { value: "Second" } });
    expect(button).toBeEnabled();
    await act(async () => { fireEvent.click(button); });
    fireEvent.change(input, { target: { value: "Third" } });
    expect(button).toBeDisabled();
    fireEvent.submit(input.closest("form")!);
    expect(sendRoomMessage).toHaveBeenCalledTimes(1);
    act(() => vi.advanceTimersByTime(5_000));
    expect(button).toBeEnabled();
    await act(async () => { fireEvent.click(button); });
    expect(sendRoomMessage).toHaveBeenCalledTimes(2);
  } finally { vi.useRealTimers(); }
});

it("sends on Enter, keeps a failed draft and retries with the same ID, without making a move", async () => {
  const { services, sendRoomMessage } = setup();
  const user = userEvent.setup();
  services.settings.getState().set({ chatName: "River", chatAcknowledged: true });
  const view = renderWith(panel([], 23), services);
  const input = screen.getByRole("textbox", { name: "Message" });
  sendRoomMessage.mockRejectedValueOnce(new Error("offline"));
  await user.type(input, "Good game!{Enter}");
  expect(await screen.findByRole("status")).toHaveTextContent("try again");
  expect(input).toHaveValue("Good game!");
  await user.type(input, "{Enter}");
  expect(sendRoomMessage).toHaveBeenCalledWith(23, expect.any(Number), "Good game!", "River");
  expect(sendRoomMessage.mock.calls[0]).toEqual(sendRoomMessage.mock.calls[1]);
  expect(input).toHaveValue("");
  await user.click(input);
  await user.paste("🎴".repeat(201));
  await user.keyboard("{Enter}");
  expect(sendRoomMessage).toHaveBeenCalledTimes(2);
  expect(screen.getByRole("status")).toHaveTextContent("200");
  view.unmount();
  renderWith(panel([]), services);
  expect(screen.queryByRole("textbox")).toBeNull();
});

it("mutes only the opponent in this room, and the saved Chat switch hides incoming messages and typing", async () => {
  const { services } = setup();
  expect(services.settings.getState().chat).toBe(true);
  const named = entry(1, 2, "Ready");
  named.message.name = "River";
  const room = renderWith(panel([...messages, named], 12), services);
  expect(screen.getByText("River")).toHaveClass("text-accent");
  expect(screen.getByText("Ready").parentElement).toHaveTextContent(/^River · Ready$/);
  expect(screen.queryByText(/@River/)).toBeNull();
  expect(screen.getByText("Hi there")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Mute" }));
  expect(screen.queryByText("Hi there")).toBeNull();
  expect(screen.getByText("Hello")).toBeVisible();
  expect(screen.getByRole("textbox")).toBeVisible();
  room.unmount();
  renderWith(panel(messages, 13), services);
  expect(screen.getByText("Hi there")).toBeVisible();
  act(() => services.settings.getState().set({ chat: false }));
  expect(createSettingsStore().getState().chat).toBe(false);
  expect(screen.queryByText("Hi there")).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.getByText("Hello")).toBeVisible();
  expect(screen.getByText("Second move.")).toBeVisible();
});

it("renders replay messages in order with plain player text and only the listed program's HTTPS action", async () => {
  const { services, openProgramLink } = setup();
  const action = (id: number, url: string, program_id?: string) => ({
    ...entry(1, id, ""), program_id, message: { id, text: "Open <b>this</b> " + id, action: { label: "Link " + id, url } },
  });
  const url = "https://play.example.org/summary";
  renderWith(panel([...messages, action(2, url, "sample"), action(3, "https://badexample.org", "sample"),
    action(4, "https://example.org:8999", "sample"), action(5, "https://user@example.org", "sample"),
    action(6, "http://example.org", "sample"), action(7, url), action(8, url, "other")], 23, true), services);
  const link = await screen.findByRole("button", { name: "Link 2" });
  expect(screen.getAllByRole("button")).toEqual([link]);
  expect(link).toHaveClass("text-xs", "underline");
  expect(screen.getByText("You")).toHaveClass("text-accent");
  expect(screen.getAllByText("Player 2")[0]).toHaveClass("text-accent");
  expect(screen.getAllByText("From Example")[0]).toHaveClass("text-accent");
  const entries = within(screen.getByRole("region", { name: "Event log" })).getAllByRole("listitem");
  expect(entries[1]).toHaveTextContent("You · Hello");
  expect(entries[2]).toHaveTextContent("Player 2 · Hi there");
  expect(entries[3]).toHaveTextContent("From Example · Open <b>this</b> 2");
  expect(entries.at(-1)).toHaveTextContent("Second move.");
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(openProgramLink).not.toHaveBeenCalled();
  await userEvent.click(link);
  expect(openProgramLink).toHaveBeenCalledWith("sample", url);
});
