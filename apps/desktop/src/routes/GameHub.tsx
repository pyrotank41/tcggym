import { formatNotes, isBetaFormat } from "../lib/formats.ts";
import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { DeckRulesInfo, GameMode, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { useArt, useGame, useLibrary, useProfile, useServices, useSettings, useVisiblePack } from "../app/context.tsx";
import { Button, ErrorNote } from "../components/Ui.tsx";
import { inferredRules } from "../lib/decks.ts";
import { OnePieceCards } from "../components/OnePieceCards.tsx";
import { RulesBadge } from "./Home.tsx";

export const modeName: Record<GameMode, string> = { program: "Play against a program", friend: "Play with a friend", ranked: "Ranked", solo: "Solo practice" };
export const EMPTY_DECKS: LocalDeck[] = [];
export const field = "hub-field";

/** "About this format": the format's short notes for players (test formats mark readings still to be confirmed). */
export function FormatNotes({ pack, format }: { pack: PackInfo; format?: string }) {
  const notes = formatNotes(pack, format);
  const beta = isBetaFormat(pack, format);
  if (!notes.length && !beta) return null;
  return <details className="mb-3 text-sm" data-testid="format-notes">
    <summary>About this format</summary>
    {beta && <p className="mt-1 text-muted">A test format from the beta rules. It is never used for ranked games.</p>}
    {notes.length > 0 && <ul className="mt-1 list-disc pl-5 text-muted">{notes.map(note => <li key={note}>{note}</li>)}</ul>}
  </details>;
}

export function useSelectedPack() {
  const { library, profile } = useServices();
  const advanced = useSettings(s => s.advanced);
  const pack = useVisiblePack();
  useEffect(() => {
    const source = profile.getState().lastGame;
    if (library.getState().pack || library.getState().loading || !source) return;
    if (!advanced && (source.kind === "private" || source.kind === "folder")) return;
    void library.getState().load(source);
  }, [advanced, library, profile]);
  return pack;
}

export function useDeckRules(pack: PackInfo | null) {
  const { client } = useServices();
  const [loaded, setLoaded] = useState<{ pack: PackInfo; rules?: DeckRulesInfo; error?: string } | null>(null);
  useEffect(() => {
    if (!pack) return;
    let live = true;
    void (client.hubRules ? client.hubRules(pack.pack_id) : Promise.resolve(inferredRules(pack))).then(
      (rules) => { if (live) setLoaded({ pack, rules }); },
      (e: unknown) => { if (live) setLoaded({ pack, error: e instanceof Error ? e.message : String(e) }); },
    );
    return () => { live = false; };
  }, [client, pack]);
  return loaded?.pack === pack ? loaded : null;
}

/**
 * What the Play tab keeps below the ways to play: "Back to your game", a storage warning, and the card
 * pictures prompt.
 */
export function PlayExtras() {
  const pack = useSelectedPack();
  const loading = useLibrary((s) => s.loading);
  const error = useLibrary((s) => s.error);
  const active = useGame((s) => s.handover?.pack_id ?? (s.snapshot?.status !== "over" ? s.snapshot?.pack_id : undefined));
  const nav = useNavigate();
  const { art, platform } = useServices();
  const folder = useSettings((s) => s.artFolder);
  const artLocal = useArt((s) => s.local);
  const artKind = useArt((s) => s.kind);
  const storageError = useProfile((s) => s.storageError);
  useEffect(() => { void art.getState().refresh(pack); }, [art, pack, folder]);
  if (!pack) return <div className="mx-auto w-full max-w-6xl px-4">
    <ErrorNote message={error} /><p className="text-muted">{loading ? "Loading the game…" : "Choose a game to open its hub."}</p>
    <Button onClick={() => nav({ to: "/" })}>All games</Button>
  </div>;
  return <div className="play-extras">
    <div className="play-versions"><RulesBadge pack={pack} /></div>
    {pack.pack_id === "onepiece-ruleset" && platform.art?.cardData && <OnePieceCards />}
    {storageError && <ErrorNote message="Local storage is unavailable. Changes will last until you close this window." />}
    {active === pack.pack_id && <Button kind="primary" className="self-start" onClick={() => nav({ to: "/game" })}>Back to your game</Button>}
    {!platform.art?.library && platform.art && pack.art_source && artLocal?.present === 0 && artKind !== "running" &&
      <p className="text-sm text-muted" data-testid="art-prompt">Card art not downloaded yet. <button type="button" className="underline" onClick={() => { art.setState({ openPictures: true }); void nav({ to: "/hub", search: { tab: "settings" } }); }}>Get it in Game settings</button></p>}
  </div>;
}
