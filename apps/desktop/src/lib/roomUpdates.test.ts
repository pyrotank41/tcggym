import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { nextRoomRead, type SeatUpdate } from "./roomUpdates.ts";

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

it("reads the authorized seat once on a wakeup and ignores a late event after leaving", async () => {
  const read = vi.fn();
  const update = { lobby: { started: false } } as SeatUpdate;
  const roomWait = vi.fn(async () => update);
  nextRoomRead({ roomWait }, 71, 750, read);
  nextRoomRead({ roomWait }, 72, 750, read)();
  await vi.advanceTimersByTimeAsync(0);
  expect(roomWait).toHaveBeenCalledWith(71);
  expect(read).toHaveBeenCalledWith(update);
  expect(read).toHaveBeenCalledTimes(1);
  await vi.advanceTimersByTimeAsync(4000);
  expect(read).toHaveBeenCalledTimes(1);
});

it("keeps old clients, failed connections and unsupported referees on their usual schedule", async () => {
  const read = vi.fn();
  for (const client of [{}, { roomWait: async () => null }, { roomWait: async () => { throw Error(); } }])
    nextRoomRead(client, 4, 750, read);
  await vi.advanceTimersByTimeAsync(749);
  expect(read).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(read).toHaveBeenCalledTimes(3);
});

it("bounds a stalled stream, skips it during reconnect, and never repeats a timed out read", async () => {
  const read = vi.fn();
  let finish!: (ok: SeatUpdate) => void;
  const roomWait = vi.fn(() => new Promise<SeatUpdate>(resolve => { finish = resolve; }));
  nextRoomRead({ roomWait }, 1, 750, read);
  nextRoomRead({ roomWait }, 2, 4000, read, true);
  await vi.advanceTimersByTimeAsync(3000);
  expect(read).toHaveBeenCalledTimes(1);
  finish({});
  await vi.advanceTimersByTimeAsync(1000);
  expect(read).toHaveBeenCalledTimes(2);
  expect(roomWait).toHaveBeenCalledTimes(1);
});
