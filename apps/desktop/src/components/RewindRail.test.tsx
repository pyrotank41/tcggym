import { screen, render, fireEvent, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { it, expect, vi } from "vitest";
import { FakeClient, type GameSnapshot, type ReplayFrame, type RewindView } from "@tcggym/engine-client";
import { createServices } from "../app/context.tsx";
import { renderWith, testPlatform } from "../test/helpers.tsx";
import { RewindNotice, RewindRail, useRewind } from "./RewindRail.tsx";

const view: RewindView = {
  revision: 12, timeline: [3, 4, 9, 10], turn_starts: [3, 9, 12], remaining: 2, cooldown_ms: 0, pending: null,
};
const frame = { observation: { view: { viewer: 0, active: 0, turn: 3, phase: "main" } } } as ReplayFrame;

function show(state: RewindView, target = 4, loaded = true) {
  const rewindRoom = vi.fn(async () => {});
  const services = createServices(Object.assign(new FakeClient(), { rewindRoom }), testPlatform());
  const close = vi.fn();
  const select = vi.fn();
  renderWith(<RewindRail id={24} view={state} target={target} liveBoard={{ ...frame.observation.view, turn: 5 }} frame={loaded ? frame : undefined}
    close={close} failed={false} retry={vi.fn()} select={select} />, services);
  return { rewindRoom, close, select };
}

it("scrubs only through the seat timeline and proposes the selected revision explicitly", async () => {
  const { rewindRoom, select, close } = show(view);
  await userEvent.click(screen.getByRole("button", { name: "Next move" }));
  expect(select).toHaveBeenCalledWith(9);
  await userEvent.click(screen.getByRole("button", { name: "Previous move" }));
  expect(select).toHaveBeenCalledWith(3);
  expect(rewindRoom).not.toHaveBeenCalled();
  expect(screen.getByText("3 moves back")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Rewind to here" }));
  expect(rewindRoom).toHaveBeenCalledWith(24, { kind: "ask", target_revision: 4, revision: 12 });
  expect(close).not.toHaveBeenCalled();
});

it("opens on live play and exits without proposing", async () => {
  const { close, rewindRoom } = show(view, 12, false);
  expect(screen.getByRole("button", { name: "Rewind to here" })).toBeDisabled();
  await userEvent.keyboard("{Escape}");
  expect(close).toHaveBeenCalledOnce();
  expect(rewindRoom).not.toHaveBeenCalled();
});

const pending = { request: "current", mine: false, target_revision: 4, left_ms: 30000, description: "3 moves · Back to your turn 3, main phase." };
it.each([
  ["Accept", "accept"], ["Decline", "decline"], ["Decline and mute this game", "mute"], ["Cancel proposal", "cancel"],
])("sends %s only for the active proposal", async (name, kind) => {
  const { rewindRoom } = show({ ...view, pending: { ...pending, mine: kind === "cancel" } });
  expect(screen.getByText(/Both players may have seen cards/)).toBeVisible();
  expect(screen.getByText(/Clock paused/)).toBeVisible();
  await userEvent.keyboard("{Escape}");
  expect(rewindRoom).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name }));
  expect(rewindRoom).toHaveBeenCalledWith(24, { kind, request: "current" });
});

it("keeps decline available while the proposed position loads", () => {
  show({ ...view, pending }, 4, false);
  expect(screen.getByRole("button", { name: "Accept" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Decline" })).toBeEnabled();
});

it("keeps navigation available and blocks submission while the selected preview is loading", () => {
  show(view, 4, false);
  expect(screen.getByRole("button", { name: "Previous move" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "Next move" })).toBeEnabled();
  expect(screen.getByRole("slider")).toBeEnabled();
  expect(screen.getByRole("button", { name: "Rewind to here" })).toBeDisabled();
});

it("allows unlimited proposals when the shared limit is null", () => {
  show({ ...view, remaining: null });
  expect(screen.getByText(/Unlimited rewinds/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Rewind to here" })).toBeEnabled();
});

it.each([{ remaining: 0 }, { cooldown_ms: 6000 }])("respects the referee limits %o", limits => {
  show({ ...view, ...limits });
  expect(screen.getByRole("button", { name: "Rewind to here" })).toBeDisabled();
});

it("does not offer a target during opening choices", () => {
  show({ ...view, timeline: [] }, 12, false);
  expect(screen.getByText(/No earlier moves yet/)).toBeVisible();
  expect(screen.queryByRole("slider")).toBeNull();
});

const live = { game_id: 24, human_seat: 0, log: [], online: { rewind: true, revision: 12, take_back: view },
  observation: { view: { viewer: 0, turn: 6 } } } as unknown as GameSnapshot;

it("holds the last frame while scrubbing and never submits a stale target", async () => {
  const client = Object.assign(new FakeClient(), { rewindRoom: vi.fn(async () => {}) });
  const load = vi.spyOn(client, "replayFrame").mockImplementation(async (replay_id, step) => ({ ...frame, replay_id, step }));
  function Browser() {
    const rewind = useRewind(live);
    return <><button onClick={rewind.open}>Browse</button>
      <span>Turn {rewind.snapshot?.observation.view.turn}</span>{rewind.rail}</>;
  }
  renderWith(<Browser />, createServices(client, testPlatform()));
  await userEvent.click(screen.getByText("Browse"));
  const previous = screen.getByRole("button", { name: "Previous move" });
  await userEvent.click(previous);
  expect(await screen.findByText("Turn 3")).toBeVisible();
  load.mockImplementationOnce(() => new Promise(() => {}));
  await userEvent.click(previous);
  expect(screen.getByText("Turn 3")).toBeVisible();
  expect(screen.getByRole("button", { name: "Rewind to here" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Next move" })).toBeEnabled();
  await userEvent.keyboard("{Escape}");
  expect(screen.getByText("Turn 6")).toBeVisible();
  expect(client.rewindRoom).not.toHaveBeenCalled();
});

it("reports the actual result even if the program answered between polls", () => {
  const log = [{ seat: 1, text: "Rewind declined." }];
  const { rerender } = render(<RewindNotice live={{ ...live, log }} />);
  expect(screen.queryByRole("status")).toBeNull();
  const text = "Rewind accepted. Returned to the agreed position.";
  rerender(<RewindNotice live={{ ...live, log: [...log, { seat: 1, text: text + " Program: Practice." }] }} />);
  expect(screen.getByRole("status").textContent).toBe(text);
  rerender(<RewindNotice live={{ ...live, game_id: 25 }} />);
  expect(screen.queryByRole("status")).toBeNull();
});

it("jumps to the first visible move of adjacent turns without proposing", async () => {
  const { select, rewindRoom } = show({ ...view, turn_starts: [3, 9, 12] }, 10);
  await userEvent.click(screen.getByRole("button", { name: "Previous turn" }));
  expect(select).toHaveBeenLastCalledWith(3);
  await userEvent.click(screen.getByRole("button", { name: "Next turn" }));
  expect(select).toHaveBeenLastCalledWith(12);
  expect(rewindRoom).not.toHaveBeenCalled();
});

it("disables turn jumps at the ends but still allows moving inside the first turn", () => {
  show({ ...view, turn_starts: [3] }, 4);
  expect(screen.getByRole("button", { name: "Previous turn" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Next turn" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Previous move" })).toBeEnabled();
});

it("finds earlier turns on older referees using only this seat's supplied timeline", async () => {
  const client = Object.assign(new FakeClient(), { rewindRoom: vi.fn(async () => {}) });
  const lookup = vi.spyOn(client, "replayFrame").mockImplementation(async (replay_id, step) => {
    expect(view.timeline).toContain(step);
    return { ...frame, replay_id, step, observation: { ...frame.observation,
      view: { ...frame.observation.view, turn: step >= 9 ? 5 : 4 } } };
  });
  const legacy = { ...live, online: { ...live.online!, take_back: { ...view, turn_starts: undefined } } };
  function Browser() {
    const rewind = useRewind(legacy);
    return <><button onClick={rewind.open}>Browse</button>
      <output>Preview {rewind.snapshot?.observation.view.turn}</output>{rewind.rail}</>;
  }
  renderWith(<Browser />, createServices(client, testPlatform()));
  await userEvent.click(screen.getByText("Browse"));
  const back = await screen.findByRole("button", { name: "Previous turn" });
  await userEvent.click(back);
  expect(await screen.findByText("Preview 5")).toBeVisible();
  expect(screen.getByText("2 moves back")).toBeVisible();
  await userEvent.click(back);
  expect(await screen.findByText("Preview 4")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Next turn" }));
  expect(await screen.findByText("Preview 5")).toBeVisible();
  expect(lookup).toHaveBeenCalledWith(24, 9, 0);
  expect(client.rewindRoom).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Rewind to here" }));
  expect(client.rewindRoom).toHaveBeenCalledWith(24, { kind: "ask", target_revision: 9, revision: 12 });
});

it("gives every move its own stop and remembers a position across turn and log navigation", async () => {
  const rewindRoom = vi.fn(async () => {});
  const client = Object.assign(new FakeClient(), { rewindRoom });
  vi.spyOn(client, "replayFrame").mockImplementation(async (replay_id, step) => ({ ...frame, replay_id, step }));
  const timeline = Array.from({ length: 20 }, (_, i) => i + 1);
  const many = { ...live, online: { ...live.online!, revision: 21,
    take_back: { ...view, revision: 21, timeline, turn_starts: [1, 19] } } };
  function Browser() {
    const rewind = useRewind(many);
    return <><button onClick={rewind.open}>Browse</button>
      {rewind.navigation && <button onClick={() => rewind.navigation?.select(20)}>Jump log</button>}
      {rewind.rail}</>;
  }
  renderWith(<Browser />, createServices(client, testPlatform()));
  expect(screen.queryByRole("region", { name: "Rewind" })).toBeNull();
  await userEvent.click(screen.getByText("Browse"));
  await userEvent.click(screen.getByRole("button", { name: "Previous turn" }));
  const slider = screen.getByRole("slider");
  expect(slider).toHaveAttribute("max", "17");
  expect(document.querySelectorAll(".rewind-stops span")).toHaveLength(18);
  fireEvent.change(slider, { target: { value: "15" } });
  expect(slider).toHaveAttribute("aria-valuetext", "Move 16 of 18 · 5 moves back");
  await userEvent.click(screen.getByText("Jump log"));
  expect(slider).toHaveAttribute("aria-valuetext", "Move 2 of 3 · 1 move back");
  await waitFor(() => expect(screen.getByRole("button", { name: "Previous turn" })).toBeEnabled());
  await userEvent.click(screen.getByRole("button", { name: "Previous turn" }));
  await waitFor(() => expect(screen.getByRole("combobox", { name: "Turn" })).toBeEnabled());
  expect(slider).toHaveValue("15");
  await userEvent.selectOptions(screen.getByRole("combobox", { name: "Turn" }), "1");
  expect(slider).toHaveValue("1");
  expect(rewindRoom).not.toHaveBeenCalled();
});
