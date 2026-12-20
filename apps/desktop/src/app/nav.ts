/**
 * Shared names for the 0.3 screens: the game page's tabs and every way to play. The router,
 * the top bar and the play and stats screens all read these, so a tab or mode
 * is added in one place.
 */

/** Tabs on a game page, in bar order. The URL uses the id: `/hub?tab=decks`. */
export const HUB_TABS = ["play", "decks", "stats", "replays", "cards", "settings"] as const;
export type HubTab = (typeof HUB_TABS)[number];
export const HUB_TAB_LABEL: Record<HubTab, string> = {
  play: "Play", decks: "Decks", stats: "Stats", replays: "Replays", cards: "Cards", settings: "Game settings",
};
export const DEFAULT_HUB_TAB: HubTab = "play";

/** A tab from the URL; anything unknown opens Play. */
export function parseHubTab(value: unknown): HubTab {
  return HUB_TABS.includes(value as HubTab) ? value as HubTab : DEFAULT_HUB_TAB;
}

/** A fixed-deck game has no Decks tab, even when opened from an old link. */
export function availableTab(tab: HubTab, fixedDeck: boolean): HubTab {
  return fixedDeck && tab === "decks" ? "play" : tab;
}

/** Search params of `/hub`. The Play tab leaves `tab` out, so plain `/hub` links keep working. */
export interface HubSearch { tab?: HubTab }
export function hubSearch(search: Record<string, unknown>): HubSearch {
  const tab = parseHubTab(search.tab);
  return tab === DEFAULT_HUB_TAB ? {} : { tab };
}

/** Every way to play. The URL uses the id: `/play/builtin`. */
export const PLAY_MODES = ["bounty", "quick", "friend-online", "friend-local", "solo", "builtin", "app"] as const;
export type PlayModeId = (typeof PLAY_MODES)[number];
export const isPlayMode = (value: unknown): value is PlayModeId => PLAY_MODES.includes(value as PlayModeId);

export interface PlayModeInfo {
  title: string;
  subtitle: string;
  /** Needs a signed-in account (online play). */
  online: boolean;
}
export const PLAY_MODE_INFO: Record<PlayModeId, PlayModeInfo> = {
  bounty: { title: "Bounty", subtitle: "Online · ranked", online: true },
  quick: { title: "Quick match", subtitle: "Online · no bounty", online: true },
  "friend-online": { title: "Play a friend", subtitle: "Online room", online: true },
  "friend-local": { title: "Play a friend", subtitle: "On this computer", online: false },
  solo: { title: "Solo practice", subtitle: "You play both sides", online: false },
  builtin: { title: "Built-in opponent", subtitle: "Comes with TCGgym", online: false },
  app: { title: "App opponent", subtitle: "Play against an app you connect", online: false },
};

/** Pages that belong to one game: the game page (every tab) and its play screens. */
export function isGamePage(pathname: string): boolean {
  return pathname === "/room" || pathname === "/hub" || pathname.startsWith("/play/");
}
