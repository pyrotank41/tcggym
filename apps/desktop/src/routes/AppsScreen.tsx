import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useServices } from "../app/context.tsx";
import { Button, Page } from "../components/Ui.tsx";
import { isIncluded, loadApps, showsFor, type AppListing } from "../lib/apps.ts";
import { LINKS } from "../lib/links.ts";

export interface AppsSearch {
  /** Where Back goes: the game page or Home. */
  from?: "hub";
  /** The game the filter starts on. */
  game?: "onepiece" | "gin-rummy";
}
export function appsSearch(search: Record<string, unknown>): AppsSearch {
  return {
    ...(search.from === "hub" ? { from: "hub" as const } : {}),
    ...(search.game === "onepiece" || search.game === "gin-rummy" ? { game: search.game } : {}),
  };
}

const GAME_NAME: Record<string, string> = { onepiece: "One Piece", "gin-rummy": "Gin Rummy", any: "Any game" };
type Filter = "all" | "onepiece" | "gin-rummy";

/** The Apps page: opponents and tools for your games, from the tcggym.org directory. */
export function AppsScreen({ search }: { search: AppsSearch }) {
  const nav = useNavigate();
  const { platform } = useServices();
  const [filter, setFilter] = useState<Filter>(search.game ?? "all");
  const [apps, setApps] = useState<AppListing[] | null>(null);
  const [online, setOnline] = useState(true);
  useEffect(() => {
    let live = true;
    void loadApps(platform.appsDirectory).then((r) => { if (live) { setApps(r.apps); setOnline(r.online); } });
    return () => { live = false; };
  }, [platform]);
  const shown = (apps ?? []).filter((a) => showsFor(a, filter));
  const back = search.from === "hub" ? <Button onClick={() => nav({ to: "/hub" })}>Back to the game</Button> :
    <Button onClick={() => nav({ to: "/" })}>Back to Home</Button>;
  return <Page title="Apps" actions={back}>
    <label className="flex items-center gap-3 text-sm">Show apps for
      <select className="hub-field" value={filter} onChange={(e) => setFilter(e.target.value as Filter)}>
        <option value="all">All games</option>
        <option value="onepiece">One Piece</option>
        <option value="gin-rummy">Gin Rummy</option>
      </select>
    </label>
    {!apps ? <p role="status" className="text-muted">Loading apps…</p> : <ul className="apps-list">
      {shown.map((app) => <li key={app.id} className="app-listing">
        <div className="min-w-0 flex-1">
          <h2>{app.name} {app.games.map((g) => <span key={g} className="app-tag">{GAME_NAME[g] ?? g}</span>)}</h2>
          <p className="text-sm text-muted">By {app.maker}</p>
          <p className="mt-1 text-sm">{isIncluded(app) ? app.description : <q>{app.description}</q>}</p>
        </div>
        {isIncluded(app) ? <span className="app-included">Included</span> : app.action &&
          <Button kind="primary" disabled={!platform.openLink} onClick={() => void platform.openLink?.(app.action!.link).catch(() => {})}>{app.action.label}</Button>}
      </li>)}
    </ul>}
    {apps && !online && <p className="text-xs text-muted">Couldn't reach tcggym.org, so only the apps that come with TCGgym are listed.</p>}
    <section className="app-listing app-make">
      <div className="flex-1">
        <h2>Make your own</h2>
        <p className="text-sm text-muted">Connect your own program to a seat and play it against people or other programs.</p>
      </div>
      <Button disabled={!platform.openLink} onClick={() => void platform.openLink?.(LINKS.developerGuide).catch(() => {})}>Developer guide</Button>
    </section>
    <p className="text-xs text-muted">Outside apps are made by others and described in their makers' words.</p>
  </Page>;
}
