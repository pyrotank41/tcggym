import type { AppListing } from "./links.ts";

export type { AppListing };

/** What ships with TCGgym: always listed, marked Included, and the whole list when offline. */
export const BUNDLED_APPS: AppListing[] = [{
  id: "built-in",
  name: "Built-in opponent",
  maker: "TCGgym",
  games: ["any"],
  description: "Basic · comes with TCGgym. Good for learning the rules and testing how your deck draws. It won't play like a strong person.",
}];
export const isIncluded = (app: AppListing) => BUNDLED_APPS.some((b) => b.id === app.id);

/** Built-in first, then the tcggym.org directory (read and checked natively). Offline: built-in only. */
export async function loadApps(directory?: () => Promise<AppListing[]>): Promise<{ apps: AppListing[]; online: boolean }> {
  if (!directory) return { apps: BUNDLED_APPS, online: false };
  try {
    const listed = await directory();
    return { apps: [...BUNDLED_APPS, ...listed.filter((a) => !BUNDLED_APPS.some((b) => b.id === a.id))], online: true };
  } catch {
    return { apps: BUNDLED_APPS, online: false };
  }
}

/** Whether an app is shown for a filter ("all", or a game ID). */
export const showsFor = (app: AppListing, filter: string) => filter === "all" || app.games.includes(filter) || app.games.includes("any");
