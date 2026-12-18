import type { EngineClient, HubUpdate } from "@tcggym/engine-client";
import { clockAt, saveClock, type MatchClock } from "./matchTimer.ts";

// The only launch pointer is the slot we successfully wrote for this table.
// Never guess based on a timestamp, a review checkpoint or the newest save.
const key = "tcggym.interrupted.v1";
export function interrupted(): string | null {
  try {
    const id = localStorage.getItem(key);
    return id && /^auto-hub-[a-zA-Z0-9_-]{1,60}$/.test(id) ? id : null;
  } catch { return null; }
}

export function disarm(id: string) {
  try { if (interrupted() === id) localStorage.removeItem(key); } catch { /* No writable storage. */ }
}

type Source = {
  snapshot: HubUpdate | null; clock: MatchClock | null; allowUndo: boolean;
};

// Engine writes happen only at decision boundaries. Refresh the much smaller
// clock during long decisions, never serializing any observation or card data.
export function recoverySlot(client: EngineClient, source: () => Source, warn: (message: string) => void,
  note: (state: "saved" | "failed", update: HubUpdate) => void = () => undefined) {
  let saved: HubUpdate | null = null;
  let slot: string | null = null;
  let beat: ReturnType<typeof setInterval> | undefined;
  let generation = 0;
  function stamp() {
    const { snapshot, clock, allowUndo } = source();
    if (!slot || !snapshot || snapshot !== saved || !clock) return;
    if (!saveClock(slot, snapshot.pack_id, clockAt(clock, performance.now()), allowUndo)) {
      throw new Error("The match clock could not be saved.");
    }
  }
  function refresh() {
    try { stamp(); } catch { warn("The match clock could not be saved."); }
  }
  function arm(id: string, update: HubUpdate) {
    slot = id;
    saved = update;
    if (beat === undefined) {
      beat = setInterval(() => {
        if (source().clock?.since != null) refresh();
      }, 2000);
      window.addEventListener("pagehide", refresh);
    }
    stamp();
    localStorage.setItem(key, id);
  }
  function stop() {
    generation++;
    clearInterval(beat);
    beat = undefined;
    window.removeEventListener("pagehide", refresh);
    const id = slot;
    if (id) disarm(id);
    saved = null;
    slot = null;
    return id;
  }
  function restored(id: string, update: HubUpdate) {
    slot = id;
    if (id.startsWith("auto-hub-")) {
      try { arm(id, update); } catch { warn("The match clock could not be saved."); }
    }
  }
  async function persist(update: HubUpdate) {
    if (!client.saveRecovery || saved === update) return;
    const ticket = generation;
    try {
      const info = await client.saveRecovery(update.game_id);
      if (ticket !== generation || source().snapshot !== update) return;
      if (info.pack_id !== update.pack_id || !("handover" in update) && update.hub &&
          info.id !== "auto-hub-" + update.hub.match_id)
        throw new Error("Unexpected match identifier.");
      arm(info.id, update);
      note("saved", update);
    } catch (e) {
      if (ticket === generation) {
        note("failed", update);
        warn("Automatic recovery could not update. " + (e instanceof Error ? e.message : String(e)));
      }
    }
  }
  return { persist, refresh, restored, stop };
}
