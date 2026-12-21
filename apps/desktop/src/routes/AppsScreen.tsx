import { useGameInstallation } from "./GameDirectory.tsx";
import { useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useAccount, useServices } from "../app/context.tsx";
import { AppHomepage } from "../components/AppHomepage.tsx";
import { ListingIcon } from "../components/ListingIcon.tsx";
import { Button } from "../components/Ui.tsx";
import { isIncluded, showsFor } from "../lib/apps.ts";
import { includedGames } from "../lib/games.ts";
import { LINKS, listedProgramPage } from "../lib/links.ts";
import { useAppsDirectory, usePlayShortcuts } from "../lib/usePlayShortcuts.ts";
import "../play-discovery.css";

export interface AppsSearch {
  from?: "hub";
  game?: string;
  listing?: string;
}

const listingTag = (id: unknown): id is string => typeof id === "string" && /^[a-z0-9-]{1,40}$/.test(id);
export function appsSearch(search: Record<string, unknown>): AppsSearch {
  return {
    ...(search.from === "hub" ? { from: "hub" as const } : {}),
    ...(listingTag(search.game) ? { game: search.game } : {}),
    ...(listingTag(search.listing) ? { listing: search.listing } : {}),
  };
}

const gameName = (id: string) => id === "any" ? "Any game" : includedGames.find(g => g.game === id)?.title ?? id;

export function AppsScreen({ search }: { search: AppsSearch }) {
  const nav = useNavigate();
  const { account, platform } = useServices();
  const status = useAccount(s => s.status);
  const [filter, setFilter] = useState(search.game ?? "all");
  const [linkError, setLinkError] = useState(false);
  const installation = useGameInstallation(platform);
  const directory = useAppsDirectory();
  const shortcuts = usePlayShortcuts();
  const apps = directory?.apps ?? [];
  const filters = new Set(["all", ...includedGames.map(g => g.game), ...apps.flatMap(a => a.games)]);
  if (search.game) filters.add(search.game);
  filters.delete("any");
  const fromGame = search.from === "hub";
  const back = () => nav({ to: fromGame ? "/hub" : "/" });
  const shown = apps.filter(app => showsFor(app, filter) && !isIncluded(app));
  const focused = shown.find(app => app.id === search.listing);
  const listings = focused ? [focused, ...shown.filter(app => app !== focused)] : shown;
  const open = async (url: string) => {
    setLinkError(false);
    try { await platform.openLink?.(url); } catch { setLinkError(true); }
  };

  return <main className="gym-page apps-page play-discovery">
    <button className="gym-back" aria-label={fromGame ? "Back to Play" : "Back to Home"}
      onClick={() => void back()}>← {fromGame ? "Back to Play" : "Back to Home"}</button>
    <h1>{fromGame ? "More ways to play" : "Community"}</h1>
    <p className="gym-sub">Discover creators, clubs and community events.</p>
    <div className="app-filter" role="group" aria-label="Show listings for">
      <span className="gym-sub">Show listings for</span>
      {[...filters].map(id => <button key={id} type="button"
        aria-pressed={filter === id} onClick={() => setFilter(id)}>{id === "all" ? "All games" : gameName(id)}</button>)}
    </div>
    {shortcuts.error && <p role="alert" className="gym-sub">Couldn’t sync your Play shortcuts.{" "}
      {!shortcuts.listings && <button className="underline" onClick={shortcuts.retry}>Retry</button>}</p>}
    {!directory && <p role="status" className="text-muted">Loading listings…</p>}
    {directory && !directory.online && <p role="status" className="text-muted">Couldn’t reach the directory. Offline practice is available on Play.</p>}
    {directory?.online && !listings.length && <p role="status" className="text-muted">No listings for this game.</p>}
    <ul className="apps-list">
      {listings.map(app => {
        const added = shortcuts.listings?.includes(app.id) ?? false;
        const needsGame = installation.supported && !added && app.games.length === 1 &&
          app.games[0] === "onepiece" && installation.status !== "installed";
        return <li key={app.id} className="play-listing">
          <div className="play-listing-head">
            <ListingIcon app={app} />
            <div>
              <h2>{app.name}</h2>
              <p className="gym-sub">by {app.maker}</p>
            </div>
            {needsGame ? <Button disabled={!!installation.pending} onClick={() => void nav({ to: "/games" })}>
              Install One Piece first
            </Button> : <Button kind={added ? "plain" : "primary"}
              disabled={!shortcuts.available || shortcuts.busy || status === undefined || (!!shortcuts.owner && !shortcuts.listings)}
              onClick={async () => {
                if (!shortcuts.owner) { account.setState({ signInOpen: true }); return; }
                if (await shortcuts.save(app.id, !added) && !added && fromGame) void back();
              }}>{added ? "Remove from Play" : "Add to Play"}</Button>}
          </div>
          <p>{app.description}</p>
          <footer>
            <span className="gym-sub">{app.games.map(gameName).join(" · ")}</span>
            {app.homepage && listedProgramPage(app.homepage, app.link_domains) &&
              (app.program ? platform.openProgramLink : platform.openLink) && <AppHomepage app={app} byline="Visit website ↗" />}
            {app.action && <Button disabled={!platform.openLink} onClick={() => void open(app.action!.link)}>{app.action.label}</Button>}
          </footer>
        </li>;
      })}
    </ul>
    <Button disabled={!platform.openLink} onClick={() => void open(LINKS.developerGuide)}>Developer guide</Button>
    {linkError && <p role="alert">Couldn’t open the link. Check your default browser and try again.</p>}
  </main>;
}
