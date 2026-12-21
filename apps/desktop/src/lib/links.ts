import { version } from "../../package.json";

/**
 * Fixed web pages the app opens in the system browser. The native `open_link` command holds the same
 * list (`src-tauri/src/links.rs`); it also opens any tcggym.org page and the links of the Apps list it
 * last loaded, and refuses everything else.
 */
export const LINKS = {
  /** "Make your own": how a program connects to a seat. */
  developerGuide: "https://github.com/pyrotank41/tcggym/blob/main/docs/SEAT_API.md",
  /** A small working program to start from. */
  programExample: "https://github.com/pyrotank41/tcggym/blob/main/docs/PROGRAM_EXAMPLE.md",
  cardPictures: `https://github.com/pyrotank41/tcggym/blob/v${version}/docs/CARD_PICTURES.md`,
  website: "https://tcggym.org/",
} as const;

export type LinkName = keyof typeof LINKS;

/**
 * One entry of the Apps list (`https://tcggym.org/apps.json`, loaded by the native side). Names and
 * descriptions are the makers' own words. `games` holds game IDs (`onepiece`, `gin-rummy`) or `any`.
 */
export interface AppListing {
  id: string;
  name: string;
  maker: string;
  /** Optional ID from the room registry. */
  program?: string;
  min_app_version?: string;
  link_domains?: string[];
  /** Optional HTTPS page, opened only on a listed program domain. */
  terms_url?: string;
  homepage?: string;
  /** Optional directory icon hosted on tcggym.org. */
  icon_url?: string;
  games: string[];
  description: string;
  /** e.g. "Join the waitlist"; `link` opens with `openLink`. */
  action?: { label: string; link: string };
}

export function listedProgramPage(link: string, domains: string[] = []) {
  try {
    const url = new URL(link);
    return url.protocol === "https:" && !url.username && !url.password && !url.port &&
      domains.some(domain => url.hostname === domain.toLowerCase() || url.hostname.endsWith("." + domain.toLowerCase()));
  } catch { return false; }
}
