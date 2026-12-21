import { localOptions } from "./localStorageUpgrade.ts";
import type { RoomTimer } from "@tcggym/engine-client";
import { readRound, type RoundState } from "./round.ts";
// Practice and chess remain readable for games saved before 0.1.40.
export type TimerMode = "off" | "practice" | "tournament" | "chess";
export type TimerSettings = { mode: TimerMode; roundMinutes: number; playerMinutes: number };
export const defaultTimer: TimerSettings = { mode: "practice", roundMinutes: 30, playerMinutes: 17.5 };

// Keep the referee's preset IDs stable across saved games and online sessions.
export const roundLabels = { store: "35 min + 5 min extra", championship: "30 min + 5 min extra" };

export type RoundSetup = { preset: "off" | "store" | "championship" | "custom"; minutes: string };
export function roundSetup(friend: boolean): RoundSetup {
  return { preset: friend ? "store" : "off", minutes: "30" };
}
export function roundSettings({ preset, minutes }: RoundSetup): TimerSettings | null {
  if (preset === "off") return { ...defaultTimer, mode: "off" };
  const length = preset === "custom" ? Number(minutes) : preset === "store" ? 35 : 30;
  if (!Number.isInteger(length) || length < 1 || length > 180) return null;
  return { ...defaultTimer, mode: "tournament", roundMinutes: length };
}
export function roomMinutes(timer: RoomTimer | undefined) {
  switch (timer?.preset) {
    case "store": return 35;
    case "championship": return 30;
    case "custom": return timer.minutes;
    default: return 0;
  }
}

export function readTimer(value?: Partial<TimerSettings> | null): TimerSettings {
  const minutes = (v: unknown, fallback: number, step = 1) =>
    typeof v === "number" && Number.isInteger(v / step) && v >= 1 && v <= 180 ? v : fallback;
  return {
    mode: value?.mode === "off" || value?.mode === "tournament" || value?.mode === "chess" ? value.mode : "practice",
    roundMinutes: minutes(value?.roundMinutes, defaultTimer.roundMinutes),
    playerMinutes: minutes(value?.playerMinutes, defaultTimer.playerMinutes, 0.5),
  };
}

// A checkpoint, never a ticking counter. The shared clock runs through normal
// processing. Only the person being asked (including responses) spends seat time.
export interface MatchClock {
  settings: TimerSettings;
  steps: readonly number[];
  round?: RoundState | undefined;
  elapsed: number;
  spent: [number, number];
  since: number | null;
  seat: number | null;
}

export function freshClock(settings: TimerSettings): MatchClock {
  return { settings: readTimer(settings), steps: [], elapsed: 0, spent: [0, 0], since: null, seat: null };
}

export function clockAt(clock: MatchClock, now: number, running = false, seat: number | null = null): MatchClock {
  const delta = clock.since === null ? 0 : Math.max(0, now - clock.since);
  const spent: [number, number] = [...clock.spent];
  if (clock.seat === 0 || clock.seat === 1) spent[clock.seat] += delta;
  return { ...clock, elapsed: clock.elapsed + delta, spent, since: running ? now : null, seat: running ? seat : null };
}

export function clockText(ms: number, remaining = false) {
  const seconds = Math.max(0, remaining ? Math.ceil(ms / 1000) : Math.floor(ms / 1000));
  const pad = (n: number) => String(n).padStart(2, "0");
  return pad(Math.floor(seconds / 60)) + ":" + pad(seconds % 60);
}

export function urgency(remaining: number) {
  if (remaining <= 0) return "expired";
  if (remaining <= 60000) return "critical";
  if (remaining <= 300000) return "warning";
  return undefined;
}

const key = (id: string) => "tcggym.timer.save." + id;

// Match saves keep a local companion record. Never persist a process timestamp.
export function saveClock(id: string, pack: string, clock: MatchClock, allowUndo = false) {
  const { settings, elapsed, spent } = clock;
  try {
    localStorage.setItem(key(id), JSON.stringify({ pack, settings, elapsed, spent, allowUndo, steps: clock.steps, round: clock.round }));
    return true;
  } catch { return false; }
}

export function reviewSave(id: string, pack: string) {
  try {
    const saved = JSON.parse(localStorage.getItem(key(id)) ?? "null");
    return saved?.pack === pack && localOptions(saved).allowUndo === true;
  } catch { /* Keep old manual saves out of review mode. */ }
  return null;
}

export function forgetClock(id: string) {
  try { localStorage.removeItem(key(id)); } catch { /* Storage may be unavailable. */ }
}

export function restoreClock(id: string, pack: string, fallback: TimerSettings): MatchClock {
  try {
    const saved = JSON.parse(localStorage.getItem(key(id)) ?? "null");
    if (saved?.pack === pack && Number.isFinite(saved.elapsed) && saved.elapsed >= 0 &&
        Array.isArray(saved.spent) && saved.spent.length === 2 &&
        saved.spent.every((n: number) => Number.isFinite(n) && n >= 0 && n <= saved.elapsed)) {
      return { ...freshClock(saved.settings), elapsed: saved.elapsed, spent: saved.spent, steps: readSteps(saved.steps, saved.elapsed), round: readRound(saved.round) };
    }
  } catch { /* Older or external saves can start a fresh clock. */ }
  return freshClock(fallback);
}

function readSteps(value: unknown, max: number): number[] {
  if (!Array.isArray(value) || !value.every((n, i) =>
    Number.isSafeInteger(n) && n >= 0 && n <= max && (!i || n >= value[i - 1]))) return [];
  return value;
}

// Keep elapsed milliseconds on this Mac. Never attach timing to imported
// replays, or guess the positions of missing steps from an older save.
export function saveReplayTimes(id: string, pack: string, steps: readonly number[]) {
  try {
    localStorage.setItem("tcggym.timer.replay." + id, JSON.stringify({ pack, steps }));
  } catch { /* A full disk must not prevent the match replay. */ }
}

export function replayTimes(id: string, pack: string, count: number): number[] {
  try {
    const data = JSON.parse(localStorage.getItem("tcggym.timer.replay." + id) ?? "null");
    if (data?.pack === pack && data.steps?.length === count)
      return readSteps(data.steps, Number.MAX_SAFE_INTEGER);
  } catch { /* Optional local timing data. */ }
  return [];
}
