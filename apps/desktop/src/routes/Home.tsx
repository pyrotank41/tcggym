import { useEffect, useRef, useState } from "react";
import { COMMUNITY, isCommunity } from "../components/OnePieceCards.tsx";
import { useNavigate } from "@tanstack/react-router";
import type { PackInfo, PackSource } from "@tcggym/engine-client";
import { version as interfaceVersion } from "../../package.json";
import { onlineTable } from "../stores/room.ts";
import { useAccount, useGame, useLibrary, useProfile, useServices, useSettings, useUpdates } from "../app/context.tsx";
import { GymIcon } from "../components/GymIcon.tsx";
import { useAccountsOn } from "../components/TopBar.tsx";
import { markWelcomeSeen, welcomeSeen } from "../lib/welcome.ts";
import { Button, ErrorNote, UnofficialBadge } from "../components/Ui.tsx";
import { AnchorIcon, directoryTitle, AddGameTile, downloadableGameId, GameDirectory, useGameInstallation } from "./GameDirectory.tsx";
import { useSavedGames } from "./SavedGames.tsx";

const bundled: PackSource[] = [{ kind: "onepiece" }, { kind: "gin-rummy" }];

export const sourceKey = (source: PackSource) => source.kind === "private" ? `private:${source.name}` : source.kind === "folder" ? `folder:${source.path}` : source.kind;
export const gameName = (pack: PackInfo) => pack.title ?? pack.game;
/** Display pack provenance separately from the game title. Keep full accessible names. */
export const displayName = (pack: PackInfo) => gameName(pack).replace(/\s+\((?:private pack|private coverage pack, field [0-9-]+)\)$/i, "") || gameName(pack);
export function RulesBadge({ pack, compact = false }: { pack: PackInfo; compact?: boolean }) {
  const [rules, extra = ""] = pack.pack_version.split("+");
  const cards = extra.startsWith("cards.") ? extra.slice("cards.".length) : null;
  const community = isCommunity(pack.pack_version);
  const document = pack.formats?.find(f => f.rules_version)?.rules_version;
  if (compact) return <span className="shelf-detail">
    {pack.family ? "Built in" : <>Rules {rules}{cards && ` · Cards ${cards}`} · {pack.cards.length.toLocaleString()} cards
      {community ? ` · ${COMMUNITY}` : pack.bundled && pack.pack_id === "onepiece-ruleset" && " · Verified by TCGgym"}</>}
  </span>;
  return <span className="text-sm text-muted">
    {pack.family ? "Built in · Game" : "Rules"} {rules}{cards && ` · Cards ${cards}`}{community && ` · ${COMMUNITY}`}{document && ` · Comprehensive Rules ${document}`}
    {pack.bundled && pack.pack_id === "onepiece-ruleset" && !community && <span className="rules-badge">✓ Verified by TCGgym</span>}
  </span>;
}

type GameTile = { source: PackSource; pack: PackInfo };
export function Home({ showDirectory = false }: { showDirectory?: boolean } = {}) {
  const { client, library, profile, platform } = useServices();
  const nav = useNavigate();
  const installation = useGameInstallation(platform);
  const { supported, status: installStatus } = installation;
  const [directoryOpen, setDirectoryOpen] = useState(showDirectory);
  const addGame = useRef<HTMLButtonElement>(null);
  const returnFocus = useRef(false);
  const closeDirectory = () => {
    if (showDirectory) { void nav({ to: "/", replace: true }); return; }
    returnFocus.current = true;
    setDirectoryOpen(false);
  };
  useEffect(() => {
    if (!directoryOpen && returnFocus.current) {
      addGame.current?.focus();
      returnFocus.current = false;
    }
  }, [directoryOpen]);
  const revision = useLibrary(s => s.gameRevision);
  const error = useLibrary((s) => s.error);
  const lastGame = useProfile((s) => s.lastGame);
  useEffect(() => {
    if (installStatus !== "absent" || installation.pending) return;
    if (lastGame?.kind === "onepiece") profile.getState().pick(null);
    if (library.getState().pack?.pack_id === downloadableGameId) library.setState({ pack: null });
  }, [installStatus, lastGame, profile, library, installation.pending]);
  const { saves, active } = useSavedGames();
  const inMatch = useGame(onlineTable);
  const [tiles, setTiles] = useState<GameTile[]>([]);
  const [message, setMessage] = useState<string | null>(null);
  const [pending, setPending] = useState(true);
  const advanced = useSettings((s) => s.advanced);
  const appVersion = useUpdates((s) => s.version) ?? interfaceVersion;
  const updateStatus = useUpdates((s) => s.status);
  const status = useAccount((s) => s.status);
  const accounts = useAccountsOn();
  // First launch: Welcome, once. Players who are already signed in skip it.
  useEffect(() => {
    if (!accounts || welcomeSeen() || status === undefined) return;
    if (status) markWelcomeSeen();
    else void nav({ to: "/welcome", replace: true });
  }, [accounts, status, nav]);


  useEffect(() => {
    let live = true;
    if (supported && !installStatus && installation.pending === "check") return;
    setPending(true);
    void (async () => {
      const privatePacks = advanced ? await client.listPrivatePacks().catch(() => []) : [];
      const builtIn = supported
        ? bundled.filter((source) => source.kind !== "onepiece" || installStatus === "installed")
        : client.bundledSources ?? bundled;
      const sources: PackSource[] = [...builtIn, ...privatePacks.map(({ name }) => ({ kind: "private" as const, name }))];
      const remembered = profile.getState().lastGame;
      if (advanced && remembered?.kind === "folder") sources.push(remembered);
      const results = await Promise.allSettled(sources.map(async (source) => ({ source, pack: await client.loadPack(source) })));
      if (!live) return;
      const loaded = results.flatMap((result) => result.status === "fulfilled" ? [result.value] : []);
      setTiles(loaded.filter((tile, i) => loaded.findIndex((x) => x.pack.pack_id === tile.pack.pack_id) === i));
      const failed = results.find((result) => result.status === "rejected");
      if (failed?.status === "rejected") setMessage(String(failed.reason instanceof Error ? failed.reason.message : failed.reason));
      setPending(false);
    })();
    return () => { live = false; };
  }, [advanced, client, profile, revision, supported, installStatus, installation.pending === "check"]);

  const enter = ({ source, pack }: GameTile) => {
    library.getState().select(pack);
    profile.getState().pick(source);
    void nav({ to: "/hub" });
  };
  const loadFolder = async () => {
    try {
      const path = await platform.pickFolder("Choose a game folder", "pack");
      if (!path) return;
      const source = { kind: "folder", path } as const;
      const pack = await library.getState().load(source);
      if (pack) enter({ source, pack });
    } catch (e) {
      setMessage(e instanceof Error ? e.message : String(e));
    }
  };
  const lastKey = lastGame ? sourceKey(lastGame) : null;
  const ordered = tiles
    .filter(({ source }) => !supported || source.kind !== "onepiece" || installStatus === "installed")
    .filter(({ source }) => advanced || (source.kind !== "private" && source.kind !== "folder"))
    .sort((a, b) => Number(sourceKey(b.source) === lastKey) - Number(sourceKey(a.source) === lastKey));
  const mainPrivate = new Map<string, GameTile>();
  for (const tile of ordered) {
    if (tile.source.kind !== "private") continue;
    const current = mainPrivate.get(tile.pack.game);
    if (!current || tile.pack.cards.length > current.pack.cards.length) mainPrivate.set(tile.pack.game, tile);
  }
  const primary = ordered.filter((tile) => tile.source.kind !== "private" || mainPrivate.get(tile.pack.game) === tile);
  const alternate = ordered.filter((tile) => tile.source.kind === "private" && mainPrivate.get(tile.pack.game) !== tile);
  const featured = primary.find(({ source }) => sourceKey(source) === lastKey)
    ?? primary[0];
  const otherGames = primary.filter((tile) => tile !== featured);
  const renderTile = (tile: GameTile) => {
    const { pack, source } = tile;
    const last = sourceKey(source) === lastKey;
    const catalogGame = supported && source.kind === "onepiece" && pack.pack_id === downloadableGameId;
    return (
      <button type="button" className={`shelf-tile${last ? " shelf-feature" : ""}`} data-game={pack.game} aria-label={catalogGame ? directoryTitle : gameName(pack)} aria-description={pack.unofficial ? "Unofficial" : undefined} key={sourceKey(source)} onClick={() => enter(tile)}>
        {(last || source.kind === "private") && <span className="shelf-badge">{source.kind === "private" ? "Private" : ""}{source.kind === "private" && last ? " · " : ""}{last ? "Last played" : ""}</span>}
        {catalogGame && <span className="shelf-anchor"><AnchorIcon /></span>}
        <span className="shelf-copy">
          <span className="shelf-heading">
            <span className="shelf-title">{catalogGame ? directoryTitle : displayName(pack)}</span>
            {!catalogGame && <UnofficialBadge unofficial={pack.unofficial} />}
          </span>
          {catalogGame && pack.bundled && !isCommunity(pack.pack_version)
            ? <span className="shelf-detail">✓ Verified by TCGgym</span>
            : <RulesBadge pack={pack} compact />}
        </span>
      </button>
    );
  };
  const updateLine = updateStatus === "available" || updateStatus === "staged" || updateStatus === "ready" ? "update available" :
    updateStatus === "current" ? "up to date" : null;

  return (
    <main className="home-page">
      <h1 className="sr-only">Home</h1>
      <div className="home-library">
        {directoryOpen ? <GameDirectory
          installation={installation}
          bundledInstalled={tiles.some(({ pack }) => pack.pack_id === downloadableGameId)}
          onBack={closeDirectory}
        /> : <>
          <ErrorNote message={message ?? error} onClose={() => { setMessage(null); library.getState().clearError(); }} />
          {active && !inMatch && <Button className="self-start" kind="primary" onClick={() => nav({ to: "/game" })}>Back to your game</Button>}
          <section aria-labelledby="your-games">
            <div className="shelf-head">
              <h2 id="your-games" className="room-heading">Your games</h2>
              <span className="shelf-version">{appVersion}{updateLine && ` · ${updateLine}`}</span>
            </div>
            {installStatus === "restore" && <Button onClick={() => setDirectoryOpen(true)}>Restore {directoryTitle}</Button>}
            {installation.error && <ErrorNote message={installation.error} onClose={installation.retryCheck} />}
            {pending && <p role="status" className="text-muted">Finding installed games…</p>}
            {!pending && !ordered.length && <p className="text-muted">No games found.</p>}
            <div className="shelf">
              {featured && renderTile(featured)}
              {otherGames.map((tile) => renderTile(tile))}
              <AddGameTile buttonRef={addGame} onClick={() => setDirectoryOpen(true)} />
            </div>
          </section>
          {alternate.length > 0 && <details>
            <summary>Other installed games</summary>
            <div className="shelf mt-2">{alternate.map((tile) => renderTile(tile))}</div>
          </details>}
          {advanced && <details className="text-sm">
            <summary>Advanced</summary>
            <div className="mt-2 flex flex-wrap items-center gap-2">
              <Button onClick={loadFolder} disabled={!platform.native}>Load a game folder</Button>
              <span className="text-muted">For game makers: open a game from a folder on this computer.</span>
            </div>
          </details>}
        </>}
      </div>
      <div className="home-bottom">
        <nav aria-label="More" className="dock">
          <button type="button" className="dock-item" onClick={() => nav({ to: "/apps" })}><span aria-hidden="true"><GymIcon name="apps" /></span>Community</button>
          <button type="button" className="dock-item" onClick={() => nav({ to: "/saved-games" })}>
            <span aria-hidden="true"><GymIcon name="saved" /></span>Saved games{saves.length > 0 && ` · ${saves.length}`}
          </button>
          <button type="button" className="dock-item" onClick={() => nav({ to: "/settings" })}><span aria-hidden="true"><GymIcon name="settings" /></span>Settings</button>
        </nav>
      </div>
    </main>
  );
}
