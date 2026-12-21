import { SharedDeckImport } from "../components/SharedDeckImport.tsx";
import { useEffect, useRef, useState } from "react";
import { createHashHistory, createMemoryHistory, createRootRoute, createRoute, createRouter, lazyRouteComponent, Link, Outlet, redirect, useNavigate, useRouterState, type RouterHistory } from "@tanstack/react-router";
import { RoomHost } from "../components/RoomPresence.tsx";
import { PictureUpdates } from "../components/PictureUpdates.tsx";
import { isPrivatePack } from "../stores/library.ts";
import { interrupted, disarm } from "../lib/recovery.ts";
import { scheduleGameChecks } from "../stores/updates.ts";
import { BountyScreen } from "../routes/BountyScreen.tsx";
import { GamePage, PlayPage } from "../routes/GamePage.tsx";
import { Home, displayName } from "../routes/Home.tsx";
import { SavedGames } from "../routes/SavedGames.tsx";
import { SettingsScreen } from "../routes/SettingsScreen.tsx";
import { Welcome } from "../routes/Welcome.tsx";
import { Profile } from "../routes/Profile.tsx";
import { AppsScreen, appsSearch } from "../routes/AppsScreen.tsx";
import { GameBar } from "../components/GameBar.tsx";
import { TopBar } from "../components/TopBar.tsx";
import { DEFAULT_HUB_TAB, availableTab, hubSearch, isGamePage, isPlayMode, parseHubTab, type HubTab, type PlayModeId } from "./nav.ts";
import { useArt, useGame, useVisiblePack, useServices, useSettings, useUpdates } from "./context.tsx";

// The shell stays mounted during recovery so the native updater can still
// acknowledge a new interface.
function RestoreMatch({ done }: { done: () => void }) {
  const { client, game, library, settings } = useServices();
  const nav = useNavigate();
  const started = useRef(false);
  const [failed, setFailed] = useState(false);
  const error = useGame(s => s.error);
  const retry = async () => {
    if (game.getState().busy) return;
    setFailed(false);
    if (!settings.getState().advanced) {
      try {
        const [saves, privatePacks] = await Promise.all([client.listSaves(), client.listPrivatePacks()]);
        const save = saves.find(s => s.id === interrupted());
        if (save && isPrivatePack(privatePacks, save.pack_id)) {
          await nav({ to: "/", replace: true });
          done();
          return;
        }
      } catch {
        setFailed(true);
        return;
      }
    }
    if (await game.getState().recover()) {
      const pack = game.getState().pack;
      if (pack) library.getState().select(pack);
      await nav({ to: "/game", replace: true });
      done();
    } else if (!interrupted()) {
      await nav({ to: "/", replace: true });
      done();
    } else setFailed(true);
  };
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void retry();
  }, []);
  return <main className="grid h-full place-items-center p-5">
    <section className="max-w-md text-center">
      <h1 className="text-2xl font-bold" role="status">{failed ? "Couldn’t reopen your match" :
        "Restoring your match…"}</h1>
      {failed && <>
        <p className="my-3 text-sm text-muted">{error} You can retry or open Saved games later.</p>
        <div className="flex justify-center gap-3">
          <button className="room-button bg-accent px-4 py-2 font-semibold text-accent-ink"
            onClick={() => void retry()}>Retry</button>
          <button className="room-button border border-line px-4 py-2" onClick={async () => {
            const id = interrupted();
            if (id) disarm(id);
            game.getState().clearError();
            await nav({ to: "/", replace: true });
            done();
          }}>Go to Home</button>
        </div>
      </>}
    </section>
  </main>;
}

/** Leave the board visible in the game store while browsing its hub. */
function TableNavigation() {
  const table = useGame(s => s.pack);
  const installed = useVisiblePack();
  const name = table ? displayName(table) : installed ? displayName(installed) : "Game";
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    const dismiss = (event: Event) => {
      if (event.target instanceof Node && !root.current?.contains(event.target)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      trigger.current?.focus();
    };
    document.addEventListener("pointerdown", dismiss, true);
    document.addEventListener("focusin", dismiss, true);
    document.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", dismiss, true);
      document.removeEventListener("focusin", dismiss, true);
      document.removeEventListener("keydown", escape, true);
    };
  }, [open]);

  return <div className="table-nav" ref={root}>
    <button type="button" ref={trigger} aria-expanded={open} aria-label={name + " menu"}
      onClick={() => setOpen(!open)}>
      <span>{name}</span>
      <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M3 6l5 5 5-5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
      </svg>
    </button>
    {open && <nav aria-label="Game menu" onClick={() => setOpen(false)}>
      <Link to="/hub" search={{}}>{name} home</Link>
      <Link to="/hub" search={{ tab: "settings" }}>Game settings</Link>
      <Link to="/hub" search={{ tab: "replays" }}>Replays</Link>
      <Link to="/" className="table-library">TCGgym home</Link>
      <Link to="/settings">App settings</Link>
    </nav>}
  </div>;
}

function Shell() {
  const { platform, updates, settings, client, library } = useServices();
  const [restoring, setRestoring] = useState(() => !!(client.saveRecovery && interrupted()));
  const status = useUpdates((s) => s.status);
  const version = useUpdates((s) => s.info?.version);
  const dismissed = useUpdates(s => s.dismissed);
  const restartRequested = useUpdates(s => s.restartRequested);
  const startupOffer = useUpdates((s) => s.startupOffer);
  const gameNotice = useUpdates(s => s.gameNotice);
  const pendingGameRefresh = useUpdates(s => s.pendingGameRefresh);
  const checking = useSettings((s) => s.autoCheckUpdates);
  const confirming = useUpdates((s) => s.confirming);
  const updated = useUpdates((s) => s.updated ? s.version : null);
  const artBusy = useArt((s) => s.kind === "running");
  const install = useSettings((s) => s.autoCheckUpdates && s.autoInstallUpdates);
  const idle = useGame((s) => !s.busy && !s.handover && (!s.snapshot || s.snapshot.status === "over"));
  const pathname = useRouterState({ select: (st) => st.location.pathname });
  const tab = useRouterState({ select: (st) => parseHubTab((st.location.search as { tab?: unknown }).tab) });
  const pack = useVisiblePack();
  const handover = useGame((st) => !!st.handover);
  const hideNav = (pathname === "/game" && handover) || pathname === "/welcome";
  const inSettings = pathname === "/settings";
  // Only these non-playing surfaces may offer an update. Room, game and
  // replay routes are excluded even before their first snapshot arrives,
  // and so are the game page's other tabs (a deck being edited, for one).
  const atHub = pathname === "/hub" && tab === DEFAULT_HUB_TAB;
  const lobby = pathname === "/" || atHub;
  const roomActive = useUpdates(s => s.roomActive);
  const free = !restoring && idle && !roomActive && !confirming && status !== "applying";
  const safe = free && !artBusy;
  const gameSettings = pathname === "/hub" && tab === "settings";
  const main = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!checking || !platform.updater?.checkGames) return;
    return scheduleGameChecks(updates.getState().checkGameFeeds, () => settings.getState().autoCheckUpdates,
      notice => updates.getState().gameUpdateFound(notice, true));
  }, [platform, checking, settings, updates]);
  useEffect(() => {
    if (!pendingGameRefresh || !safe || (!lobby && !gameSettings)) return;
    // A later picture-only offer or dismissing the notice must not discard staged rules or cards.
    if (!updates.getState().pendingGameRefresh) return;
    updates.setState({ pendingGameRefresh: false });
    if (atHub || gameSettings) {
      void library.getState().refreshIncluded().catch(() =>
        updates.setState({ gameNotice: "Could not load the game update. Reopen the game from Home." }));
    } else library.setState(s => ({ gameRevision: s.gameRevision + 1 }));
  }, [library, updates, pendingGameRefresh, atHub, gameSettings, lobby, safe]);
  const previousPage = useRef(pathname);
  const profileScroll = useRef(0);
  useEffect(() => {
    if (main.current) {
      if (pathname === "/profile" && previousPage.current !== "/profile") profileScroll.current = main.current.scrollTop;
      main.current.scrollTop = previousPage.current === "/profile" ? profileScroll.current : 0;
    }
    previousPage.current = pathname;
  }, [pathname, tab]);
  useEffect(() => {
    void updates.getState().startupCheck(pathname !== "/settings" && settings.getState().autoCheckUpdates);
  }, [updates, settings, pathname]);
  useEffect(() => {
    if (!platform.updater || !checking) return;
    const check = () => { if (!inSettings && settings.getState().autoCheckUpdates) void updates.getState().check({ quiet: true }); };
    const timer = window.setInterval(check, 10 * 60_000);
    window.addEventListener("online", check);
    return () => { clearInterval(timer); window.removeEventListener("online", check); };
  }, [platform, checking, inSettings, settings, updates]);
  useEffect(() => {
    if (!updated) return;
    const timer = setTimeout(() => updates.setState({ updated: false }), 5000);
    return () => clearTimeout(timer);
  }, [updated, updates]);
  useEffect(() => {
    if (startupOffer && install && status === "available" && dismissed !== version) void updates.getState().download(true);
    if (status !== "staged" || !safe) return;
    if (!startupOffer && pathname === "/settings") void updates.getState().apply();
    // A manual download can finish while the player is back at the table.
    // Use the next safe lobby visit without opting them into automatic restarts.
    if ((!startupOffer || install) && lobby) {
      // Automatic and Settings downloads must not replace an edited matchup.
      if (restartRequested || !main.current?.querySelector("[data-edited=true]")) void updates.getState().apply(startupOffer && install);
    }
  }, [startupOffer, install, safe, lobby, pathname, status, updates, dismissed, version, restartRequested]);
  const offer = status === "available" && dismissed !== version && !(startupOffer && install);
  const update = () => {
    if (!safe || !lobby || updates.getState().status !== "available") return;
    updates.setState({ restartRequested: true });
    void updates.getState().download();
  };
  if (restoring) return <RestoreMatch done={() => setRestoring(false)} />;
  return (
    <>
    {status === "applying" && <div className="update-screen" role="status">Updating TCGgym…</div>}
    <div inert={confirming || status === "applying"} className={`app-shell relative flex h-full flex-col${pathname === "/game" || pathname === "/replay" ? "" : " gym-shell"}`}>
      <a href="#main" className="sr-only focus:not-sr-only">
        Skip to content
      </a>
      {!hideNav && <>
        <TopBar>
          {pathname === "/game" && <TableNavigation />}
          {isGamePage(pathname) && <GameBar name={pack ? displayName(pack) : "Game"} unofficial={pack?.unofficial} decks={!pack?.family}
            tab={pathname === "/hub" ? availableTab(tab, !!pack?.family) : "play"} />}
        </TopBar>
      </>}
      <div ref={main} id="main" className={`min-h-0 flex-1 ${hideNav ? "overflow-hidden" : "overflow-y-auto"}`}>
        {lobby && safe && (gameNotice || updated) && <div className="library-notices">
          {gameNotice && <button className="update-notice" onClick={() => updates.setState({ gameNotice: null })}>{gameNotice} ×</button>}
          {updated && <span role="status" className="update-notice">Updated to {updated}</span>}
        </div>}
        <SharedDeckImport ready={safe && (lobby || (pathname === "/hub" && tab === "decks"))} />
        <Outlet />
        <RoomHost />
      </div>
      <PictureUpdates idle={free && (lobby || gameSettings)} lobby={lobby} />
      {lobby && safe && version && (offer || status === "downloading" || status === "staged" ||
        status === "ready" || (status === "error" && restartRequested)) &&
        <aside className="update-pill" aria-label="App update">
          {offer ? <>
            <span role="status">Update available · v{version}</span>
            <button type="button" className="pill-action" onClick={update}>Update</button>
            <button type="button" className="pill-close" aria-label="Dismiss update"
              onClick={() => updates.setState({ dismissed: version })}>×</button>
          </> : status === "downloading" ? <span role="status">Downloading v{version}…</span> :
            <Link to="/settings">{status === "error" ? "Update failed · Open Settings" :
              status === "ready" ? "Restart in Settings" : "Update downloaded · Settings"}</Link>}
        </aside>}
    </div>
    </>
  );
}

const root = createRootRoute({ component: Shell });
const hub = createRoute({ getParentRoute: () => root, path: "/hub", validateSearch: hubSearch, component: HubRoute });
const play = createRoute({
  getParentRoute: () => root, path: "/play/$mode", component: PlayRoute,
  validateSearch: (s): { program?: string } => typeof s.program === "string" ? { program: s.program } : {},
  // An unknown way to play opens the Play tab.
  beforeLoad: ({ params }) => { if (!isPlayMode(params.mode)) throw redirect({ to: "/hub" }); },
});
const apps = createRoute({ getParentRoute: () => root, path: "/apps", validateSearch: appsSearch, component: AppsRoute });
function AppsRoute() {
  return <AppsScreen search={appsSearch(apps.useSearch())} />;
}
function HubRoute() {
  // Parse again: the router keeps search keys the validator left out.
  return <GamePage tab={parseHubTab(hub.useSearch().tab)} />;
}
function PlayRoute() {
  return <PlayPage mode={play.useParams().mode as PlayModeId} />;
}
// The screens that became game page tabs keep their old addresses.
const toTab = (path: string, tab: HubTab) => createRoute({
  getParentRoute: () => root, path, beforeLoad: () => { throw redirect({ to: "/hub", search: { tab } }); },
});
const routeTree = root.addChildren([
  createRoute({ getParentRoute: () => root, path: "/", component: Home }),
  createRoute({ getParentRoute: () => root, path: "/games", component: () => <Home showDirectory /> }),
  createRoute({ getParentRoute: () => root, path: "/room", component: () => null }),
  createRoute({ getParentRoute: () => root, path: "/welcome", component: Welcome }),
  createRoute({ getParentRoute: () => root, path: "/profile", component: Profile }),
  apps,
  createRoute({ getParentRoute: () => root, path: "/game", component: lazyRouteComponent(() => import("../routes/GameScreen.tsx"), "GameScreen") }),
  hub,
  play,
  toTab("/decks", "decks"),
  toTab("/game-replays", "replays"),
  toTab("/pack", "cards"),
  createRoute({ getParentRoute: () => root, path: "/bounty", component: BountyScreen }),
  createRoute({ getParentRoute: () => root, path: "/saved-games", component: SavedGames }),
  toTab("/replays", "replays"),
  createRoute({ getParentRoute: () => root, path: "/replay", component: lazyRouteComponent(() => import("../routes/ReplayViewer.tsx"), "ReplayViewer") }),
  createRoute({ getParentRoute: () => root, path: "/settings", component: SettingsScreen }),
]);

/** Hash history inside the app (no server to route for), memory history for tests. */
export function makeRouter(history?: RouterHistory) {
  return createRouter({ routeTree, history: history ?? createHashHistory() });
}
export { createMemoryHistory };

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof makeRouter>;
  }
}
