import type { OnlineHistoryEntry } from "@tcggym/engine-client";
import type { MatchEntry } from "../stores/profile.ts";

/**
 * Personal stats for the Stats tab, worked out from the games saved on this computer.
 *
 * Only games against another person or an app count (owner decision, 2026-12-18): Solo practice
 * (playing both sides) and games for two people on one computer are left out. The retired offline
 * "Ranked vs computer" games stay in, as games against the built-in opponent, so their history stays
 * readable. Old entries saved before modes existed were all played against the built-in opponent.
 */

/** The Stats tab's mode filter. Bounty and Quick match are online modes that aren't in this release. */
export type StatsMode = "all" | "bounty" | "quick" | "friends" | "apps";
export type StatsRange = "season" | "30d" | "all";
export interface StatsFilter {
  mode: StatsMode;
  /** A format id, or `"all"`. */
  format: string;
  range: StatsRange;
}
export const DEFAULT_FILTER: StatsFilter = { mode: "all", format: "all", range: "all" };

/** One counted game, from the player's side of the table. */
export interface StatsGame {
  id: string;
  date: number;
  mode: Exclude<StatsMode, "all">;
  format?: string;
  /** 1 win, 0 loss, 0.5 draw. */
  score: number;
  /** Unknown for entries saved before the player's seat was recorded. */
  myLeader?: string;
  theirLeader?: string;
  wentFirst?: boolean;
}

export const DAY_MS = 86_400_000;
/** A leader or matchup needs this many games before it can be "best" or "hardest". */
export const MIN_GAMES = 3;

const seat = (value: unknown) => value === 0 || value === 1 ? value : undefined;

/** The counted game for a saved match, or null when it doesn't count (Solo, same computer, other game). */
export function countedGame(entry: MatchEntry, game?: string): StatsGame | null {
  if (game !== undefined && entry.game !== game) return null;
  const mode = entry.mode as string | undefined;
  if (mode === "solo" || mode === "friend") return null;
  // "program" (built-in opponent; the profile store upgrades the older name when it loads),
  // "ranked" (retired, also vs the built-in opponent) or no mode at all (the oldest saves) are all
  // games against an app.
  if (mode !== undefined && mode !== "program" && mode !== "ranked") return null;
  if (typeof entry.date !== "number" || !Number.isFinite(entry.date)) return null;
  const score = entry.score === 1 || entry.score === 0 || entry.score === 0.5 ? entry.score : null;
  if (score === null) return null;
  const me = seat(entry.humanSeat);
  const first = seat(entry.firstSeat);
  const leaders = Array.isArray(entry.leaders) ? entry.leaders : [];
  const name = (value: unknown) => typeof value === "string" && value ? value : undefined;
  return {
    id: entry.id,
    date: entry.date,
    mode: "apps",
    format: name(entry.format),
    score,
    myLeader: me === undefined ? undefined : name(leaders[me]),
    theirLeader: me === undefined ? undefined : name(leaders[1 - me]),
    wentFirst: me === undefined || first === undefined ? undefined : first === me,
  };
}

export function countedGames(entries: MatchEntry[], game?: string): StatsGame[] {
  return entries.map(entry => countedGame(entry, game)).filter((g): g is StatsGame => g !== null);
}

/**
 * A finished online game from the account's history, or null for another game's room. The history
 * doesn't carry the format, the leaders or who went first, so those filters and columns skip it.
 * Rooms are joined by code today, so a game against a person is a Friends game.
 */
export function onlineGame(row: OnlineHistoryEntry, packId: string): StatsGame | null {
  if (row.pack !== packId || (row.result.winner === null && row.result.comparison === "No result")) return null;
  const date = Date.parse(row.finished_at);
  if (!Number.isFinite(date)) return null;
  const { winner } = row.result;
  return {
    id: `online:${row.code}`,
    date,
    mode: row.has_program_seat ? "apps" : "friends",
    score: winner === null ? 0.5 : winner === row.seat ? 1 : 0,
  };
}

/** Games that pass the filter. "This season" has no seasons yet, so it matches nothing. */
export function applyFilter(games: StatsGame[], filter: StatsFilter, now = Date.now()): StatsGame[] {
  if (filter.range === "season") return [];
  const since = filter.range === "30d" ? now - 30 * DAY_MS : -Infinity;
  return games.filter(g =>
    (filter.mode === "all" || g.mode === filter.mode) &&
    (filter.format === "all" || g.format === filter.format) &&
    g.date >= since);
}

/** Wins over games, as a whole percent; null with no games. A draw counts as a game, not a win. */
export function winRate(games: StatsGame[]): number | null {
  if (!games.length) return null;
  return Math.round(100 * games.filter(g => g.score === 1).length / games.length);
}

export interface LeaderRow {
  leader: string;
  games: number;
  winRate: number;
  first: number | null;
  second: number | null;
  lastPlayed: number;
}

export interface Matchup {
  leader: string;
  games: number;
  winRate: number;
}

export interface StatsSummary {
  games: number;
  wins: number;
  losses: number;
  draws: number;
  winRate: number | null;
  first: number | null;
  second: number | null;
  best: Matchup | null;
  hardest: Matchup | null;
  longestStreak: number;
  leaders: LeaderRow[];
}

function groupBy(games: StatsGame[], key: (g: StatsGame) => string | undefined) {
  const groups = new Map<string, StatsGame[]>();
  for (const g of games) {
    const k = key(g);
    if (k === undefined) continue;
    const list = groups.get(k);
    if (list) list.push(g); else groups.set(k, [g]);
  }
  return groups;
}

function ranked(groups: Map<string, StatsGame[]>): Matchup[] {
  return [...groups].filter(([, list]) => list.length >= MIN_GAMES)
    .map(([leader, list]) => ({ leader, games: list.length, winRate: winRate(list)! }));
}

export function summarize(games: StatsGame[]): StatsSummary {
  const wins = games.filter(g => g.score === 1).length;
  const draws = games.filter(g => g.score === 0.5).length;
  let longestStreak = 0;
  let streak = 0;
  for (const g of [...games].sort((a, b) => a.date - b.date)) {
    streak = g.score === 1 ? streak + 1 : 0;
    longestStreak = Math.max(longestStreak, streak);
  }
  // Ties go to more games played, then the name, so the pick is stable.
  const mine = ranked(groupBy(games, g => g.myLeader))
    .sort((a, b) => b.winRate - a.winRate || b.games - a.games || a.leader.localeCompare(b.leader));
  const theirs = ranked(groupBy(games, g => g.theirLeader))
    .sort((a, b) => a.winRate - b.winRate || b.games - a.games || a.leader.localeCompare(b.leader));
  const leaders = [...groupBy(games, g => g.myLeader)].map(([leader, list]) => ({
    leader,
    games: list.length,
    winRate: winRate(list)!,
    first: winRate(list.filter(g => g.wentFirst === true)),
    second: winRate(list.filter(g => g.wentFirst === false)),
    lastPlayed: Math.max(...list.map(g => g.date)),
  })).sort((a, b) => b.games - a.games || b.lastPlayed - a.lastPlayed || a.leader.localeCompare(b.leader));
  return {
    games: games.length,
    wins,
    losses: games.length - wins - draws,
    draws,
    winRate: winRate(games),
    first: winRate(games.filter(g => g.wentFirst === true)),
    second: winRate(games.filter(g => g.wentFirst === false)),
    best: mine[0] ?? null,
    hardest: theirs[0] ?? null,
    longestStreak,
    leaders,
  };
}

/** "today", "yesterday", "3 days ago", "2 weeks ago", or a date. */
export function lastPlayedText(date: number, now = Date.now()): string {
  const startOfDay = (t: number) => { const d = new Date(t); d.setHours(0, 0, 0, 0); return d.getTime(); };
  const days = Math.round((startOfDay(now) - startOfDay(date)) / DAY_MS);
  if (days <= 0) return "today";
  if (days === 1) return "yesterday";
  if (days < 7) return `${days} days ago`;
  if (days < 28) { const weeks = Math.floor(days / 7); return weeks === 1 ? "last week" : `${weeks} weeks ago`; }
  return new Date(date).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}
