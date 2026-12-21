import { act, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { PlayStatus } from "./PlayStatus.tsx";

it("hides short pending flashes but keeps a genuine pending status visible", () => {
  vi.useFakeTimers();
  const view = render(<PlayStatus>Checking game versions…</PlayStatus>);
  expect(screen.queryByRole("status")).toBeNull();
  act(() => { vi.advanceTimersByTime(180); });
  expect(screen.getByRole("status")).toHaveTextContent("Checking game versions");
  view.unmount();
  vi.useRealTimers();
});

it("shows unavailable feedback immediately", () => {
  render(<PlayStatus state="unavailable">Couldn’t load game versions.</PlayStatus>);
  expect(screen.getByRole("status")).toHaveTextContent("Couldn’t load game versions.");
});
