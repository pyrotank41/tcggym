import type { GameSnapshot } from "@tcggym/engine-client";
import type { MatchClock } from "./matchTimer.ts";

export function canPause(s: GameSnapshot) {
  return s.status !== "over" && s.hub?.mode === "program";
}

// One checkpoint per intentional input, even if it submits several choices.
// The referee owns the save. Only compare the player's visible information.
export interface ActionCheckpoint {
  id: string;
  key: string | null;
  snapshot: GameSnapshot;
  clock: MatchClock;
  logLength: number;
}
