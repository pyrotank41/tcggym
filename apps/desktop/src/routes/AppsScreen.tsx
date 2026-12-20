import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useServices } from "../app/context.tsx";
import { AppHomepage } from "../components/AppHomepage.tsx";
import { Button } from "../components/Ui.tsx";
import { isIncluded, loadApps, showsFor, type AppListing } from "../lib/apps.ts";
import { includedGames } from "../lib/games.ts";
import { LINKS } from "../lib/links.ts";

export interface AppsSearch {
  /** Where Back goes: the game page or Home. */
  from?: "hub";
  /** The game the filter starts on. */
  game?: string;
}
export function appsSearch(search: Record<string, unknown>): AppsSearch {
  return {
    ...(search.from === "hub" ? { from: "hub" as const } : {}),
    ...(typeof search.game === "string" && /^[a-z0-9-]{1,40}$/.test(search.game) ? { game: search.game } : {}),
  };
}

const gameName = (id: string) => id === "any" ? "Any game" : includedGames.find(g => g.game === id)?.title ?? id;

/** The Apps page: opponents and tools for your games, from the tcggym.org directory. */
export function AppsScreen({ search }: { search: AppsSearch }) {
  const nav = useNavigate();
  const { platform } = useServices();
  const [filter, setFilter] = useState<string>(search.game ?? "all");
  const [apps, setApps] = useState<AppListing[] | null>(null);
  const [linkError, setLinkError] = useState(false);
  const open = async (url: string) => {
    setLinkError(false);
    try { await platform.openLink?.(url); } catch { setLinkError(true); }
  };
  const [online, setOnline] = useState(true);
  useEffect(() => {
    let live = true;
    void loadApps(platform.appsDirectory).then((r) => { if (live) { setApps(r.apps); setOnline(r.online); } });
    return () => { live = false; };
  }, [platform]);
  const filters = new Set(["all", ...includedGames.map(g => g.game), ...(apps ?? []).flatMap(a => a.games)]);
  if (search.game) filters.add(search.game);
  filters.delete("any");
  const shown = (apps ?? []).filter((a) => showsFor(a, filter));
  const fromGame = search.from === "hub";
  return <main className="gym-page apps-page">
    <button className="gym-back" aria-label={fromGame ? "Back to the game" : "Back to Home"}
      onClick={() => nav({ to: fromGame ? "/hub" : "/" })}>← {fromGame ? gameName(search.game ?? "Game") : "Home"}</button>
    <h1>Apps that work with TCGgym</h1>
    <p className="gym-sub">Separate apps made by others, reviewed before they're listed. They connect as a player and only see what a player could see.</p>
    <div className="app-filter" role="group" aria-label="Show apps for">
      <span className="gym-sub">Show apps for</span>
      {[...filters].map(id => <button key={id} type="button"
        aria-pressed={filter === id} onClick={() => setFilter(id)}>{id === "all" ? "All games" : gameName(id)}</button>)}
    </div>
    {!apps ? <p role="status" className="text-muted">Loading apps…</p> : <ul className="apps-list">
      {shown.map((app) => <li key={app.id} className="app-listing">
        <span aria-hidden="true" className={isIncluded(app) ? "app-logo included" : "app-logo"}>{isIncluded(app) ? "T" : app.name.slice(0, 1)}</span>
        <div className="min-w-0 flex-1">
          <h2>{app.name} {app.games.map((g) => <span key={g} className={g === "any" ? "app-tag" : "app-tag for-game"}>{gameName(g)}</span>)}</h2>
          <p className="gym-sub">by {app.maker} · {isIncluded(app) ? app.description : <q>{app.description}</q>}<AppHomepage app={app} /></p>
        </div>
        {isIncluded(app) ? <span className="app-included">Included</span> : app.action &&
          <Button kind="primary" disabled={!platform.openLink} onClick={() => void open(app.action!.link)}>{app.action.label}</Button>}
      </li>)}
    </ul>}
    {apps && !online && <p className="text-xs text-muted">Couldn't reach tcggym.org, so only the apps that come with TCGgym are listed.</p>}
    <section className="app-listing app-make">
      <span className="app-logo more" aria-hidden="true">&lt;/&gt;</span>
      <div className="flex-1">
        <h2>Make your own</h2>
        <p className="gym-sub">Connect your own program to a seat and play it against people or other programs.</p>
      </div>
      <Button disabled={!platform.openLink} onClick={() => void open(LINKS.developerGuide)}>Developer guide</Button>
    </section>
    {linkError && <p role="alert">Couldn’t open the link. Check your default browser and try again.</p>}
    <p className="gym-sub mt-3">Outside apps are made by others and described in their makers' words.</p>
  </main>;
}
