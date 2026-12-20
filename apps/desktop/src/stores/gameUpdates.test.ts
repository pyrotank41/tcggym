import { expect, it, vi } from "vitest";
import { scheduleGameChecks } from "./updates.ts";

it("checks on launch and hourly, skips disabled checks, and recovers after an offline check", async () => {
  vi.useFakeTimers();
  let enabled = true;
  const check = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue("New game rules 0.2.0");
  const notice = vi.fn();
  const stop = scheduleGameChecks(check, () => enabled, notice);
  try {
    const hour = 3_600_000;
    await vi.advanceTimersByTimeAsync(hour - 1);
    expect(check).toHaveBeenCalledTimes(1);
    expect(notice).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(notice).toHaveBeenCalledWith("New game rules 0.2.0");
    enabled = false;
    await vi.advanceTimersByTimeAsync(hour * 2);
    expect(check).toHaveBeenCalledTimes(2);
  } finally {
    stop();
    vi.useRealTimers();
  }
});

it("checks on reconnect, resume and a sleep gap, without checking on normal focus or after cleanup", async () => {
  vi.useFakeTimers();
  let enabled = true;
  const check = vi.fn(async () => null);
  const stop = scheduleGameChecks(check, () => enabled, vi.fn());
  try {
    await vi.advanceTimersByTimeAsync(1);
    window.dispatchEvent(new Event("focus"));
    expect(check).toHaveBeenCalledTimes(1);
    window.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(1);
    document.dispatchEvent(new Event("resume"));
    await vi.advanceTimersByTimeAsync(1);
    expect(check).toHaveBeenCalledTimes(3);
    vi.setSystemTime(Date.now() + 180_000);
    await vi.advanceTimersByTimeAsync(15_000);
    expect(check).toHaveBeenCalledTimes(4);
    enabled = false;
    window.dispatchEvent(new Event("online"));
    document.dispatchEvent(new Event("resume"));
    expect(check).toHaveBeenCalledTimes(4);
    stop();
    enabled = true;
    window.dispatchEvent(new Event("online"));
    document.dispatchEvent(new Event("resume"));
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(check).toHaveBeenCalledTimes(4);
  } finally {
    stop();
    vi.useRealTimers();
  }
});

it("does not start overlapping checks or announce a result after automatic checks are disabled", async () => {
  vi.useFakeTimers();
  let enabled = true;
  let finish!: (result: string) => void;
  const check = vi.fn(() => new Promise<string>(resolve => { finish = resolve; }));
  const notify = vi.fn();
  const stop = scheduleGameChecks(check, () => enabled, notify);
  try {
    await vi.advanceTimersByTimeAsync(3_600_001);
    window.dispatchEvent(new Event("online"));
    expect(check).toHaveBeenCalledTimes(1);
    enabled = false;
    finish("New card list 1.1.0");
    await vi.advanceTimersByTimeAsync(1);
    expect(notify).not.toHaveBeenCalled();
  } finally {
    stop();
    vi.useRealTimers();
  }
});

it("retries an offline check if the connection comes back before the request fails", async () => {
  vi.useFakeTimers();
  let reject!: () => void;
  const check = vi.fn().mockImplementationOnce(() => new Promise((_resolve, fail) => { reject = fail; }))
    .mockResolvedValueOnce("New card list 1.1.0");
  const notify = vi.fn();
  const stop = scheduleGameChecks(check, () => true, notify);
  try {
    await vi.advanceTimersByTimeAsync(1);
    window.dispatchEvent(new Event("online"));
    expect(check).toHaveBeenCalledTimes(1);
    reject();
    await vi.advanceTimersByTimeAsync(1);
    expect(check).toHaveBeenCalledTimes(2);
    expect(notify).toHaveBeenCalledWith("New card list 1.1.0");
  } finally {
    stop();
    vi.useRealTimers();
  }
});
