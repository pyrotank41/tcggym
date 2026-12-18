import { useEffect, useState } from "react";
import { COMMUNITY, isCommunity } from "../components/OnePieceCards.tsx";
import { useNavigate } from "@tanstack/react-router";
import type { PackInfo, PackSource } from "@tcggym/engine-client";
import { useGame, useLibrary, useProfile, useServices } from "../app/context.tsx";
import { Button, ErrorNote, Page } from "../components/Ui.tsx";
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
    return (
      <button type="button" className={feature ? "game-tile feature-game" : "game-tile"} aria-label={gameName(pack)} key={sourceKey(source)} onClick={() => enter(tile)}>
        {feature ? <span className="sleeves" aria-hidden="true"><CardBack size="fill" /><CardBack size="fill" /><CardBack size="fill" /></span> : <GameMark pack={pack} />}
        <span className="tile-copy">
        <span className="tile-title">{displayName(pack)}</span>
        {(source.kind === "private" || sourceKey(source) === lastKey) && (
          <span className="text-sm text-muted">{source.kind === "private" && "Private "}{sourceKey(source) === lastKey && "Last played"}</span>
        )}
        <RulesBadge pack={pack} />
        </span>
        {feature && <span className="feature-action">Set up match <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true"><path d="M3 12h17m-7-7 7 7-7 7"/></svg></span>}
      </button>
    );
  };

  return (
    <Page title="Games" actions={<>
      <Button onClick={loadFolder} disabled={!platform.native}>Load a game folder</Button>
      <Button onClick={() => nav({ to: "/replays" })}>Browse replays</Button>
    </>}>
      <ErrorNote message={message ?? error} onClose={() => { setMessage(null); library.getState().clearError(); }} />
      {active && <Button className="self-start" kind="primary" onClick={() => nav({ to: "/game" })}>Back to your game</Button>}
      {pending && <p role="status" className="text-muted">Finding installed games…</p>}
      {!pending && !ordered.length && <p className="text-muted">No games found. Load a game folder to play.</p>}
      {featured && renderTile(featured, true)}
      <p className="text-xs text-muted">Unofficial; not affiliated with any card game publisher.</p>
      <SavedGames />
      {otherGames.length > 0 && <section>
        <h2 className="room-heading">More games</h2>
        <div className="game-picker">{otherGames.map((tile) => renderTile(tile))}</div>
      </section>}
      {alternate.length > 0 && <details>
        <summary>Other installed games</summary>
        <div className="game-picker mt-2">{alternate.map((tile) => renderTile(tile))}</div>
      </details>}
      {!pending && !ordered.some((tile) => tile.source.kind === "private") &&
        <p className="text-xs text-muted" data-testid="private-pack-hint">{platform.native ? "To keep a game here, put it in private-packs inside the app’s data folder." : "The desktop app also reads private-packs in its data folder."}</p>}
    </Page>
  );
}
