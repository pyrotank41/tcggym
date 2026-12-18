import type { ListingLabel, ReplayListing, SaveInfo } from "@tcggym/engine-client";

const dayFormat = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });

/** "17 Dec 2026" from seconds since 1970, or nothing when the file has no time. */
export function listingDate(modified: number | null | undefined): string | null {
  return modified ? dayFormat.format(new Date(modified * 1000)) : null;
}

/** Deck ids such as "standard" say nothing to a player; a game with named decks still shows them. */
function decksText(decks: readonly string[]): string | null {
  const named = decks.filter((d) => d !== "standard");
  if (named.length < decks.length || named.length === 0) return null;
  return named.join(" vs ");
}

/**
 * The parts of a list row, in reading order: game name, who played, date, then the result (replays) or progress
 * (saves). Raw match identifiers, deck ids like "standard" and turn numbers are never part of it.
 */
export function listingParts(row: SaveInfo | ReplayListing, label: ListingLabel | undefined = row.label): string[] {
  const players = label ? label.players.join(" vs ") : decksText(row.decks);
  return [label?.game ?? null, players, listingDate(row.modified), label?.detail ?? null].filter((part): part is string => !!part);
}

export function listingText(row: SaveInfo | ReplayListing): string {
  const parts = listingParts(row);
  return parts.length ? parts.join(" · ") : "Saved match";
}
