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

// The native bridge rejects with the referee or account client's plain message.
export function roomFailure(error: unknown) {
  const text = (error instanceof Error ? error.message : String(error)).replace(/^Error: /, "")
    .replace(/ \(\d+ of \d+ confirmed\. Check the board before continuing\.\)$/, "");
  switch (text) {
    case "Room access denied or seat replaced.": return "This seat is open somewhere else.";
    case "Room unavailable or expired.":
    case "Room closed.":
    case "Session closed.":
    case "This session is no longer active.": return "This session has ended.";
    case "Can't reach online play right now. Check your connection. Offline play still works.":
    case "Cannot reach TCGgym accounts. Try again or play offline.":
    case "Online play is having trouble right now. Offline play still works.":
    case "Online play is busy right now. Try again in a minute.":
    case "Invalid room server reply.": return "retry";
    default: return null;
  }
}

export function lostSeat(error: unknown) {
  const failure = roomFailure(error);
  return failure === "retry" ? null : failure;
}

export const retryMs = 4000;

// Sleep and network changes do not always cause an offline/online event pair.
export function onRoomWake(read: () => void) {
  const visible = () => { if (!document.hidden) read(); };
  window.addEventListener("online", read);
  window.addEventListener("pageshow", read);
  document.addEventListener("visibilitychange", visible);
  return () => {
    window.removeEventListener("online", read);
    window.removeEventListener("pageshow", read);
    document.removeEventListener("visibilitychange", visible);
  };
}

// Native leaves are recorded locally before delivery. A missing seat or an
// unreachable older client must never keep the player on the board.
export async function leaveSeat<T>(request: Promise<T> | undefined) {
  return await waitForRoomReply(request, 1800).catch(() => undefined);
}

export async function waitForRoomReply<T>(request: Promise<T> | undefined, wait: number) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([request, new Promise<undefined>(resolve => { timer = setTimeout(() => resolve(undefined), wait); })]);
  } finally { clearTimeout(timer); }
}
