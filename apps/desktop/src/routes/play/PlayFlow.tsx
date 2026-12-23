import { canPlayOnline } from "../../stores/account.ts";
import { useMemo, useState } from "react";
import { Link, useLocation, useNavigate, useSearch } from "@tanstack/react-router";
import type { CardInfo, DeckRulesInfo, GameMode, LocalDeck, PackInfo, ProgramLevel } from "@tcggym/engine-client";
import { useAccount, useGame, useLibrary, useProfile, useRoom, useServices, useSettings } from "../../app/context.tsx";
import { PLAY_MODE_INFO, type PlayModeId } from "../../app/nav.ts";
import { ComingSoon } from "../../components/ComingSoon.tsx";
import { CardBack, CardFace } from "../../components/CardFace.tsx";
import { LeaderMark } from "../../components/LeaderMark.tsx";
import { DeckShowcase } from "../../components/DeckShowcase.tsx";
import { ImportDeckSheet } from "../../components/deck/ImportDeck.tsx";
import { Button, ErrorNote } from "../../components/Ui.tsx";
import { deckWarnings, includedLabel, leaderOf, shortDeckName } from "../../lib/decks.ts";
import { includedDecks } from "../../lib/includedDecks.ts";
import { formatGroups, formatRules, shortFormat } from "../../lib/formats.ts";
import { localId } from "../../lib/localId.ts";
import { listingText } from "../../lib/listing.ts";
import { roundLabels, roundSettings } from "../../lib/matchTimer.ts";
import { ResumeGame, useSavedGames } from "../SavedGames.tsx";
import { BUILTIN_OPPONENT, PROGRAM_LEVELS } from "../../stores/profile.ts";
import { EMPTY_DECKS, FormatNotes, useDeckRules } from "../GameHub.tsx";
import { StartSession } from "./SessionSetup.tsx";
import { PlayTab } from "./PlayTab.tsx";
import { RoomConflict } from "../../components/RoomPresence.tsx";
import { onlineTable } from "../../stores/room.ts";
import { OnlineRoom } from "../OnlineRoom.tsx";
import { localOnly } from "../../lib/games.ts";
import { usePrograms, type Program } from "./usePrograms.ts";
import { PlayStatus } from "./PlayStatus.tsx";
import type { AppMatch } from "../../stores/game.ts";
import "../../play.css";

declare module "@tanstack/react-router" {
  interface HistoryState { playAgain?: AppMatch }
}

export type Step = 1 | 2 | 3;
export type Clock = "off" | "championship";
export const CLOCK_LABEL: Record<Clock, string> = { off: "Untimed", championship: roundLabels.championship };
/** Untimed is Off; the timed option uses the referee's 30-minute preset (30 minutes plus 5 minutes extra time). */
export const clockSettings = (clock: Clock) => roundSettings({ preset: clock, minutes: "30" });

interface DeckRow { deck: LocalDeck; ready: boolean; leader?: CardInfo; problems: string[] }

/** Every deck the player may pick, in the deck library's order: their own, then the ones that came with the game. */
function useDeckRows(pack: PackInfo, rules: DeckRulesInfo | undefined, format: string | undefined): DeckRow[] {
  const own = useProfile((s) => s.decks[pack.game] ?? EMPTY_DECKS);
  const catalog = useMemo(() => new Map(pack.cards.map((card) => [card.id, card])), [pack]);
  return useMemo(() => {
    const applied = rules && formatRules(pack, rules, format);
    const row = (deck: LocalDeck, ready: boolean) => ({ deck, ready, leader: applied ? leaderOf(deck, catalog, applied) : undefined,
      problems: applied ? deckWarnings(pack, applied, deck) : [] });
    return [...own.map((deck) => row(deck, false)), ...(rules ? includedDecks(pack, rules, format) : pack.decks).map((deck) => row(deck, true))];
  }, [own, catalog, pack, rules, format]);
}

const deckLabel = (row: DeckRow) => row.ready ? shortDeckName(row.deck.name) : row.deck.name;
const matches = (row: DeckRow, query: string) => {
  const q = query.trim().toLowerCase();
  return !q || row.deck.name.toLowerCase().includes(q) || !!row.leader?.name.toLowerCase().includes(q) || !!row.leader?.id.toLowerCase().includes(q);
};

/** A search box over decks. Decks not allowed in the format wait behind a button; a search finds them too, greyed out. */
export function DeckList({ pack, rows, selected, formatName, onPick, onView, label, testId }: {
  pack: PackInfo;
  rows: DeckRow[];
  selected?: string;
  formatName: string;
  onPick: (row: DeckRow) => void;
  onView?: (row: DeckRow) => void;
  label: string;
  testId?: string;
}) {
  const { settings } = useServices();
  const view = useSettings(s => s.deckView);
  const [query, setQuery] = useState("");
  const [all, setAll] = useState(false);
  const found = rows.filter((row) => matches(row, query));
  const allowed = found.filter((row) => !row.problems.length);
  const others = found.filter((row) => row.problems.length);
  const open = all || !!query.trim();
  const shown = open ? [...allowed, ...others] : allowed;
  return <div className="play-decklist" data-testid={testId}>
    <div className="play-decklist-head">
      <input className="hub-field play-search" type="search" aria-label={`Search ${label}`} placeholder="Search your decks or leaders…"
        value={query} onChange={(e) => setQuery(e.target.value)} />
      <div role="group" aria-label="Show decks as" className="play-switch">
        <button type="button" aria-pressed={view === "list"} onClick={() => settings.getState().set({ deckView: "list" })}>List</button>
        <button type="button" aria-pressed={view === "cards"} onClick={() => settings.getState().set({ deckView: "cards" })}>Cards</button>
      </div>
    </div>
    <ul role="list" aria-label={label} data-view={view}>
      {shown.map((row) => {
        const blocked = row.problems.length > 0;
        const tip = blocked ? `Not allowed in ${formatName}` : undefined;
        return <li key={row.deck.id} className="play-deck-row" data-selected={selected === row.deck.id || undefined}
          onContextMenu={onView ? (e) => { e.preventDefault(); onView(row); } : undefined}>
          <button type="button" className="play-pick" aria-disabled={blocked || undefined} title={tip}
            aria-pressed={selected === row.deck.id}
            onClick={() => { if (!blocked) onPick(row); }}>
            {view === "cards" ? <span className="deck-art" aria-hidden="true">
              {row.leader ? <CardFace pack={pack} info={row.leader} size="fill" hideText /> : <CardBack size="fill" />}
            </span> : <LeaderMark pack={pack} card={row.leader} />}
            <strong>{deckLabel(row)}</strong>
            <span className="text-muted">{[row.ready ? includedLabel(row.deck) : undefined, row.leader?.name].filter(Boolean).join(" · ") || "Your deck"}</span>
            {blocked && <span className="deck-restriction">{tip}</span>}
          </button>
          {onView && <button type="button" className="play-view" onClick={() => onView(row)} aria-label={`View cards of ${deckLabel(row)}`}>View cards</button>}
        </li>;
      })}
      {!shown.length && <li className="text-sm text-muted">{others.length ? `None of your decks is allowed in ${formatName}.` : rows.length ? <>No deck matches. <button type="button" className="underline" onClick={() => setQuery("")}>Clear search</button></> : "Build or import a deck to play."}</li>}
    </ul>
    {!query.trim() && others.length > 0 && <button type="button" className="play-more" aria-expanded={all} onClick={() => setAll(!all)}>
      {all ? "Hide" : "Show"} decks not allowed in {formatName} ({others.length})</button>}
  </div>;
}

function Chips<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: [T, string, string?][]; onChange: (v: T) => void }) {
  return <div role="radiogroup" aria-label={label} className="play-chips">
    <span className="play-chips-label">{label}</span>
    {options.map(([id, text, detail]) => <button type="button" role="radio" key={id} aria-checked={value === id} className="play-chip" title={detail} onClick={() => onChange(id)}>{text}</button>)}
  </div>;
}

/** Continue shows local saves. The header returns to an open room. */
function ContinueStrip({ pack, mode }: { pack: PackInfo; mode: GameMode }) {
  const { game, library } = useServices();
  const { saves, active } = useSavedGames();
  const error = useGame(s => s.error);
  const listError = useLibrary(s => s.error);
  const shown = saves.filter(s => s.pack_id === pack.pack_id && s.mode === mode);
  if (!shown.length) return <ErrorNote message={listError} onClose={library.getState().clearError} />;
  return <section className="play-continue" aria-label="Continue">
    <ErrorNote message={listError} onClose={library.getState().clearError} />
    <ErrorNote message={error} onClose={game.getState().clearError} />
    {shown.map(save => <div key={save.id} className="play-continue-item">
      <span title={listingText(save)}>{listingText(save)}</span>
      <ResumeGame id={save.id} active={active} compact />
    </div>)}
  </section>;
}

/** The modes this flow can start today, and the engine mode each one uses. */
const ENGINE_MODE: Partial<Record<PlayModeId, GameMode>> = { builtin: "program", solo: "solo", "friend-local": "friend" };

export function PlayFlow({ mode, pack }: { mode: PlayModeId; pack: PackInfo | null }) {
  const { client, platform } = useServices();
  const advancedPlay = useSettings(s => s.advanced);
  const player = useAccount(s => s.status);
  const signedIn = canPlayOnline(player);
  const [inRoom, setInRoom] = useState(false);
  const attached = useRoom(s => s.attached);
  const waiting = useRoom(s => !!s.lobby && !s.lobby.ended);
  const between = useRoom(s => !!s.lobby?.between && !s.lobby.ended);
  const starting = useRoom(s => !!s.lobby?.status?.started);
  const restoring = useRoom(s => s.restoring);
  const playing = useGame(onlineTable);
  const online = PLAY_MODE_INFO[mode].online || mode === "app";
  const { program } = useSearch({ from: "/play/$mode" });
  const requested = mode === "app" && program;
  const programs = usePrograms(requested && pack ? pack : undefined);
  const opponent = programs?.find(p => p.id === requested);
  const info = opponent ? { title: opponent.name, subtitle: "Your app" } : PLAY_MODE_INFO[mode];
  if (!attached && (playing || starting || between || (waiting && online))) {
    return <>
      <div inert><PlayTab /></div>
      <RoomConflict local={!online} />
    </>;
  }
  // A named app is always hosted. The unqualified app route also supports a local process.
  if ((requested || mode === "friend-online") && !signedIn && pack?.online_rooms) {
    return <section className="play-flow">
      <Link to="/hub" className="play-back">← Play</Link>
      <p className="play-locked">{player?.blocked ? "This account can’t play online." :
        player ? "Confirm your agreement to play online." : "Sign in to play online."}{" "}
        <Link to="/profile" className="underline">{player ? "Profile" : "Sign in"}</Link>
      </p>
    </section>;
  }
  if (!restoring && signedIn && pack?.online_rooms && platform.native && client.sessionCatalog &&
      (import.meta.env.VITE_TCGGYM_ONLINE === "1" || (import.meta.env.DEV && advancedPlay)) &&
      (mode === "friend-online" || opponent)) {
    return <section className="play-flow" data-mode={mode}>
      <StartSession key={opponent?.id ?? "friend"} pack={pack} program={opponent} />
    </section>;
  }
  return <section className="play-flow" aria-label={mode.startsWith("friend-") ? `${info.title} · ${info.subtitle}` : info.title} data-mode={mode}>
    {!inRoom && <header className="play-flow-head">
      <Link to="/hub" className="play-back">← Play</Link>
      <h2>{info.title}</h2>
      <span className="gym-sub">{info.subtitle}</span>
    </header>}
    {restoring && online ? <PlayStatus>Checking for an open room…</PlayStatus> :
      !pack ? <p className="text-muted">Choose a game first.</p> :
      (mode === "friend-online" || mode === "app") && !pack.online_rooms ? <p className="play-locked">{localOnly}</p> :
      requested && !opponent ? <PlayStatus state={programs ? "unavailable" : "pending"}>{programs ? "This opponent is unavailable." : "Finding opponent…"}</PlayStatus> :
      <Flow key={`${pack.pack_id}:${mode}:${opponent?.id ?? ""}`} mode={mode} pack={pack} opponent={opponent} inRoom={inRoom} onRoomChange={setInRoom} />}
  </section>;
}

function Flow({ mode, pack, opponent, inRoom, onRoomChange }: { inRoom: boolean; onRoomChange(value: boolean): void; mode: PlayModeId; pack: PackInfo; opponent?: Program }) {
  const { profile } = useServices();
  const nav = useNavigate();
  const signedIn = useAccount(s => canPlayOnline(s.status));
  const remembered = useProfile((s) => s.picks[pack.game]);
  const rules = useDeckRules(pack);
  const groups = formatGroups(pack);
  // A game with a built-in rules family (Gin Rummy) has one fixed deck: straight to the opponent.
  const fixed = !!pack.family;
  const engineMode = ENGINE_MODE[mode];
  // Only the result's Play again action skips the first two steps.
  const previous = useLocation({ select: location => location.state.playAgain });
  const again = previous && opponent?.id === previous.id && pack.pack_id === previous.packId &&
    (previous.format ? groups.all.some(c => c.id === previous.format) : !groups.all.length) ? previous : undefined;
  const [step, setStep] = useState<Step>(fixed || again ? 3 : 1);
  const [back, setBack] = useState(false);
  const [format, setFormat] = useState<string | undefined>(() =>
    again ? again.format : groups.all.some((c) => c.id === remembered?.format) ? remembered!.format : undefined);
  const [deckId, setDeckId] = useState<string | undefined>(again?.deckId ?? remembered?.deckId);
  // `use` belongs to the list the deck was opened from: another player's list must not change your deck.
  const [viewing, setViewing] = useState<{ row: DeckRow; use: (row: DeckRow) => void } | null>(null);
  const [importing, setImporting] = useState(false);
  const [imported, setImported] = useState<string | null>(null);
  // Joining a room whose format the deck isn't allowed in: the room's format is locked until a deck is picked.
  const [locked, setLocked] = useState<{ format: string; code: string } | null>(null);
  const [moreFormats, setMoreFormats] = useState(() => groups.more.some((c) => c.id === format));
  const rows = useDeckRows(pack, rules?.rules, format);
  const formatName = format ? shortFormat(groups.all.find((c) => c.id === format)?.label ?? format) : "Open";
  const mine = rows.find((row) => row.deck.id === deckId);
  const rememberedRow = rows.find((row) => row.deck.id === remembered?.deckId);
  // The remembered deck isn't allowed here: say so, and pre-select nothing.
  const notAllowed = !!rules?.rules && !!rememberedRow && rememberedRow.problems.length > 0 && deckId === remembered?.deckId;
  const selectedDeck = notAllowed ? undefined : mine && !mine.problems.length ? mine.deck.id : undefined;

  const online = PLAY_MODE_INFO[mode].online;
  if (mode === "bounty" || mode === "quick") return <OnlinePreview bounty={mode === "bounty"} />;
  if (online && !signedIn) return <p className="play-locked">Sign in to play online. <Link to="/profile" className="underline">Sign in</Link></p>;

  const go = (next: Step) => { setBack(next < step); setStep(next); };
  const pickFormat = (id: string | undefined) => {
    setFormat(id);
    profile.getState().remember(pack.game, { format: id ?? "" });
    go(2);
  };
  const pickDeck = (row: DeckRow) => {
    setDeckId(row.deck.id);
    if (locked) setLocked({ ...locked, format: "" });
    profile.getState().remember(pack.game, { deckId: row.deck.id });
    go(3);
  };
  const stepName = step === 1 ? "Pick a format" : step === 2 ? "Pick a deck" : "Pick an opponent";
  const trail: [Step, string][] = [];
  if (!fixed && step > 1 && !locked?.format) trail.push([1, formatName]);
  if (!fixed && step > 2 && mine) trail.push([2, deckLabel(mine)]);

  const formatButton = (id: string | undefined, label: string) =>
    <button type="button" key={id ?? "open"} className="play-pick play-format" aria-pressed={format === id}
      onClick={() => pickFormat(id)}>
      <strong>{label.split(" · ")[0]?.replace(/^Standard Regulation$/, "Standard")}</strong>
      <span className={label.endsWith(" · Beta") ? "app-tag for-game" : "text-muted"}>{id?.startsWith("extra-") ? "No block rotation: older cards allowed." :
        label.endsWith(" · Current") ? "Current block rotation and ban list." : label.split(" · ").slice(1).join(" · ")}</span>
    </button>;

  return <>
    {engineMode && (step === 1 || fixed) && <ContinueStrip pack={pack} mode={engineMode} />}
    {!inRoom && <nav className="play-trail" aria-label="Steps">
      {!fixed && step > 1 && !(locked?.format && step === 2) && <button type="button" className="play-step-back" onClick={() => go((step - 1) as Step)}>← Back</button>}
      <ol aria-live="polite" aria-atomic="true">
        {trail.map(([to, label]) => <li key={to}><button type="button" className="play-trail-pick" onClick={() => go(to)}>{label}</button><span aria-hidden="true"> › </span></li>)}
        <li aria-current="step">{stepName}{!fixed && <span className="gym-sub">{` · ${step} of 3`}</span>}</li>
      </ol>
    </nav>}
    <div className={inRoom ? "play-step" : `gym-panel play-step ${back ? "play-step-in-back" : "play-step-in"}`} key={step} data-step={step}>
      {!(step === 3 && mode === "friend-online") && <h3>{step === 1 ? "What do you want to play?" : step === 2 ? "Which deck?" : "Who are you playing?"}</h3>}
      {step === 2 && <p className="gym-sub">{`Pick a deck for ${formatName}.`}</p>}
      {step === 1 && <section aria-label="Pick a format" className="play-formats">
        {groups.all.length === 0 ? formatButton(undefined, "Open · every card in this game") : <>
          {groups.main.map((c) => formatButton(c.id, c.label))}
          {groups.more.length > 0 && (moreFormats ? groups.more.map((c) => formatButton(c.id, c.label)) :
            <button type="button" className="play-more" onClick={() => setMoreFormats(true)}>More formats</button>)}
          <div className="play-divider" role="separator">Special events · limited time</div>
          <ComingSoon className="play-event"><strong>Heroines Battle</strong><span>Event format</span></ComingSoon>
          {groups.events.map((c) => formatButton(c.id, c.label + " · Beta"))}
        </>}
        <FormatNotes pack={pack} format={format} />
      </section>}
      {step === 2 && <section aria-label="Pick a deck">
        {locked?.format && <p className="play-note" role="note">The room plays {formatName}. Pick a deck allowed there.</p>}
        {notAllowed && !locked?.format && <p className="play-note" role="note">{deckLabel(rememberedRow!)} isn't allowed in {formatName}. Pick another deck for this game.</p>}
        {!rules?.rules && !rules?.error && <PlayStatus>Checking decks…</PlayStatus>}
        <ErrorNote message={rules?.error ?? null} />
        {(rules?.rules || rules?.error) && <DeckList pack={pack} rows={rows} selected={selectedDeck} formatName={formatName} label="Your deck" onPick={pickDeck} onView={(row) => setViewing({ row, use: pickDeck })} />}
        <div className="play-import">
          <p className="gym-sub">Tip: right-click a deck to see its cards.</p>
          <Button disabled={!rules?.rules} onClick={() => { setImported(null); setImporting(true); }}>Import a deck</Button>
          {imported && <span role="status" className="text-sm text-muted">Saved {imported}. It's in the list above.</span>}
        </div>
      </section>}
      {step === 3 && again && (!rules?.rules || !mine || mine.problems.length) ?
        <PlayStatus state={rules?.error || rules?.rules ? "unavailable" : "pending"}>{rules?.error ?? (!rules?.rules ? "Checking decks…" : "That deck is no longer available in this format. Go back to pick another deck.")}</PlayStatus> :
        step === 3 && <OpponentStep inRoom={inRoom} onRoomChange={onRoomChange} mode={mode} app={opponent} pack={pack} format={format} formatName={formatName} mine={fixed ? undefined : mine}
        rows={rows} onView={(row, use) => setViewing({ row, use })} joinCode={locked?.code}
        onDeckNotAllowed={(roomFormat, code) => { setFormat(roomFormat); setLocked({ format: roomFormat, code }); go(2); }} />}
    </div>
    {importing && rules?.rules && <ImportDeckSheet pack={pack} rules={rules.rules} onClose={() => setImporting(false)}
      onSaved={(deck) => { setImporting(false); setImported(deck.name); setDeckId(deck.id); }} />}
    {viewing && <DeckShowcase pack={pack} deck={viewing.row.deck} rules={rules?.rules && formatRules(pack, rules.rules, format)} formatLabel={formatName}
      others={rows.filter((r) => !r.ready).map((r) => r.deck)} readyMade={viewing.row.ready} onClose={() => setViewing(null)}
      onEdit={() => { setViewing(null); void nav({ to: "/hub", search: { tab: "decks" }, state: { editDeck: { id: viewing.row.deck.id, format } } }); }}
      onUse={viewing.row.problems.length ? undefined : () => { setViewing(null); viewing.use(viewing.row); }} />}
  </>;
}

/** Step 3: the mode's own panel, the clock and the main button. */
function OpponentStep({ mode, app, inRoom, onRoomChange, pack, format, formatName, mine, rows, onView, joinCode, onDeckNotAllowed }: {
  mode: PlayModeId; app?: Program; pack: PackInfo; format?: string; formatName: string; mine?: DeckRow; rows: DeckRow[];
  onView: (row: DeckRow, use: (row: DeckRow) => void) => void;
  joinCode?: string;
  inRoom: boolean;
  onRoomChange(value: boolean): void;
  onDeckNotAllowed: (format: string, code: string) => void;
}) {
  const rules = useDeckRules(pack);
  const { client, game, platform } = useServices();
  const nav = useNavigate();
  const advanced = useSettings((s) => s.advanced);
  const busy = useGame((s) => s.busy);
  const error = useGame((s) => s.error);
  const fixed = !!pack.family;
  const engineMode = ENGINE_MODE[mode];
  const signedIn = useAccount(s => canPlayOnline(s.status));
  const soloClock = useSettings(s => s.soloClock);
  const [clock, setClock] = useState<Clock>(mode === "solo" && soloClock ? "championship" : "off");
  const [level, setLevel] = useState<ProgramLevel>("regular");
  const [their, setTheir] = useState<"pick" | "leader">("pick");
  const [leader, setLeader] = useState<string | undefined>();
  const [otherId, setOtherId] = useState<string | undefined>();
  const pickOther = (row: DeckRow) => setOtherId(row.deck.id);
  const [name, setName] = useState("");
  const [seed, setSeed] = useState("");
  const showClock = pack.life_tiebreaks && pack.players === 2;
  const legal = rows.filter((row) => !row.problems.length);
  const leaders = useMemo(() => {
    const seen = new Map<string, CardInfo>();
    for (const row of legal) if (row.leader && !seen.has(row.leader.id)) seen.set(row.leader.id, row.leader);
    return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name));
  }, [legal]);
  const [leaderQuery, setLeaderQuery] = useState("");
  const filteredLeaders = leaders.filter(l =>
    [l.name, ...l.colors].join(" ").toLowerCase().includes(leaderQuery.trim().toLowerCase()));

  // Release builds turn online rooms on; developer builds only with Advanced.
  const rooms = (import.meta.env.VITE_TCGGYM_ONLINE === "1" || (import.meta.env.DEV && advanced)) &&
    platform.native && client.enterRoom && client.roomPosition && pack.online_rooms;
  if (mode === "friend-online") {
    if (!rooms) return <ComingSoon label="Online rooms need the desktop app"><p>Create room</p></ComingSoon>;
    return <section aria-label={inRoom ? undefined : "Pick an opponent"} className={inRoom ? undefined : "play-opponent"}>
      <OnlineRoom onRoomChange={onRoomChange} pack={pack} format={format} initialDeck={mine?.deck.id} initialCode={joinCode} onDeckNotAllowed={onDeckNotAllowed}
        deckAllowed={(id, roomFormat) => {
          const deck = rows.find((row) => row.deck.id === id)?.deck;
          return !deck || !rules?.rules || deckWarnings(pack, formatRules(pack, rules.rules, roomFormat), deck).length === 0;
        }} />
    </section>;
  }
  if (mode === "app") return <section aria-label="Pick an opponent" className="play-opponent">
    {app && <OnlineRoom pack={pack} format={format} initialDeck={mine?.deck.id} opponent={app} />}
    {!app && advanced && rooms && signedIn &&
      <OnlineRoom pack={pack} format={format} initialDeck={mine?.deck.id} programCode />}
    {!app && advanced && pack.online_rooms && client.connectProgram &&
      <details className="play-advanced"><summary>Connect a program (Advanced)</summary>
        <OnlineRoom pack={pack} format={format} initialDeck={mine?.deck.id} onDevice />
      </details>}
  </section>;

  const other = rows.find((row) => row.deck.id === otherId);
  // "Let it pick" chooses at Start, so nothing on screen can reveal the deck before the game begins.
  const hiddenPick = () => {
    const pool = their === "leader" ? legal.filter((row) => row.leader?.id === leader) : legal.filter((row) => row.ready);
    const from = pool.length ? pool : legal;
    return from[Math.floor(Math.random() * from.length)]?.deck;
  };
  const needsOther = mode === "solo" || mode === "friend-local";
  const ready = fixed || (!!mine && !mine.problems.length && (needsOther ? !!other && !other.problems.length : their === "pick" ? legal.length > 0 : !!leader));
  const start = async () => {
    if (!ready || busy || !engineMode) return;
    const opponent = fixed ? undefined : needsOther ? other!.deck : hiddenPick();
    if (!fixed && !opponent) return;
    const decks = fixed ? Array.from({ length: pack.players }, (_, i) => pack.decks[i % pack.decks.length]?.id ?? "") : [mine!.deck.id, opponent!.id];
    const own = rows.filter((row) => !row.ready && (row.deck.id === mine?.deck.id || row.deck.id === opponent?.id)).map((row) => row.deck);
    const timer = showClock ? clockSettings(clock) ?? undefined : undefined;
    const request = {
      pack_id: pack.pack_id, decks, human_seat: 0, seed: advanced ? seed.trim() || null : null,
      hub: { match_id: localId(), mode: engineMode, level, custom_decks: own, format,
        ...(mode === "friend-local" && name.trim() && { player_names: ["", name.trim().slice(0, 24)] }) },
    };
    if (await game.getState().startHub(request, timer)) void nav({ to: "/game" });
  };

  return <section aria-label="Pick an opponent" className="play-opponent">
    {mode === "builtin" && <>
      <div className="play-builtin" title={BUILTIN_OPPONENT.detail}>
        <span className="app-logo included" aria-hidden="true">T</span>
        <div><strong>{BUILTIN_OPPONENT.name}</strong><p className="gym-sub">{BUILTIN_OPPONENT.tag}</p></div>
      </div>
      {!fixed && <>
        <Chips label="Level" value={level} onChange={setLevel}
          options={Object.entries(PROGRAM_LEVELS).map(([id, l]) => [id as ProgramLevel, l.label, l.detail])} />

        <Chips label="Their deck" value={their} onChange={setTheir} options={[["pick", "Let the computer pick"], ["leader", "Choose a leader"]]} />
        {their === "leader" && <div className="play-decklist">
          <input className="hub-field play-search" type="search" aria-label="Search leaders" placeholder="Search leaders…"
            value={leaderQuery} onChange={(e) => setLeaderQuery(e.target.value)} />
          <ul role="list" aria-label="Leaders">
            {filteredLeaders
              .map((l) => <li key={l.id}><button type="button" className="play-pick" aria-pressed={leader === l.id} onClick={() => setLeader(l.id)}>
                <LeaderMark card={l} pack={pack} /><strong>{l.name}</strong><span className="text-muted">{l.colors.join(" / ")}</span></button></li>)}
            {leaders.length > 0 && !filteredLeaders.length && <li className="gym-sub">No leader matches. <button type="button" className="underline" onClick={() => setLeaderQuery("")}>Clear search</button></li>}
            {!leaders.length && <li className="text-sm text-muted">No leader has a deck allowed in {formatName}.</li>}
          </ul>
        </div>}
      </>}
    </>}
    {mode === "friend-local" && <>
      <p className="text-sm text-muted">Pass the computer between turns. Each player's hand stays hidden from the other.</p>
      <label className="play-field">Player 2's name<input className="hub-field" maxLength={24} placeholder="Player 2" value={name} onChange={(e) => setName(e.target.value)} /></label>
      {!fixed && <><h3 className="play-subhead">Player 2's deck</h3>
        <DeckList pack={pack} rows={rows} selected={otherId} formatName={formatName} label="Player 2's deck" onPick={pickOther} onView={(row) => onView(row, pickOther)} /></>}
    </>}
    {mode === "solo" && <>
      <div className="play-builtin"><span className="app-logo included" aria-hidden="true">☺</span>
        <div><strong>You</strong><p className="gym-sub">You play both sides. Undo is on. Solo games don't count in your stats.</p></div>
      </div>
      {!fixed && <><h3 className="play-subhead">Other side's deck</h3>
        <DeckList pack={pack} rows={rows} selected={otherId} formatName={formatName} label="Other side's deck" onPick={pickOther} onView={(row) => onView(row, pickOther)} /></>}
    </>}
    <div className="play-bottom">
      {advanced && <label className="play-field">Seed<input className="hub-field" inputMode="numeric" placeholder="Random" value={seed} onChange={(e) => setSeed(e.target.value)} />
        <span className="text-xs text-muted">A fixed seed can reveal the deal. Leave it blank for a private random deal.</span></label>}
      {showClock && <Chips label="Clock" value={clock} onChange={setClock} options={[["off", CLOCK_LABEL.off], ["championship", CLOCK_LABEL.championship]]} />}
      <ErrorNote message={error} />
      {busy && <PlayStatus>Starting game…</PlayStatus>}
      <div className="play-start"><Button kind="primary" className="play-main" disabled={!ready || busy} onClick={() => void start()}>Start</Button></div>
    </div>
  </section>;
}

/** Keep direct links informative without inventing a queue, results or a live player count. */
function OnlinePreview({ bounty }: { bounty: boolean }) {
  const title = bounty ? "Bounty" : "Quick match";
  return <>
    {bounty && <div className="play-bounty-strip">
      <strong>Your bounty · Standard</strong><span>Leaving a bounty game counts as a loss</span>
    </div>}
    <ComingSoon label={`${title}: coming soon`} className="play-preview">
      <h3>Who are you playing?</h3>
      {bounty ? <>
        <div className="play-builtin"><span className="app-logo included">★</span>
          <div><strong>Someone near your bounty</strong><p className="gym-sub">Standard only</p></div>
        </div>
        <p className="gym-sub">Recent bounty games will appear here.</p>
      </> : <>
        <p className="gym-sub">Challenge a player or get paired at random.</p>
        <div className="play-pick"><strong>Ready to play</strong><Button disabled>Challenge</Button></div>
      </>}
      <p className="gym-sub">Official clock · 30 min + 5 min extra time</p>
      <div className="play-start"><Button kind="primary" disabled>{bounty ? "Join the queue" : "Join the challengers list"}</Button></div>
    </ComingSoon>
  </>;
}
