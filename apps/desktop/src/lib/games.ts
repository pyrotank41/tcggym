import rulesFeed from "../../../../crates/tcggym-app/onepiece.json";
import rummy from "../../../../packs/gin-rummy/manifest.json";
import { currentBounty, type MatchEntry } from "../stores/profile.ts";

// Public labels for included packs, including their retained online versions.
// Never use a local folder's title in a public issue draft.
export const includedGames = [
  { id: rulesFeed.id, game: "onepiece", title: rulesFeed.title, feed: true },
  { id: rummy.pack_id, game: rummy.game, title: rummy.title, feed: false },
];
export const localOnly = "This game doesn't support online rooms yet. You can play it on this computer.";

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
