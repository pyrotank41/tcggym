import type { GameSnapshot, PackInfo } from "@tcggym/engine-client";
import type { MatchClock } from "./matchTimer.ts";

export const EXTRA_MS = 5 * 60000;
export type RoundState = {
  zero: number | null;
  lastLife: number | null;
  turn: number;
  crossedLimit?: boolean;
  // Seat order. No hand, deck or Life identities are needed for scoring.
  counts: number[][];
};
export type RoundResult = { winner: number | null; reason: string; cutoff: string };

export function readRound(value: RoundState | undefined): RoundState | undefined {
  if (!value || !Number.isSafeInteger(value.turn) || value.turn < 0 ||
      !(value.zero === null || (Number.isSafeInteger(value.zero) && value.zero >= 0 && value.zero <= value.turn)) ||
      ![null, 0, 1].includes(value.lastLife) || !Array.isArray(value.counts) || value.counts.length !== 2 ||
      !value.counts.every(row => Array.isArray(row) && row.length === 3 &&
        row.every(n => Number.isSafeInteger(n) && n >= 0))) return;
  return { ...value, crossedLimit: false };
}

// §5.2 of the English Tournament Rules Manual, single-game Swiss.
export function trackRound(clock: MatchClock, pack: PackInfo | null, s: GameSnapshot | null | undefined): MatchClock {
  if (clock.settings.mode !== "tournament" || pack?.game !== "onepiece" || !s || s.status === "over") return clock;
  const { turn, players } = s.observation.view;
  if (players.length !== 2) return clock;
  const prior = clock.round;
  const zero = prior?.zero ?? (clock.elapsed >= clock.settings.roundMinutes * 60000 ? prior?.turn ?? turn : null);
  if (prior?.crossedLimit) return clock;
  const zones = [pack.damage_zone ?? "life", pack.roles.library, pack.roles.board];
  const counts = [0, 1].map(seat => zones.map(name =>
    players.find(p => p.seat === seat)?.zones.find(z => z.name === name)?.count ?? 0));
  // The host can roll through Refresh/Draw before publishing another
  // decision. Undo the new active player's automatic draw for scoring.
  const crossedLimit = !!prior && turn > prior.turn && ((zero !== null && turn > zero + 3) ||
      clock.elapsed >= clock.settings.roundMinutes * 60000 + EXTRA_MS);
  if (crossedLimit) {
    const seat = s.observation.view.active;
    if (counts[seat]![1]! < prior.counts[seat]![1]! &&
        (!s.moves?.length || s.moves.some(m => m.from.seat === seat && m.from.zone === pack.roles.library &&
          m.to.zone === pack.roles.hand))) counts[seat]![1]!++;
  }
  let lastLife = prior?.lastLife ?? null;
  if (prior) {
    const removed = [0, 1].filter(i => counts[i]![0]! < prior.counts[i]![0]! ||
      s.moves?.some(m => m.from.seat === i && m.from.zone === zones[0] && m.to.zone !== zones[0]));
    if (removed.length) lastLife = removed.length === 1 ? removed[0]! : null;
  }
  return { ...clock, round: { zero, lastLife, counts, turn, crossedLimit } };
}

export function resultAtLimit(clock: MatchClock, s: GameSnapshot): RoundResult | null {
  const round = clock.round;
  if (!round || round.zero === null || s.status === "over") return null;
  const turnsDone = round.turn > round.zero + 3;
  const expired = clock.elapsed >= clock.settings.roundMinutes * 60000 + EXTRA_MS;
  if (!turnsDone && !round.crossedLimit && (!expired || s.observation.view.prompt || s.observation.pending.length)) return null;
  const cutoff = turnsDone ? "End of extra turn 3" : "Five minutes elapsed";
  const [left, right] = round.counts;
  for (const [i, name] of ["Life", "cards in deck", "Characters"].entries()) {
    const a = left![i]!, b = right![i]!;
    if (a !== b) return { winner: a > b ? 0 : 1, reason: name + " · " + Math.max(a, b) + " to " + Math.min(a, b), cutoff };
  }
  return { winner: round.lastLife, reason: round.lastLife !== null ? "Last to remove a Life card" : "No deciding tiebreak", cutoff };
}
