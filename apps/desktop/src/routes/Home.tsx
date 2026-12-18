import { useEffect, useState } from "react";
import { COMMUNITY, isCommunity } from "../components/OnePieceCards.tsx";
import { useNavigate } from "@tanstack/react-router";
import type { PackInfo, PackSource } from "@tcggym/engine-client";
import { version as interfaceVersion } from "../../package.json";
import { useAccount, useGame, useLibrary, useProfile, useServices, useSettings, useUpdates } from "../app/context.tsx";
import { ComingSoon } from "../components/ComingSoon.tsx";
import { useAccountsOn } from "../components/TopBar.tsx";
import { markWelcomeSeen, welcomeSeen } from "../lib/welcome.ts";
import { Button, ErrorNote } from "../components/Ui.tsx";
import { CardBack } from "../components/CardFace.tsx";
import { SavedGames } from "./SavedGames.tsx";

const bundled: PackSource[] = [{ kind: "onepiece" }, { kind: "gin-rummy" }];

export const sourceKey = (source: PackSource) => source.kind === "private" ? `private:${source.name}` : source.kind === "folder" ? `folder:${source.path}` : source.kind;
export const gameName = (pack: PackInfo) => pack.title ?? pack.game;
/** Display pack provenance separately from the game title. Keep full accessible names. */
export const displayName = (pack: PackInfo) => gameName(pack).replace(/\s+\((?:private pack|private coverage pack, field [0-9-]+)\)$/i, "") || gameName(pack);
const gameTheme = (pack: PackInfo) => {
  let hue = 0;
  for (const char of pack.game) hue = (hue * 31 + char.charCodeAt(0)) % 360;
  return { "--game-tint": `hsl(${231 + hue % 110} 45% 45%)` } as React.CSSProperties;
};

export function GameMark({ pack }: { pack: PackInfo }) {
  return <span aria-hidden="true" className="game-mark" style={gameTheme(pack)}><span>{gameName(pack).charAt(0).toUpperCase()}</span></span>;
}

export function RulesBadge({ pack }: { pack: PackInfo }) {
  const [rules, extra = ""] = pack.pack_version.split("+");
  const cards = extra.startsWith("cards.") ? extra.slice("cards.".length) : null;
  const community = isCommunity(pack.pack_version);
  const document = pack.formats?.find(f => f.rules_version)?.rules_version;
  return <span className="text-sm text-muted">
    {pack.family ? "Built in · Game" : "Rules"} {rules}{cards && ` · Cards ${cards}`}{community && ` · ${COMMUNITY}`}{document && ` · Comprehensive Rules ${document}`}
    {pack.bundled && pack.pack_id === "onepiece-ruleset" && !community && <span className="rules-badge">✓ Verified by TCGgym</span>}
  </span>;
}

type GameTile = { source: PackSource; pack: PackInfo };
export function Home() {
  const { client, library, profile, platform } = useServices();
  const nav = useNavigate();
  const revision = useLibrary(s => s.gameRevision);
  const error = useLibrary((s) => s.error);
  const lastGame = useProfile((s) => s.lastGame);
  const active = useGame((s) => !!s.handover || (!!s.snapshot && s.snapshot.status !== "over"));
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
    void (async () => {
      const privatePacks = await client.listPrivatePacks().catch(() => []);
      const sources: PackSource[] = [...(client.bundledSources ?? bundled), ...privatePacks.map(({ name }) => ({ kind: "private" as const, name }))];
      const remembered = profile.getState().lastGame;
      if (remembered?.kind === "folder") sources.push(remembered);
      const results = await Promise.allSettled(sources.map(async (source) => ({ source, pack: await client.loadPack(source) })));
      if (!live) return;
      const loaded = results.flatMap((result) => result.status === "fulfilled" ? [result.value] : []);
      setTiles(loaded.filter((tile, i) => loaded.findIndex((x) => x.pack.pack_id === tile.pack.pack_id) === i));
      const failed = results.find((result) => result.status === "rejected");
      if (failed?.status === "rejected") setMessage(String(failed.reason instanceof Error ? failed.reason.message : failed.reason));
      setPending(false);
    })();
    return () => { live = false; };
  }, [client, profile, revision]);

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
  const ordered = [...tiles].sort((a, b) => Number(sourceKey(b.source) === lastKey) - Number(sourceKey(a.source) === lastKey));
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
  const renderTile = (tile: GameTile, feature = false) => {
    const { pack, source } = tile;
    const last = sourceKey(source) === lastKey;
    return (
      <button type="button" className={`shelf-tile${feature ? " shelf-feature" : ""}`} data-game={pack.game} aria-label={gameName(pack)} key={sourceKey(source)} onClick={() => enter(tile)}>
        {(last || source.kind === "private") && <span className="shelf-badge">{source.kind === "private" ? "Private" : ""}{source.kind === "private" && last ? " · " : ""}{last ? "Last played" : ""}</span>}
        {feature ? <span className="sleeves" aria-hidden="true"><CardBack size="fill" /><CardBack size="fill" /><CardBack size="fill" /></span> : <GameMark pack={pack} />}
        <span className="shelf-copy">
          <span className="shelf-title">{displayName(pack)}</span>
          <RulesBadge pack={pack} />
        </span>
      </button>
    );
  };
  const updateLine = updateStatus === "available" || updateStatus === "staged" || updateStatus === "ready" ? "update available" :
    updateStatus === "current" ? "up to date" : null;

  return (
    <main className="room-page home-page mx-auto flex w-full max-w-6xl flex-col gap-4 p-4">
      <h1 className="sr-only">Home</h1>
      <ErrorNote message={message ?? error} onClose={() => { setMessage(null); library.getState().clearError(); }} />
      {active && <Button className="self-start" kind="primary" onClick={() => nav({ to: "/game" })}>Back to your game</Button>}
      <section aria-labelledby="your-games">
        <div className="shelf-head">
          <h2 id="your-games" className="room-heading">Your games</h2>
          <span className="shelf-version">{appVersion}{updateLine && ` · ${updateLine}`}</span>
        </div>
        {pending && <p role="status" className="text-muted">Finding installed games…</p>}
        {!pending && !ordered.length && <p className="text-muted">No games found.</p>}
        <div className="shelf">
          {featured && renderTile(featured, true)}
          {otherGames.map((tile) => renderTile(tile))}
          <ComingSoon className="shelf-tile shelf-add" label="Coming soon"><span className="shelf-plus" aria-hidden="true">+</span><span>Add a game</span></ComingSoon>
        </div>
      </section>
      {alternate.length > 0 && <details>
        <summary>Other installed games</summary>
        <div className="shelf mt-2">{alternate.map((tile) => renderTile(tile))}</div>
      </details>}
      <SavedGames />
      <nav aria-label="More" className="dock">
        <button type="button" className="dock-item" onClick={() => nav({ to: "/apps" })}><span aria-hidden="true">▦</span>Apps</button>
        <button type="button" className="dock-item" onClick={() => nav({ to: "/replays" })}><span aria-hidden="true">▶</span>All replays</button>
        <button type="button" className="dock-item" onClick={() => nav({ to: "/settings" })}><span aria-hidden="true">⚙</span>Settings</button>
      </nav>
      {advanced && <details className="text-sm">
        <summary>Advanced</summary>
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <Button onClick={loadFolder} disabled={!platform.native}>Load a game folder</Button>
          <span className="text-muted">For game makers: open a game from a folder on this computer.</span>
        </div>
      </details>}
      <p className="text-xs text-muted">Unofficial; not affiliated with any card game publisher.</p>
    </main>
  );
}
