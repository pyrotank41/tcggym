import { useEffect, useRef, useState } from "react";
import { createHashHistory, createMemoryHistory, createRootRoute, createRoute, createRouter, lazyRouteComponent, Link, Outlet, useNavigate, useRouterState, type RouterHistory } from "@tanstack/react-router";
import { interrupted, disarm } from "../lib/recovery.ts";
import { scheduleGameChecks } from "../stores/updates.ts";
import { GameHub } from "../routes/GameHub.tsx";
import { BountyScreen } from "../routes/BountyScreen.tsx";
import { Home } from "../routes/Home.tsx";
import { PackInfoScreen } from "../routes/PackInfoScreen.tsx";
import { ReplaysScreen } from "../routes/ReplaysScreen.tsx";
import { SettingsScreen } from "../routes/SettingsScreen.tsx";
import { useArt, useGame, useServices, useSettings, useUpdates } from "./context.tsx";

// The shell stays mounted during recovery so the native updater can still
// acknowledge a new interface.
function RestoreMatch({ done }: { done: () => void }) {
  const { game, library } = useServices();
  const nav = useNavigate();
  const started = useRef(false);
  const [failed, setFailed] = useState(false);
  const error = useGame(s => s.error);
  const retry = async () => {
    if (game.getState().busy) return;
    setFailed(false);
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

function Shell() {
  const { platform, updates, settings, client, library } = useServices();
  const [restoring, setRestoring] = useState(() => !!(client.saveRecovery && interrupted()));
  const status = useUpdates((s) => s.status);
  const version = useUpdates((s) => s.info?.version);
  const dismissed = useUpdates(s => s.dismissed);
  const restartRequested = useUpdates(s => s.restartRequested);
  const startupOffer = useUpdates((s) => s.startupOffer);
  const [gameNotice, setGameNotice] = useState<string | null>(null);
  const checking = useSettings((s) => s.autoCheckUpdates);
  const confirming = useUpdates((s) => s.confirming);
  const updated = useUpdates((s) => s.updated ? s.version : null);
  const artBusy = useArt((s) => s.kind === "running");
  const install = useSettings((s) => s.autoCheckUpdates && s.autoInstallUpdates);
  const idle = useGame((s) => !s.busy && !s.handover && (!s.snapshot || s.snapshot.status === "over"));
  const pathname = useRouterState({ select: (st) => st.location.pathname });
  const gameOpen = useGame((st) => !!st.snapshot || !!st.handover);
  const handover = useGame((st) => !!st.handover);
  const hideNav = pathname === "/game" && handover;
  const inSettings = pathname === "/settings";
  // Only these non-playing surfaces may offer an update. Room, game and
  // replay routes are excluded even before their first snapshot arrives.
  const lobby = pathname === "/" || pathname === "/hub";
  const roomActive = useUpdates(s => s.roomActive);
  const safe = !restoring && idle && !roomActive && !artBusy && !confirming;
  const applied = useRef<string | null>(null);
  const main = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const check = platform.updater?.checkGames;
    if (!checking || !check) return;
    return scheduleGameChecks(check, () => settings.getState().autoCheckUpdates, setGameNotice);
  }, [platform, checking, settings]);
  useEffect(() => {
    if (!lobby || !safe || !gameNotice?.startsWith("New One Piece") || applied.current === gameNotice) return;
    applied.current = gameNotice;
    library.setState(s => ({ gameRevision: s.gameRevision + 1 }));
    if (pathname === "/hub" && library.getState().pack?.pack_id === "onepiece-ruleset") {
      void library.getState().loadIncluded();
    }
  }, [library, gameNotice, pathname, lobby, safe]);
  useEffect(() => { if (main.current) main.current.scrollTop = 0; }, [pathname]);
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
  const link = "room-link";
  const menu = useRef<HTMLDetailsElement>(null);
  if (restoring) return <RestoreMatch done={() => setRestoring(false)} />;
  const closeMenu = () => { if (menu.current) menu.current.open = false; };
  const links = (
    <>
      <Link to="/" className={link} onClick={closeMenu}>Home</Link>
      <Link to="/hub" className={link} onClick={closeMenu}>Game hub</Link>
      {gameOpen && <Link to="/game" className={link} onClick={closeMenu}>Live game</Link>}
      <Link to="/replays" className={link} onClick={closeMenu}>Replays</Link>
      <Link to="/settings" className={link} onClick={closeMenu}>Settings</Link>
    </>
  );
  return (
    <>
    {status === "applying" && <div className="update-screen" role="status">Updating TCG Gym…</div>}
    <div inert={confirming || status === "applying"} className="app-shell relative flex h-full flex-col">
      <a href="#main" className="sr-only focus:not-sr-only">
        Skip to content
      </a>
      {!hideNav && <>
        <nav aria-label="Main" className="main-nav flex flex-wrap items-center gap-1 border-b border-line bg-surface px-4 py-2">
          <span className="wordmark" aria-label="TCG Gym"><svg width="33" height="32" viewBox="0 0 34 34" aria-hidden="true">
            <rect x="3" y="6" width="18" height="24" rx="3" fill="#ed92cc" transform="rotate(-14 12 18)" />
            <rect x="11" y="4" width="19" height="26" rx="3" fill="#b6a2ff" stroke="#201932" strokeWidth="2" transform="rotate(9 21 17)" />
            <path d="M21 8Q21 16 28 17Q21 17 20 25Q20 17 13 16Q20 16 21 8" fill="#201932" />
          </svg>TCG<span>gym</span></span>
          {links}
          {gameNotice && lobby && safe && <button className="update-notice" onClick={() => setGameNotice(null)}>{gameNotice} ×</button>}
          {updated && lobby && safe && <span role="status" className="update-notice">Updated to {updated}</span>}
        </nav>
        {pathname === "/game" && <details ref={menu} className="compact-game-nav">
          <summary>Menu</summary>
          <nav aria-label="Main">{links}</nav>
        </details>}
      </>}
      <div ref={main} id="main" className={`min-h-0 flex-1 ${hideNav ? "overflow-hidden" : "overflow-y-auto"}`}>
        <Outlet />
      </div>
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
const routeTree = root.addChildren([
  createRoute({ getParentRoute: () => root, path: "/", component: Home }),
  createRoute({ getParentRoute: () => root, path: "/game", component: lazyRouteComponent(() => import("../routes/GameScreen.tsx"), "GameScreen") }),
  createRoute({ getParentRoute: () => root, path: "/hub", component: GameHub }),
  createRoute({ getParentRoute: () => root, path: "/decks", component: lazyRouteComponent(() => import("../routes/DecksScreen.tsx"), "DecksScreen") }),
  createRoute({ getParentRoute: () => root, path: "/bounty", component: BountyScreen }),
  createRoute({ getParentRoute: () => root, path: "/game-replays", component: () => <ReplaysScreen perGame /> }),
  createRoute({ getParentRoute: () => root, path: "/pack", component: PackInfoScreen }),
  createRoute({ getParentRoute: () => root, path: "/replays", component: ReplaysScreen }),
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
