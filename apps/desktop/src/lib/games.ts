import { currentBounty, type MatchEntry } from "../stores/profile.ts";

/**
 * What the top bar shows for the bounty pill while online bounty doesn't exist yet:
 * - "soon": the designed pill, disabled, labelled Coming soon, with no number;
 * - "hidden": no pill at all;
 * - "local": today's offline bounty against the built-in opponent, linking to Stats.
 * Change this one line when the owner decides.
 */
export const BOUNTY_PILL: "soon" | "hidden" | "local" = "soon";

/** Per-game facts the shell needs, keyed by `PackInfo.game`. A game without a bounty has no entry. */
export interface GameBounty {
  /** The game's own currency sign. */
  currency: string;
  /** Full name for screen readers and the tooltip. */
  label: string;
}
export const GAME_BOUNTY: Readonly<Record<string, GameBounty>> = {
  onepiece: { currency: "฿", label: "One Piece bounty" },
};

export function gameBounty(game: string | undefined): GameBounty | undefined {
  return game ? GAME_BOUNTY[game] : undefined;
}

/** The number to show in "local" mode. Online bounty will replace this. */
export function pillValue(matches: MatchEntry[], game: string): number {
  return currentBounty(matches, game);
}
