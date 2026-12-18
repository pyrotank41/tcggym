import { expect, it, vi } from "vitest";
import { scheduleGameChecks } from "./updates.ts";

it("checks on launch and daily, skips disabled checks, and recovers after an offline day", async () => {
  vi.useFakeTimers();
  let enabled = true;
  const check = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue("New One Piece rules 0.2.0");
  const notice = vi.fn();
  const stop = scheduleGameChecks(check, () => enabled, notice);
  try {
    const day = 86_400_000;
    await vi.advanceTimersByTimeAsync(day - 1);
    expect(check).toHaveBeenCalledTimes(1);
    expect(notice).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(notice).toHaveBeenCalledWith("New One Piece rules 0.2.0");
    enabled = false;
    await vi.advanceTimersByTimeAsync(day * 2);
    expect(check).toHaveBeenCalledTimes(2);
  } finally {
    stop();
    vi.useRealTimers();
  }
});
