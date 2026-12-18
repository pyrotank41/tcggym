import { act, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { defaultTimer, freshClock, roundSetup, roundSettings } from "../lib/matchTimer.ts";
import { createSettingsStore } from "../stores/settings.ts";
import { renderWith } from "../test/helpers.tsx";
import { MatchTimer, TimerSettingsPanel } from "./MatchTimer.tsx";

afterEach(() => { vi.useRealTimers(); localStorage.clear(); });

it("defaults by opponent and keeps Off free of ticking readouts", () => {
  vi.useFakeTimers();
  const program = roundSetup(false);
  expect(roundSettings(roundSetup(true))).toMatchObject({ mode: "tournament", roundMinutes: 35 });
  expect(roundSettings(program)?.mode).toBe("off");
  const { services } = renderWith(<><TimerSettingsPanel setup={program} program onChange={vi.fn()} /><MatchTimer turn={3} /></>);
  expect(screen.getByRole("button", { name: "Off" })).toHaveAttribute("aria-pressed", "true");
  act(() => services.game.setState({ clock: { ...freshClock(roundSettings(program)!), since: performance.now() } }));
  expect(screen.getByText("Turn 3")).toBeInTheDocument();
  expect(screen.queryByRole("timer")).toBeNull();
  expect(vi.getTimerCount()).toBe(0);
});

it("updates the warning at zero and cleans up its timeout", () => {
  vi.useFakeTimers();
  const { services, unmount } = renderWith(<MatchTimer turn={3} />);
  const clock = freshClock({ ...defaultTimer, mode: "tournament", roundMinutes: 1 });
  act(() => services.game.setState({ clock: { ...clock, since: performance.now(), seat: 0, elapsed: 59000 } }));
  const time = screen.getByRole("timer", { name: "Round time left" });
  expect(time).toHaveTextContent("00:01");
  expect(time).toHaveAttribute("data-urgency", "critical");
  act(() => { vi.advanceTimersByTime(1002); });
  expect(time).toHaveTextContent("00:00");
  expect(screen.getByRole("status")).toHaveTextContent("Time is up");
  expect(screen.getByRole("timer", { name: "You · Decision time" })).toHaveTextContent("00:01");
  unmount();
  expect(vi.getTimerCount()).toBe(0);
});

it("keeps Program and human times in the right order for a second-seat player", async () => {
  const { services } = renderWith(<MatchTimer turn={4} />);
  const snapshot = await services.client.startGame({ pack_id: "fake-pack", decks: ["ash","moss"], human_seat: 1 });
  const clock = freshClock({ ...defaultTimer, mode: "chess" });
  act(() => services.game.setState({ snapshot, clock: { ...clock, spent: [42000, 1050000] } }));
  expect(screen.getByRole("timer", { name: "Opponent · Time left" })).toHaveTextContent("16:48");
  expect(screen.getByRole("status")).toHaveTextContent("You · Time is up");
  act(() => services.game.setState({ snapshot: { ...snapshot, status: "over" } }));
  expect(screen.getByRole("timer", { name: "You · Decision time" })).toHaveTextContent("17:30");
  expect(screen.queryByRole("status")).toBeNull();
});

it("marks the last two and a half minutes of the 17:30 preset without stopping play", () => {
  const { services } = renderWith(<MatchTimer turn={8} />);
  const clock = freshClock({ ...defaultTimer, mode: "chess" });
  const setTime = (ms: number) => act(() => services.game.setState({ clock: { ...clock, spent: [ms, 0] } }));
  setTime(0);
  const mine = screen.getByRole("timer", { name: "You · Time left" });
  expect(mine).toHaveTextContent("17:30");
  setTime(899999);
  expect(screen.queryByRole("status")).toBeNull();
  setTime(900000);
  expect(mine).toHaveTextContent("02:30");
  expect(screen.getByRole("status")).toHaveTextContent("You · Overtime");
  setTime(1050000);
  expect(screen.getByRole("status")).toHaveTextContent("You · Time is up");
});

it("updates the previous default once, while keeping new half-minute choices", () => {
  localStorage.setItem("tcggym.settings", JSON.stringify({ timer: { mode: "chess", playerMinutes: 15 } }));
  const settings = createSettingsStore().getState();
  expect(settings.timer.playerMinutes).toBe(17.5);
  for (const playerMinutes of [15, 19.5]) {
    settings.set({ timer: { ...settings.timer, playerMinutes } });
    expect(createSettingsStore().getState().timer.playerMinutes).toBe(playerMinutes);
  }
});

it("shows the referee's time for both seats and stays paused between polls", async () => {
  const { services } = renderWith(<MatchTimer turn={4} />);
  const snapshot = await services.client.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 1 });
  vi.useFakeTimers();
  const online = { revision: 4, clock: {
    timer: { preset: "store" as const }, spent_ms: [20000, 40000] as [number, number], elapsed_ms: 60000,
    grace_ms: [90000, 80000], paused: true, overtime_turn: null,
  } };
  act(() => services.game.setState({ snapshot: { ...snapshot, online }, clock: null }));
  act(() => { vi.advanceTimersByTime(10000); });
  expect(screen.getByRole("timer", { name: "Round time left" })).toHaveTextContent("34:00");
  expect(screen.getByRole("timer", { name: "Opponent · Decision time" })).toHaveTextContent("00:20");
  expect(screen.getByRole("timer", { name: "You · Decision time" })).toHaveTextContent("00:40");
  expect(screen.getByRole("status")).toHaveTextContent("Paused · Reconnecting");
  expect(services.game.getState().roundResult).toBeNull();
});

it("counts the running seat between referee checks, within the contact window and the round", async () => {
  const { services } = renderWith(<MatchTimer turn={4} />);
  const snapshot = await services.client.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 1 });
  vi.useFakeTimers();
  const view = { ...snapshot.observation.view, decision_maker: 1 };
  const check = (elapsed_ms: number, spent: number) => act(() => services.game.setState({ clock: null, snapshot: {
    ...snapshot, observation: { ...snapshot.observation, view }, online: { revision: 4, clock: {
      timer: { preset: "store" as const }, spent_ms: [20000, spent] as [number, number], elapsed_ms,
      grace_ms: [90000, 90000], paused: false, overtime_turn: null,
    } },
  } }));
  const round = () => screen.getByRole("timer", { name: "Round time left" });
  const mine = () => screen.getByRole("timer", { name: "You · Decision time" });
  check(60000, 40000);
  act(() => { vi.advanceTimersByTime(2000); });
  expect(round()).toHaveTextContent("33:58");
  expect(mine()).toHaveTextContent("00:42");
  expect(screen.getByRole("timer", { name: "Opponent · Decision time" })).toHaveTextContent("00:20");
  act(() => { vi.advanceTimersByTime(10000); });
  expect(round()).toHaveTextContent("33:55");
  expect(mine()).toHaveTextContent("00:45");
  // A new checkpoint replaces the estimate.
  check(61000, 41000);
  expect(round()).toHaveTextContent("33:59");
  // Only the referee starts overtime or says time is up.
  check(35 * 60000 - 1000, 41000);
  act(() => { vi.advanceTimersByTime(4000); });
  expect(screen.queryByText("Time is up")).toBeNull();
  expect(services.game.getState().roundResult).toBeNull();
});
