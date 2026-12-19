import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import type { CardInfo, DeckRulesInfo, GameMode, LocalDeck, PackInfo, ProgramLevel } from "@tcggym/engine-client";
import { useAccount, useGame, useLibrary, useProfile, useServices, useSettings } from "../../app/context.tsx";
import { PLAY_MODE_INFO, type PlayModeId } from "../../app/nav.ts";
import { ComingSoon } from "../../components/ComingSoon.tsx";
import { DeckViewer } from "../../components/DeckViewer.tsx";
import { ImportDeckSheet } from "../../components/deck/ImportDeck.tsx";
import { Button, ErrorNote } from "../../components/Ui.tsx";
import { deckCode, deckWarnings, leaderOf, shortDeckName } from "../../lib/decks.ts";
import { formatChoices, formatRules, isBetaFormat, today } from "../../lib/formats.ts";
import { localId } from "../../lib/localId.ts";
import { listingText } from "../../lib/listing.ts";
import { roundSettings } from "../../lib/matchTimer.ts";
import { interrupted } from "../../lib/recovery.ts";
import { BUILTIN_OPPONENT, PROGRAM_LEVELS } from "../../stores/profile.ts";
import { EMPTY_DECKS, FormatNotes, useDeckRules } from "../GameHub.tsx";
import { OnlineRoom } from "../OnlineRoom.tsx";
import "../../play.css";

export type Step = 1 | 2 | 3;
export type Clock = "off" | "championship";
export const CLOCK_LABEL: Record<Clock, string> = { off: "Untimed", championship: "Official · 30 + 5 min" };
/** Untimed is Off; Official is today's Championship timer (30 minutes plus 5 minutes extra time). */
export const clockSettings = (clock: Clock) => roundSettings({ preset: clock, minutes: "30" });

/** "Long-running" formats first, then the rest behind "More formats", then special events (beta). */
export function formatGroups(pack: PackInfo | null, day = today()) {
  const choices = formatChoices(pack, day);
  const current = choices.find(c => c.id.startsWith("standard-") && !isBetaFormat(pack, c.id) &&
    pack?.formats?.some(f => f.id === c.id && (f.effective_on ?? "") <= day));
  const extra = choices.find(c => c.id.startsWith("extra-"));
  const main = [current, extra].filter((c): c is NonNullable<typeof c> => !!c);
  const events = choices.filter(c => isBetaFormat(pack, c.id) && !c.id.startsWith("preview-"));
  const more = choices.filter(c => !main.includes(c) && !events.includes(c));
  return { main, more, events, all: choices };
}

const short = (label: string) => label.replace(/ · Current$/, "").replace(/ Regulation/, "");

/** Every deck the player may pick: the game's ready-made decks, then their own. */
function useDeckOptions(pack: PackInfo) {
  const own = useProfile((s) => s.decks[pack.game] ?? EMPTY_DECKS);
  return useMemo(() => {
    const ready: LocalDeck[] = pack.decks;
    return { ready, own, all: [...ready, ...own] };
  }, [pack.decks, own]);
}

interface DeckRow { deck: LocalDeck; ready: boolean; leader?: CardInfo; problems: string[] }

function useDeckRows(pack: PackInfo, rules: DeckRulesInfo | undefined, format: string | undefined): DeckRow[] {
  const { ready, all } = useDeckOptions(pack);
  const catalog = useMemo(() => new Map(pack.cards.map((card) => [card.id, card])), [pack]);
  return useMemo(() => all.map((deck) => {
    const applied = rules && formatRules(pack, rules, format);
    return { deck, ready: ready.includes(deck), leader: applied ? leaderOf(deck, catalog, applied) : undefined,
      problems: applied ? deckWarnings(pack, applied, deck) : [] };
  }), [all, ready, catalog, pack, rules, format]);
}

const deckLabel = (row: DeckRow) => row.ready ? shortDeckName(row.deck.name) : row.deck.name;
const matches = (row: DeckRow, query: string) => {
  const q = query.trim().toLowerCase();
  return !q || row.deck.name.toLowerCase().includes(q) || !!row.leader?.name.toLowerCase().includes(q) || !!row.leader?.id.toLowerCase().includes(q);
};

/** A search box over decks. Decks not allowed in the format are greyed out, with the reason as a tooltip. */
export function DeckList({ rows, selected, formatName, onPick, onView, label, testId }: {
  rows: DeckRow[];
  selected?: string;
  formatName: string;
  onPick: (row: DeckRow) => void;
  onView?: (row: DeckRow) => void;
  label: string;
  testId?: string;
}) {
  const [query, setQuery] = useState("");
  const shown = rows.filter((row) => matches(row, query));
  return <div className="play-decklist" data-testid={testId}>
    <input className="hub-field play-search" type="search" aria-label={`Search ${label}`} placeholder="Search by deck or leader"
      value={query} onChange={(e) => setQuery(e.target.value)} />
    <ul role="list" aria-label={label}>
      {shown.map((row) => {
        const blocked = row.problems.length > 0;
        const tip = blocked ? `Not allowed in ${formatName}` : undefined;
        return <li key={row.deck.id} className="play-deck-row" data-selected={selected === row.deck.id || undefined}
          onContextMenu={onView ? (e) => { e.preventDefault(); onView(row); } : undefined}>
          <button type="button" className="play-pick" aria-disabled={blocked || undefined} title={tip}
            aria-pressed={selected === row.deck.id} aria-describedby={undefined}
            onClick={() => { if (!blocked) onPick(row); }}>
            <strong>{deckLabel(row)}</strong>
            <span className="text-muted">{row.leader ? row.leader.name : row.ready ? "Ready-made" : "Your deck"}{row.ready && row.leader ? " · Ready-made" : ""}{row.ready && deckCode(row.deck.name) ? ` · ${deckCode(row.deck.name)}` : ""}</span>
            {blocked && <span className="play-blocked">{tip}</span>}
          </button>
          {onView && <button type="button" className="play-view" onClick={() => onView(row)} aria-label={`View cards of ${deckLabel(row)}`}>View cards</button>}
        </li>;
      })}
      {!shown.length && <li className="text-sm text-muted">{rows.length ? "No deck matches." : "Build or import a deck to play."}</li>}
    </ul>
  </div>;
}

function Chips<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return <div role="radiogroup" aria-label={label} className="play-chips">
    <span className="play-chips-label">{label}</span>
    {options.map(([id, text]) => <button type="button" role="radio" key={id} aria-checked={value === id} className="play-chip" onClick={() => onChange(id)}>{text}</button>)}
  </div>;
}

/** Continue: unfinished games of this way to play (local modes; online rooms can't be resumed later). */
function ContinueStrip({ pack, mode }: { pack: PackInfo; mode: GameMode }) {
  const { library, game } = useServices();
  const nav = useNavigate();
  const saves = useLibrary((s) => s.saves);
  const busy = useGame((s) => s.busy);
  const active = useGame((s) => !!s.handover || (!!s.snapshot && s.snapshot.status !== "over"));
  useEffect(() => { void library.getState().refresh(); }, [library]);
  const current = active ? interrupted() : null;
  const shown = saves.filter((s) => s.pack_id === pack.pack_id && s.mode === mode && s.id !== current);
  if (!shown.length) return null;
  return <section className="play-continue" aria-label="Continue">
    <strong>Continue</strong>
    {shown.slice(0, 3).map((save) => <button type="button" key={save.id} className="play-continue-item" disabled={busy || active}
      onClick={async () => { if (await game.getState().resume(save.id)) void nav({ to: "/game" }); }}>
      {listingText(save)}
    </button>)}
  </section>;
}

/** The modes this flow can start today, and the engine mode each one uses. */
const ENGINE_MODE: Partial<Record<PlayModeId, GameMode>> = { builtin: "program", app: "program", solo: "solo", "friend-local": "friend" };

export function PlayFlow({ mode, pack }: { mode: PlayModeId; pack: PackInfo | null }) {
  const info = PLAY_MODE_INFO[mode];
  return <section className="play-flow" aria-label={info.title} data-mode={mode}>
    <header className="play-flow-head">
      <Link to="/hub" className="play-back">← Play</Link>
      <h2>{info.title}</h2>
      <span className="text-muted">{info.subtitle}</span>
    </header>
    {pack ? <Flow key={`${pack.pack_id}:${mode}`} mode={mode} pack={pack} /> : <p className="text-muted">Choose a game first.</p>}
  </section>;
}

function Flow({ mode, pack }: { mode: PlayModeId; pack: PackInfo }) {
  const { profile } = useServices();
  const nav = useNavigate();
  const signedIn = useAccount((s) => !!s.status);
  const remembered = useProfile((s) => s.picks[pack.game]);
  const rules = useDeckRules(pack);
  const groups = formatGroups(pack);
  // A game with a built-in rules family (Gin Rummy) has one fixed deck: straight to the opponent.
  const fixed = !!pack.family;
  const engineMode = ENGINE_MODE[mode];
  const [step, setStep] = useState<Step>(fixed ? 3 : 1);
  const [back, setBack] = useState(false);
  const [format, setFormat] = useState<string | undefined>(() =>
    groups.all.some((c) => c.id === remembered?.format) ? remembered!.format : undefined);
  const [deckId, setDeckId] = useState<string | undefined>(remembered?.deckId);
  const [viewing, setViewing] = useState<DeckRow | null>(null);
  const [importing, setImporting] = useState(false);
  const [imported, setImported] = useState<string | null>(null);
  // Joining a room whose format the deck isn't allowed in: the room's format is locked until a deck is picked.
  const [locked, setLocked] = useState<{ format: string; code: string } | null>(null);
  const [moreFormats, setMoreFormats] = useState(() => groups.more.some((c) => c.id === format));
  const rows = useDeckRows(pack, rules?.rules, format);
  const formatName = format ? short(groups.all.find((c) => c.id === format)?.label ?? format) : "Open";
  const mine = rows.find((row) => row.deck.id === deckId);
  const rememberedRow = rows.find((row) => row.deck.id === remembered?.deckId);
  // The remembered deck isn't allowed here: say so, and pre-select nothing.
  const notAllowed = !!rules?.rules && !!rememberedRow && rememberedRow.problems.length > 0 && deckId === remembered?.deckId;
  const selectedDeck = notAllowed ? undefined : mine && !mine.problems.length ? mine.deck.id : undefined;

  const online = PLAY_MODE_INFO[mode].online;
  if (online && fixed) return <ComingSoon label={`Coming soon for ${pack.title ?? "this game"}`}><p>Online play for this game.</p></ComingSoon>;
  if (mode === "bounty") return <BountyPreview />;
  if (mode === "quick") return <QuickPreview />;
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
      <strong>{short(label)}</strong>
      {id && label.includes(" · ") && <span className="text-muted">{label.split(" · ").slice(1).join(" · ")}</span>}
    </button>;

  return <>
    {engineMode && <ContinueStrip pack={pack} mode={engineMode} />}
    <nav className="play-trail" aria-label="Steps">
      {!fixed && step > 1 && !(locked?.format && step === 2) && <button type="button" className="play-step-back" onClick={() => go((step - 1) as Step)}>← Back</button>}
      <ol>
        {trail.map(([to, label]) => <li key={to}><button type="button" className="play-trail-pick" onClick={() => go(to)}>{label}</button><span aria-hidden="true"> › </span></li>)}
        <li aria-current="step">{stepName}{!fixed && ` · ${step} of 3`}</li>
      </ol>
    </nav>
    <div className={`play-step ${back ? "play-step-in-back" : "play-step-in"}`} key={step} data-step={step}>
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
        {!rules?.rules && !rules?.error && <p role="status" className="text-muted">Checking decks…</p>}
        <ErrorNote message={rules?.error ?? null} />
        <DeckList rows={rows} selected={selectedDeck} formatName={formatName} label="Your deck" onPick={pickDeck} onView={setViewing} />
        <div className="play-import">
          <Button disabled={!rules?.rules} onClick={() => { setImported(null); setImporting(true); }}>Import a deck</Button>
          {imported && <span role="status" className="text-sm text-muted">Saved {imported}. It's in the list above.</span>}
        </div>
      </section>}
      {step === 3 && <OpponentStep mode={mode} pack={pack} format={format} formatName={formatName} mine={fixed ? undefined : mine}
        rows={rows} onView={setViewing} joinCode={locked?.code}
        onDeckNotAllowed={(roomFormat, code) => { setFormat(roomFormat); setLocked({ format: roomFormat, code }); go(2); }} />}
    </div>
    {importing && rules?.rules && <ImportDeckSheet pack={pack} rules={rules.rules} onClose={() => setImporting(false)}
      onSaved={(deck) => { setImporting(false); setImported(deck.name); setDeckId(deck.id); }} />}
    {viewing && <DeckViewer pack={pack} deck={viewing.deck} rules={rules?.rules && formatRules(pack, rules.rules, format)} formatLabel={formatName}
      others={rows.map((r) => r.deck)} readyMade={viewing.ready} onClose={() => setViewing(null)}
      onEdit={() => { setViewing(null); void nav({ to: "/hub", search: { tab: "decks" } }); }}
      onUse={viewing.problems.length ? undefined : () => { setViewing(null); pickDeck(viewing); }} />}
  </>;
}

/** Step 3: the mode's own panel, the clock and the main button. */
function OpponentStep({ mode, pack, format, formatName, mine, rows, onView, joinCode, onDeckNotAllowed }: {
  mode: PlayModeId; pack: PackInfo; format?: string; formatName: string; mine?: DeckRow; rows: DeckRow[];
  onView: (row: DeckRow) => void;
  joinCode?: string;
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
  const [clock, setClock] = useState<Clock>("off");
  const [level, setLevel] = useState<ProgramLevel>("regular");
  const [their, setTheir] = useState<"pick" | "leader">("pick");
  const [leader, setLeader] = useState<string | undefined>();
  const [otherId, setOtherId] = useState<string | undefined>();
  const [name, setName] = useState("");
  const [seed, setSeed] = useState("");
  const showClock = pack.game === "onepiece" && pack.players === 2;
  const legal = rows.filter((row) => !row.problems.length);
  const leaders = useMemo(() => {
    const seen = new Map<string, CardInfo>();
    for (const row of legal) if (row.leader && !seen.has(row.leader.id)) seen.set(row.leader.id, row.leader);
    return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name));
  }, [legal]);
  const [leaderQuery, setLeaderQuery] = useState("");

  if (mode === "friend-online") {
    // Release builds turn online rooms on; developer builds only with Advanced.
    const rooms = (import.meta.env.VITE_TCGGYM_ONLINE === "1" || (import.meta.env.DEV && advanced)) &&
      platform.native && client.enterRoom && client.roomPosition && pack.bundled;
    if (!rooms) return <ComingSoon label="Online rooms need the desktop app"><p>Create room</p></ComingSoon>;
    return <section aria-label="Pick an opponent" className="play-opponent">
      <p className="text-sm text-muted">Create a room and share its code, or join a friend's room. Joining uses the room's format and clock.</p>
      <OnlineRoom pack={pack} format={format} initialDeck={mine?.deck.id} initialCode={joinCode} onDeckNotAllowed={onDeckNotAllowed}
        deckAllowed={(id, roomFormat) => {
          const deck = rows.find((row) => row.deck.id === id)?.deck;
          return !deck || !rules?.rules || deckWarnings(pack, formatRules(pack, rules.rules, roomFormat), deck).length === 0;
        }} />
    </section>;
  }
  if (mode === "app") return <section aria-label="Pick an opponent" className="play-opponent">
    <p>No apps are installed yet. <Link to="/apps" className="underline">Get apps</Link></p>
    <ComingSoon label="Coming soon for apps"><p>Their deck: Choose a leader</p></ComingSoon>
    {advanced && pack.players === 2 && !fixed && client.connectProgram &&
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
    {(mode === "builtin") && <>
      <p className="play-builtin"><strong>{BUILTIN_OPPONENT.name}</strong> · {BUILTIN_OPPONENT.tag}. <span className="text-muted">{BUILTIN_OPPONENT.detail}</span></p>
      {!fixed && <>
        <Chips label="Level" value={level} onChange={setLevel}
          options={Object.entries(PROGRAM_LEVELS).map(([id, l]) => [id as ProgramLevel, l.label])} />
        <p className="text-sm text-muted">{PROGRAM_LEVELS[level].detail}</p>
        <Chips label="Their deck" value={their} onChange={setTheir} options={[["pick", "Let it pick"], ["leader", "Choose a leader"]]} />
        {their === "leader" && <div className="play-decklist">
          <input className="hub-field play-search" type="search" aria-label="Search leaders" placeholder="Search leaders"
            value={leaderQuery} onChange={(e) => setLeaderQuery(e.target.value)} />
          <ul role="list" aria-label="Leaders">
            {leaders.filter((l) => !leaderQuery.trim() || l.name.toLowerCase().includes(leaderQuery.trim().toLowerCase()))
              .map((l) => <li key={l.id}><button type="button" className="play-pick" aria-pressed={leader === l.id} onClick={() => setLeader(l.id)}>
                <strong>{l.name}</strong><span className="text-muted">{l.colors.join(" / ")}</span></button></li>)}
            {!leaders.length && <li className="text-sm text-muted">No leader has a deck allowed in {formatName}.</li>}
          </ul>
        </div>}
        <p className="text-sm text-muted">Their deck stays hidden until the game starts.</p>
      </>}
    </>}
    {mode === "friend-local" && <>
      <label className="play-field">Player 2's name<input className="hub-field" maxLength={24} placeholder="Player 2" value={name} onChange={(e) => setName(e.target.value)} /></label>
      {!fixed && <><h3 className="play-subhead">Player 2's deck</h3>
        <DeckList rows={rows} selected={otherId} formatName={formatName} label="Player 2's deck" onPick={(row) => setOtherId(row.deck.id)} onView={onView} /></>}
      <p className="text-sm text-muted">Pass the computer between turns. Each player's hand stays hidden from the other.</p>
    </>}
    {mode === "solo" && <>
      {!fixed && <><h3 className="play-subhead">Other side's deck</h3>
        <DeckList rows={rows} selected={otherId} formatName={formatName} label="Other side's deck" onPick={(row) => setOtherId(row.deck.id)} onView={onView} /></>}
      <p className="text-sm text-muted">You play both sides. Undo is on. Solo games don't count in your stats.</p>
    </>}
    <div className="play-bottom">
      {advanced && <label className="play-field">Seed<input className="hub-field" inputMode="numeric" placeholder="Random" value={seed} onChange={(e) => setSeed(e.target.value)} />
        <span className="text-xs text-muted">A fixed seed can reveal the deal. Leave it blank for a private random deal.</span></label>}
      {showClock && <Chips label="Clock" value={clock} onChange={setClock} options={[["off", CLOCK_LABEL.off], ["championship", CLOCK_LABEL.championship]]} />}
      <ErrorNote message={error} />
      <Button kind="primary" className="play-main" disabled={!ready || busy} onClick={() => void start()}>Start</Button>
    </div>
  </section>;
}

/** Bounty: the designed screen, shown disabled until online bounty exists. */
function BountyPreview() {
  return <ComingSoon label="Bounty: coming soon" className="play-preview">
    <div className="play-bounty-strip"><span>Bounty ฿ —</span><span>Leaving a bounty game counts as a loss</span></div>
    <div className="play-formats">
      <div className="play-pick play-format"><strong>Standard</strong></div>
      <div className="play-pick play-format"><strong>Extra</strong><span>Not in bounty yet</span></div>
    </div>
    <p>Opponent: someone near your bounty</p>
    <p>Clock: Official · 30 + 5 min</p>
    <button type="button">Join the queue</button>
  </ComingSoon>;
}

/** Quick match: the designed screen, shown disabled until the live list exists. */
function QuickPreview() {
  return <ComingSoon label="Quick match: coming soon" className="play-preview">
    <p>Players ready to play in this format, with their leader and a Challenge button.</p>
    <p>0 ready to play</p>
    <button type="button">Join the challengers list</button>
    <p>Clock: Official · 30 + 5 min</p>
  </ComingSoon>;
}
