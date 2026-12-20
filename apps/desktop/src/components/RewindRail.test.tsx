import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { it, expect, vi } from "vitest";
import { FakeClient, type ReplayFrame, type RewindView } from "@tcggym/engine-client";
import { createServices } from "../app/context.tsx";
import { renderWith, testPlatform } from "../test/helpers.tsx";
import { RewindRail } from "./RewindRail.tsx";

const view: RewindView = {
  revision: 12, timeline: [3, 4, 9, 10], remaining: 2, cooldown_ms: 0, pending: null,
};
const frame = { observation: { view: { viewer: 0, active: 0, turn: 3, phase: "main" } } } as ReplayFrame;

function show(state: RewindView, target = 4, loaded = true) {
  const rewindRoom = vi.fn(async () => {});
  const services = createServices(Object.assign(new FakeClient(), { rewindRoom }), testPlatform());
  const close = vi.fn();
  const select = vi.fn();
  renderWith(<RewindRail id={24} view={state} target={target} frame={loaded ? frame : undefined}
    close={close} failed={false} retry={vi.fn()} select={select} />, services);
  return { rewindRoom, close, select };
}

it("scrubs only through the seat timeline and proposes the selected revision explicitly", async () => {
  const { rewindRoom, select } = show(view);
  await userEvent.click(screen.getByRole("button", { name: "Next move" }));
  expect(select).toHaveBeenCalledWith(9);
  await userEvent.click(screen.getByRole("button", { name: "Previous move" }));
  expect(select).toHaveBeenCalledWith(3);
  expect(rewindRoom).not.toHaveBeenCalled();
  expect(screen.getByText("3 moves back")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Rewind to here" }));
  expect(rewindRoom).toHaveBeenCalledWith(24, { kind: "ask", target_revision: 4, revision: 12 });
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
