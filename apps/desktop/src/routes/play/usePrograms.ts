import { canPlayOnline } from "../../stores/account.ts";
import { useEffect, useState } from "react";
import type { PackInfo } from "@tcggym/engine-client";
import { useAccount, useServices, useSettings } from "../../app/context.tsx";
import { loadApps, showsFor, type AppListing } from "../../lib/apps.ts";

export type Program = Pick<AppListing, "name" | "action" | "min_app_version" | "link_domains" | "terms_url" | "homepage" | "icon_url"> & { id: string; maker?: string };

/** Only the room registry establishes identity. The reviewed directory supplies labels and links. */
export function programsFor(ids: string[], apps: AppListing[], game: string, advanced: boolean): Program[] {
  return [...new Set(ids)].flatMap((id): Program[] => {
    const listings = apps.filter(app => app.program === id);
    const match = listings.find(app => showsFor(app, game));
    if (match) return [{ id, name: match.name, maker: match.maker, action: match.action, min_app_version: match.min_app_version, link_domains: match.link_domains, terms_url: match.terms_url, homepage: match.homepage, icon_url: match.icon_url }];
    return advanced && !listings.length ? [{ id, name: id }] : [];
  });
}

export function usePrograms(pack?: PackInfo, channel: "main" | "beta" | "all" = "all") {
  const { client, platform } = useServices();
  const advanced = useSettings(s => s.advanced);
  const owner = useAccount(s => canPlayOnline(s.status) ? s.status?.public_id : undefined);
  const enabled = !!(pack?.online_rooms && platform.native &&
    owner && client.enterRoom && client.roomPosition && client.registeredPrograms &&
    (import.meta.env.VITE_TCGGYM_ONLINE === "1" || (import.meta.env.DEV && advanced)));
  // Before a format is chosen, show the union once. At the opponent step only the
  // referee for that format can confirm availability, even if both have the same IDs.
  const lookup = channel === "all" && !pack?.formats?.some(f => f.beta) ? "main" : channel;
  const [directory, setDirectory] = useState<{ owner?: string; lookup: string; ids: string[]; apps: AppListing[] } | null>(null);
  useEffect(() => {
    if (!enabled) { setDirectory(null); return; }
    let active = true;
    const registry = (beta: boolean) => client.registeredPrograms!(beta).catch(() => []);
    const ids = lookup === "all" ? Promise.all([registry(false), registry(true)]).then(groups => groups.flat())
      : registry(lookup === "beta");
    void Promise.all([ids, loadApps(platform.appsDirectory)]).then(([ids, { apps }]) => {
      if (active) setDirectory({ owner, lookup, ids, apps });
    });
    return () => { active = false; };
  }, [enabled, owner, client, platform, lookup]);
  if (!enabled || !pack) return [];
  if (!directory || directory.owner !== owner || directory.lookup !== lookup) return null;
  return programsFor(directory.ids, directory.apps, pack.game, advanced && !client.sessionCatalog);
}
