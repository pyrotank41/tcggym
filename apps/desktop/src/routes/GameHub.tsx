import { OnePieceCards } from "../components/OnePieceCards.tsx";
import { useFormat, formatNotes, formatRules, isBetaFormat } from "../lib/formats.ts";
import { previousMatchKey } from "../lib/localStorageUpgrade.ts";
import { roundSetup, roundSettings } from "../lib/matchTimer.ts";
import { OnlineRoom } from "./OnlineRoom.tsx";
import { TimerSettingsPanel } from "../components/MatchTimer.tsx";
import { localId } from "../lib/localId.ts";
import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { ProgramLevel, DeckRulesInfo, GameMode, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { useArt, useGame, useLibrary, useProfile, useServices, useSettings } from "../app/context.tsx";
import { Button, Card, ErrorNote, Page } from "../components/Ui.tsx";
import { CardBack, CardFace } from "../components/CardFace.tsx";
import { deckWarnings, inferredRules, leaderOf, shortDeckName } from "../lib/decks.ts";
import { PROGRAM_LEVELS, currentBounty } from "../stores/profile.ts";
import { displayName, RulesBadge } from "./Home.tsx";
import { SavedGames } from "./SavedGames.tsx";

export const modeName = { program: "Play against a program", friend: "Play with a friend", ranked: "Ranked" };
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
  const pack = useLibrary((s) => s.pack);
  useEffect(() => {
    const source = profile.getState().lastGame;
    if (library.getState().pack || library.getState().loading || !source) return;
    void library.getState().load(source);
  }, [library, profile]);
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

function readyLabel(decks: LocalDeck[], deck: LocalDeck) {
  const label = shortDeckName(deck.name);
  return decks.some((item) => item !== deck && shortDeckName(item.name) === label) ? deck.name : label;
}

function PlaySetup({ pack, mode, format }: { pack: PackInfo; mode: GameMode; format?: string }) {
  const { client, game } = useServices();
  const nav = useNavigate();
  const advanced = useSettings((s) => s.advanced);
  const busy = useGame((s) => s.busy);
  const error = useGame((s) => s.error);
  const decks = useProfile((s) => s.decks[pack.game] ?? EMPTY_DECKS);
  const rules = useDeckRules(pack);
  const catalog = useMemo(() => new Map(pack.cards.map((card) => [card.id, card])), [pack]);
  const ready: LocalDeck[] = pack.decks;
  const options = [...ready, ...decks];
  const preference = JSON.stringify(["tcggym.match", pack.pack_id, pack.pack_version, mode]);
  const [last] = useState(() => {
    try {
      const value = JSON.parse(localStorage.getItem(preference) ??
        (mode === "program" ? localStorage.getItem(previousMatchKey(pack.pack_id, pack.pack_version)) : null) ?? "null");
      if (Array.isArray(value?.decks) && value.decks.length === pack.players && value.decks.every((id: unknown) => typeof id === "string"))
        return { decks: value.decks as string[], level: Object.hasOwn(PROGRAM_LEVELS, value.level) ? value.level as ProgramLevel : "regular" as const };
    } catch { /* A fresh matchup is always available without storage. */ }
    return null;
  });
  const [chosen, setPicks] = useState<string[] | null>(null);
  const picks = chosen ?? (last && last.decks.every((id) => options.some((deck) => deck.id === id))
    ? last.decks : Array.from({ length: pack.players }, (_, i) => options[i % options.length]?.id ?? ""));
  const [level, setLevel] = useState<ProgramLevel>(last?.level ?? "regular");
  const [seat, setSeat] = useState(0);
  const [seed, setSeed] = useState("");

  const friend = mode === "friend";
  const [setup, setSetup] = useState(() => roundSetup(friend));
  const showTimer = pack.game === "onepiece" && pack.players === 2;
  const timer = showTimer ? roundSettings(setup) : undefined;
  const selectedDecks = decks.filter((deck) => picks.includes(deck.id));
  const warnings = rules?.rules ? options.filter(d => picks.includes(d.id) && (format || selectedDecks.includes(d))).flatMap((deck) => deckWarnings(pack, formatRules(pack, rules.rules!, format), deck).map((warning) => `${deck.name} · ${warning}`)) : [];
  // A game with a built-in rules family has one fixed deck: nothing to choose, check or build.
  const fixed = !!pack.family;
  const disabled = timer === null || busy || (!fixed && !rules?.rules) || warnings.length > 0 || picks.some((id) => !options.some((deck) => deck.id === id));
  const start = async () => {
    if (disabled) return;
    const request = {
      pack_id: pack.pack_id, decks: picks, human_seat: friend ? 0 : seat,
      seed: mode !== "ranked" && advanced ? seed.trim() || null : null,
      hub: { match_id: localId(), mode, level, custom_decks: selectedDecks, format },
    };
    if (await game.getState().startHub(request, timer ?? undefined)) {
      try { localStorage.setItem(preference, JSON.stringify({ decks: picks, level })); } catch { /* Optional convenience. */ }
      void nav({ to: "/game" });
    }
  };
  return (
    <section className="match-setup" data-edited={(showTimer && setup.preset !== roundSetup(friend).preset) || !!chosen || !!seed || seat !== 0 || level !== (last?.level ?? "regular")} aria-label={friend ? "Pass and play" : mode === "ranked" ? "Ranked match" : "Program match"}>
      <h2 className="sr-only">{friend ? "Pass and play" : mode === "ranked" ? "Ranked match" : "Program match"}</h2>
      {mode === "ranked" && <p className="mb-3 text-sm text-muted">Local ladder · Official rules · Legal decks only</p>}
      {!fixed && <div className="matchup">
        {picks.map((id, i) => {
          const deck = options.find((item) => item.id === id);
          const leader = deck && rules?.rules ? leaderOf(deck, catalog, rules.rules) : undefined;
          const label = friend ? `Player ${i + 1} deck` : i === seat ? "Your deck" : pack.players === 2 ? "Opponent's deck" : `Opponent ${i + 1} deck`;
          const shortName = deck && ready.includes(deck) ? readyLabel(ready, deck) : deck?.name;
          return <div className="contender" key={i}>
            <div aria-hidden="true" className="contender-card">
              {leader ? <CardFace key={leader.id} pack={pack} info={leader} size="fill" hideText /> : <CardBack size="fill" />}
            </div>
            <div className="contender-copy">
              <label htmlFor={"deck-" + i}>{label}</label>
              <strong>{leader?.name.replace(/"([^"]+)"/g, " “$1” ") ?? shortName ?? "Choose a deck"}</strong>
              {leader && <span>{leader.id} · {leader.colors.join(" / ")}</span>}
              <select id={"deck-" + i} className={field} value={id} title={deck?.name}
                onChange={(e) => setPicks(picks.map((x, j) => i === j ? e.target.value : x))}>
              {!id && <option value="">Choose a deck</option>}
              {!!ready.length && <optgroup label="Ready-made">{ready.map((deck) => <option key={deck.id} value={deck.id}>{readyLabel(ready, deck)}</option>)}</optgroup>}
              {!!decks.length && <optgroup label="Your decks">{decks.map((deck) => <option key={deck.id} value={deck.id}>{deck.name}</option>)}</optgroup>}
              </select>
              {deck && deck.name !== shortName && <details className="deck-notes"><summary>Deck details</summary><small>{deck.name}</small></details>}
            </div>
          </div>;
        })}
        {picks.length === 2 && <button type="button" className="swap-decks" aria-label="Swap decks" title="Swap decks" onClick={() => setPicks([...picks].reverse())}>
          <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M4 8h16l-4-4M20 16H4l4 4"/></svg>
        </button>}
      </div>}
      <div className="setup-bottom">
      {fixed && <p className={`self-center text-sm text-muted${advanced ? "" : " row-span-8"}`}>{friend ? "Two players share this device and pass it between turns." : "You play against the built-in program."} First to 100 points wins the match. One standard 52-card deck.</p>}
      <div className="hub-form">
        {!friend && <>
          {!fixed && <label>Program level<select className={field} value={level} onChange={(e) => setLevel(e.target.value as ProgramLevel)}>
            {Object.entries(PROGRAM_LEVELS).map(([key, program]) => <option key={key} value={key}>{program.label}{mode === "ranked" ? ` · ${program.rating} bounty` : ""}</option>)}
          </select></label>}
          {advanced && <label>You play<select className={field} value={seat} onChange={(e) => setSeat(Number(e.target.value))}>
            {picks.map((_, i) => <option key={i} value={i}>{i === 0 ? "First seat" : i === 1 ? "Second seat" : `Seat ${i + 1}`}</option>)}
          </select></label>}
        </>}
        {advanced && mode !== "ranked" && <>
          <label>Seed <input className={field} inputMode="numeric" placeholder="Random" value={seed} onChange={(e) => setSeed(e.target.value)} /></label>
        </>}
      </div>
      {showTimer && <TimerSettingsPanel program={mode === "program"} setup={setup} onChange={setSetup} />}

      {!friend && !fixed && <p className="mt-2 text-sm text-muted">{PROGRAM_LEVELS[level].detail}</p>}
      {advanced && mode !== "ranked" && <p className="mt-2 text-xs text-muted">A fixed seed can reveal the deal. Leave it blank for a private random deal.</p>}
      {!options.length && <p className="mt-2 text-sm text-muted">Build or import a deck to play.</p>}
      {warnings.length > 0 && <ul className="mt-2 list-disc pl-5 text-sm text-bad">{warnings.map((warning) => <li key={warning}>{warning}</li>)}</ul>}
      <ErrorNote message={rules?.error ?? error} />
      <div className="setup-actions">
        <Button kind="primary" disabled={disabled} onClick={start}>{friend ? "Start pass and play" : mode === "ranked" ? "Start ranked match" : "Start match"}</Button>
        {!fixed && <Button onClick={() => nav({ to: "/decks" })}>Decks</Button>}
      </div>
      </div>
    </section>
  );
}

export function GameHub() {
  const pack = useSelectedPack();
  const { choices, format: picked, current, choose } = useFormat(pack);
  const loading = useLibrary((s) => s.loading);
  const error = useLibrary((s) => s.error);
  const active = useGame((s) => s.handover?.pack_id ?? (s.snapshot?.status !== "over" ? s.snapshot?.pack_id : undefined));
  const nav = useNavigate();
  const { art, platform, client } = useServices();
  const advanced = useSettings(s => s.advanced);
  const rooms = (import.meta.env.VITE_TCGGYM_ONLINE === "1" || (import.meta.env.DEV && advanced)) && platform.native && client.enterRoom && client.roomPosition &&
    pack?.bundled && !pack.family;
  const folder = useSettings((s) => s.artFolder);
  const artLocal = useArt((s) => s.local);
  const artKind = useArt((s) => s.kind);
  const storageError = useProfile((s) => s.storageError);
  const bounty = useProfile((s) => pack ? currentBounty(s.matches, pack.game) : 1000);
  const [mode, setMode] = useState<GameMode>("program");
  const casual = useSettings(s => pack && s.casualFormats[pack.pack_id]);
  // Ranked always plays the current Standard; a beta (test) format is only ever an explicit casual choice.
  const dated = mode === "ranked" && isBetaFormat(pack, picked) ? current : picked;
  const format = dated ?? (mode !== "ranked" && pack?.formats?.some(f => f.id === casual) ? casual || undefined : undefined);
  const [connect, setConnect] = useState(false);
  const canConnect = mode === "program" && pack?.players === 2 && !pack.family && !!client.connectProgram;

  useEffect(() => { void art.getState().refresh(pack); }, [art, pack, folder]);
  if (!pack) return <Page title="Game hub" actions={<Button onClick={() => nav({ to: "/" })}>All games</Button>}>
    <ErrorNote message={error} /><p className="text-muted">{loading ? "Loading the game…" : "Choose a game to open its hub."}</p>
  </Page>;
  return (
    <Page title={displayName(pack)} actions={<Button onClick={() => nav({ to: "/" })}>All games</Button>}>
      <div className="hub-intro">

        <RulesBadge pack={pack} />
        {!pack.family && <button type="button" className="hub-bounty" onClick={() => nav({ to: "/bounty" })}><span>Bounty</span><strong>{bounty.toLocaleString()}</strong></button>}
      </div>
      {pack.pack_id === "onepiece-ruleset" && platform.art?.cardData && <OnePieceCards />}
      {storageError && <ErrorNote message="Local storage is unavailable. Changes will last until you close this window." />}
      {active === pack.pack_id && <Button kind="primary" className="self-start" onClick={() => nav({ to: "/game" })}>Back to your game</Button>}
      {choices.length > 0 && <label className="my-3 flex items-center gap-3 text-sm">Format
        <select className={field} value={format} disabled={mode === "ranked"} onChange={e => choose(e.target.value)}>
          {choices.map(c => <option key={c.id} value={c.id}>{c.label}</option>)}
        </select>
      </label>}
      {mode !== "ranked" && <FormatNotes pack={pack} format={format} />}
      <div role="group" aria-label="Play mode" className="hub-modes">
        {(Object.keys(modeName) as GameMode[]).filter((key) => key !== "ranked" || (pack.players === 2 && !pack.family)).map((key) => <button type="button" key={key} className="hub-mode" aria-label={modeName[key]} aria-pressed={mode === key} onClick={() => { if (key === "ranked") choose(""); setMode(key); }}>
          <strong>{modeName[key]}</strong><span>{key === "program" ? "Practise at your pace" : key === "friend" ? "Share this device" : "Play for bounty"}</span>
        </button>)}
      </div>
      {canConnect && <div className="my-3 flex flex-wrap gap-2" role="group" aria-label="Opponent">
        <Button aria-pressed={!connect} kind={!connect ? "primary" : "plain"} onClick={() => setConnect(false)}>Built-in program</Button>
        <Button aria-pressed={connect} kind={connect ? "primary" : "plain"} onClick={() => setConnect(true)}>Connect a program</Button>
      </div>}
      {canConnect && connect ? <OnlineRoom format={format} key={pack.pack_id} pack={pack} onDevice /> :
      <PlaySetup format={format} key={`${pack.pack_id}:${pack.pack_version}:${mode}`} pack={pack} mode={mode} />}
      {mode === "friend" && (rooms ? <OnlineRoom format={format} key={pack.pack_id} pack={pack} /> : <Card title="Online friend rooms"><p className="text-sm text-muted">Coming soon. For now, take turns on the same device.</p></Card>)}
      <div className="hub-tools flex flex-wrap gap-2">
        {!pack.family && <Button onClick={() => nav({ to: "/bounty" })}>Bounty log</Button>}
        <Button onClick={() => nav({ to: "/game-replays" })}>Replays</Button>
        <Button onClick={() => nav({ to: "/pack" })}>Game info</Button>
        {platform.art?.library && pack.art !== "own-faces" && <Button onClick={() => nav({ to: "/settings" })}>
          {artLocal && artLocal.present < artLocal.total ? "Add missing art (" + (artLocal.total - artLocal.present).toLocaleString() + ")" : "Card art"}
        </Button>}
        {!platform.art?.library && platform.art && pack.art_source && artLocal?.present === 0 && artKind !== "running" &&
          <p className="self-center text-sm text-muted" data-testid="art-prompt">Card art not downloaded yet. <button type="button" className="underline" onClick={() => nav({ to: "/settings" })}>Get it in Settings</button></p>}
      </div>
      <SavedGames packId={pack.pack_id} />
    </Page>
  );
}
