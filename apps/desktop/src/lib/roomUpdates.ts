import type { EngineClient } from "@tcggym/engine-client";

export type SeatUpdate = NonNullable<Awaited<ReturnType<NonNullable<EngineClient["roomWait"]>>>>;

/**
 * One scheduling path for every live seat, including a lobby in the background.
 * The stream carries the same filtered view as a snapshot. An older
 * referee or a disconnected stream falls back to the usual polling cadence.
 */
export function nextRoomRead(client: Pick<EngineClient, "roomWait">, id: number,
  fallbackMs: number, read: (update?: SeatUpdate) => void, retrying = false) {
  let done = false;
  const start = performance.now();
  const run = (update?: SeatUpdate) => {
    if (done) return;
    done = true;
    read(update);
  };
  const push = !retrying && !!client.roomWait;
  // Keep a deadline independent of the native bridge, below the 5 s contact limit.
  let timer = setTimeout(run, push ? 3000 : fallbackMs);
  if (push) {
    const settle = (update: SeatUpdate | null) => {
      if (done) return;
      clearTimeout(timer);
      if (update) run(update);
      else timer = setTimeout(run, Math.max(0, fallbackMs - (performance.now() - start)));
    };
    client.roomWait!(id).then(settle, () => settle(null));
  }
  return () => { done = true; clearTimeout(timer); };
}
