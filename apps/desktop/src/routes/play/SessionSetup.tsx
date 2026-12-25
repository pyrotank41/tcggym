import { roundLabels } from "../../lib/matchTimer.ts";
import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { PackInfo, ProgramDeck, RoomDeck, RoomManifest, RoomTimer, SessionSetup } from "@tcggym/engine-client";
import { useAccount, useProfile, useServices } from "../../app/context.tsx";
import { Button, ErrorNote } from "../../components/Ui.tsx";
import { canPlayOnline, initials } from "../../stores/account.ts";
import { DeckPicker } from "./DeckPreview.tsx";
import { deckOptionName, deckWarnings, parseDeck } from "../../lib/decks.ts";
import { formatRules, sessionFormatIds } from "../../lib/formats.ts";
import { useDeckRules } from "../GameHub.tsx";
import { RewindLimit, clockName } from "./FriendRoom.tsx";
import { useProgramTerms } from "./ProgramTerms.tsx";
import type { Program } from "./usePrograms.ts";
import { PlayStatus } from "./PlayStatus.tsx";

type Release = { manifest: RoomManifest; beta: boolean };
type Selection = { remember(): void; setup: SessionSetup; beta: boolean; deck: RoomDeck; deckId: string; opponentDeck?: RoomDeck };
type Saved = { version: string; format: string | null; deck: string; timer: RoomTimer; limit: number | null };
const version = (m: RoomManifest) => m.pack_version.split("+cards.")[0]!;
const cards = (m: Pick<RoomManifest, "pack_version">) => m.pack_version.split("+cards.")[1] ?? "Included";
// Prefer cards the desktop has installed. If unavailable, use the newest
// list offered for the chosen rules version, independent of catalog order.
function automaticRelease(options: Release[], pack: PackInfo) {
  const installed = options.find(r => r.manifest.pack_version === pack.pack_version) ??
    options.find(r => cards(r.manifest) === cards(pack));
  if (installed || !options.length) return installed;
  const rules = version(options[0]!.manifest);
  return options.filter(r => version(r.manifest) === rules)
    .sort((a, b) => cards(b.manifest).localeCompare(cards(a.manifest), "en", { numeric: true }))[0];
}

export function format(pack: PackInfo, { manifest: m, beta }: Release) {
  const label = pack.formats?.find(f => f.id === m.format)?.name ??
    m.format?.replace(/-\d{4}-\d{2}-\d{2}$/, "").replaceAll("-", " ") ?? "Open";
  return beta && !/\(beta\)$/i.test(label) ? label + " (beta)" : label;
}
const message = (e: unknown) => e instanceof Error ? e.message : String(e);
function saved(key: string): Saved | undefined {
  try { return JSON.parse(localStorage.getItem(key) ?? "null") ?? undefined; } catch { return; }
}
export function SessionSetupForm({ pack, program, initial, beta, currentDeck, currentOpponentDeck, action, cancel, submit, join, busy, error, blocked, waiting }: {
  pack: PackInfo; program?: Program; initial?: SessionSetup; beta?: boolean; currentDeck?: RoomDeck; currentOpponentDeck?: RoomDeck;
  action: string; cancel(): void; submit(s: Selection): Promise<boolean>; join?(code: string, deck: string): void;
  busy: boolean; error?: string | null; blocked?: boolean; waiting?: boolean;
}) {
  const { client } = useServices();
  const account = useAccount(s => s.status?.public_id);
  const key = ["tcggym.session", account, pack.pack_id, program?.id ?? "friend"].join(".");
  const [last] = useState(() => saved(key));
  const local = useProfile(s => s.decks[pack.game]) ?? [];
  const pick = useProfile(s => s.picks[pack.game]);
  const decks = [...local, ...pack.decks];
  const rules = useDeckRules(pack);
  const [choices, setChoices] = useState<Release[]>(initial ? [{ manifest: initial.manifest, beta: !!beta }] : []);
  const ids = useMemo(() => sessionFormatIds(pack), [pack]);
  const [index, setIndex] = useState(0);
  const [loading, setLoading] = useState(true);
  const [notice, setNotice] = useState("");
  const [deck, setDeck] = useState(() => typeof currentDeck === "string" ? currentDeck :
    currentDeck ? local.find(d => JSON.stringify(d.cards) === JSON.stringify(currentDeck.cards))?.id ?? "submitted" :
      last?.deck ?? pick?.deckId ?? "");
  const [other, setOther] = useState(currentOpponentDeck ? "current" : "");
  const [menu, setMenu] = useState<{ release: Release; program: string; decks: ProgramDeck[]; failed?: boolean }>();
  const [retry, setRetry] = useState(0);
  const [text, setText] = useState("");
  const [code, setCode] = useState("");
  const [timer, setTimer] = useState<RoomTimer>(initial?.timer ?? last?.timer ?? { preset: program ? "off" : "store" });
  const [limit, setLimit] = useState<number | null>(initial ? initial.rewind_limit : pack.supports_rewind && last ? last.limit : 0);
  const [problem, setProblem] = useState("");
  const [dismissedError, setDismissedError] = useState<string | null>();
  function changed() { setProblem(""); setDismissedError(error); }
  useEffect(() => {
    let stopped = false;
    const load = async (beta: boolean) => (await client.sessionCatalog!(pack.pack_id, beta)).map(manifest => ({ manifest, beta }));
    const betaAvailable = !!beta || pack.formats?.some(f => f.beta);
    void Promise.allSettled([load(false), ...(betaAvailable ? [load(true)] : [])]).then(results => {
      if (stopped) return;
      const all = results.flatMap(r => r.status === "fulfilled" ? r.value : []);
      const distinct = all.filter((r, i) => all.findIndex(o => r.manifest.catalog === o.manifest.catalog && o.manifest.format === r.manifest.format) === i);
      // A rules-only practice pack cannot host the installed card list's decks.
      // Preserve an existing session's exact manifest when editing it.
      const playable = ids ? ids.flatMap(id => distinct.filter(r => r.manifest.format === id)) : distinct;
      const unique = playable.filter(r => cards(r.manifest) !== "Included" || !distinct.some(o =>
        o.manifest.format === r.manifest.format && version(o.manifest) === version(r.manifest) &&
        cards(o.manifest) !== "Included"));
      if (initial && !unique.some(r => r.manifest.catalog === initial.manifest.catalog && r.manifest.format === initial.manifest.format))
        unique.unshift({ manifest: initial.manifest, beta: !!beta });
      if (!unique.length && results.some(r => r.status === "rejected" && message(r.reason).includes("Both players need to update"))) {
        const fallback = pack.formats?.length ? pack.formats : [undefined];
        for (const f of fallback.filter(f => !ids || (f && ids.includes(f.id)))) unique.push({ beta: !!f?.beta,
          manifest: { pack: pack.pack_id, pack_version: pack.pack_version, catalog: "", format: f?.id ?? null,
            ruleset: "", rules_version: "", protocol: 2, engine: "" } });
        setNotice("Both players need to update TCGgym for sessions");
      }
      if (!unique.length) setNotice("Couldn’t load game versions. Check your connection and try again.");
      // A null format is a real selection. Keep it when editing an existing game.
      const remembered = last?.format ?? pick?.format;
      const wanted = initial ? initial.manifest.format : ids ?
        (remembered && ids.includes(remembered) ? remembered : ids[0]) : remembered ?? pack.formats?.[0]?.id;
      const exact = initial && unique.find(r => r.manifest.catalog === initial.manifest.catalog && r.manifest.format === wanted);
      const preferred = exact ?? automaticRelease(unique.filter(r => r.manifest.format === wanted), pack) ??
        automaticRelease(unique, pack);
      setChoices(unique);
      setIndex(preferred ? unique.indexOf(preferred) : 0);
      setLoading(false);
    });
    return () => { stopped = true; };
  }, [client, pack.pack_id, pack.pack_version, ids]);
  const release = choices[index];
  const m = release?.manifest;
  // Keep an older session playable as-is. Its archived list is not a new format choice.
  const currentChoices = choices.filter(r => !ids || ids.includes(r.manifest.format ?? ""));
  const legacy = release && !currentChoices.includes(release);
  const sameFormat = choices.filter(r => r.manifest.format === m?.format);
  const valid = (d: typeof decks[number]) => !rules?.rules || !deckWarnings(pack, formatRules(pack, rules.rules, m?.format ?? undefined), d).length;
  const available = decks.filter(valid);
  const submitted = deck === "submitted" && currentDeck;
  const deckId = submitted ? deck : available.find(d => d.id === deck)?.id ?? (available.find(d => !local.includes(d)) ?? available[0])?.id ?? "";
  const ownPreview = submitted && typeof submitted !== "string" ?
    { id: "submitted", name: "Submitted list", cards: submitted.cards } : decks.find(d => d.id === deckId);
  const app = program?.id;
  const loadMenu = !!(app && client.programDecks && m?.catalog && !loading);
  useEffect(() => {
    if (!loadMenu || !release || !app || !client.programDecks) return;
    let active = true;
    void client.programDecks(app, release.manifest, release.beta).then(
      decks => { if (active) setMenu({ program: app, release, decks }); },
      () => { if (active) setMenu({ program: app, release, decks: [], failed: true }); },
    );
    return () => { active = false; };
  }, [client, app, release, loadMenu, retry]);
  // Never use an earlier manifest's menu while another referee or card list loads.
  const currentMenu = menu && menu.program === app && menu.release === release ? menu : undefined;
  const recommendations = currentMenu?.decks ?? [];
  const current = !!currentOpponentDeck && initial && initial.manifest.catalog === m?.catalog &&
    initial.manifest.format === m?.format && initial.manifest.pack_version === m?.pack_version;

  const matchesCurrent = (cards: ProgramDeck["deck"]["cards"]) =>
    current && typeof currentOpponentDeck === "object" && JSON.stringify(currentOpponentDeck.cards) === JSON.stringify(cards);
  const previousRecommendation = recommendations.find(d => matchesCurrent(d.deck.cards));
  const previousSaved = local.find(d => matchesCurrent(d.cards) && valid(d));
  const previous = !current ? "" : previousRecommendation ? "rec:" + previousRecommendation.id :
    previousSaved ? "local:" + previousSaved.id : "current";
  const opponent = other === "current" ? previous : other === "paste" || recommendations.some(d => "rec:" + d.id === other) ||
    local.some(d => "local:" + d.id === other && valid(d)) ? other : "";
  const recommendation = recommendations.find(d => "rec:" + d.id === opponent);
  const otherPreview = recommendation ? { id: recommendation.id, name: recommendation.name, cards: recommendation.deck.cards } :
    opponent === "current" && typeof currentOpponentDeck === "object" ?
      { id: "current", name: "Current deck", cards: currentOpponentDeck.cards } : local.find(d => "local:" + d.id === opponent);
  function select(next?: Release) {
    if (!next || next === release) return;
    if (other.startsWith("rec:") || other === "current") setOther("");
    changed();
    setMenu(undefined);
    setIndex(choices.indexOf(next));
  }
  async function apply() {
    if (!release || !m || busy || !deckId) return;
    setProblem(""); setDismissedError(undefined);
    const custom = local.find(d => d.id === deckId);
    const own = submitted || (custom ? { cards: custom.cards } : deckId);
    const setup = { manifest: m, timer, rewind: limit !== 0, rewind_limit: limit, post_game_reveal: initial?.post_game_reveal ?? true };
    let opponentDeck: RoomDeck | undefined;
    try {
      if (program && opponent) {
        const otherList = local.find(d => "local:" + d.id === opponent);
        opponentDeck = opponent === "current" ? currentOpponentDeck : opponent === "paste" ? { cards: parseDeck(text, pack.cards, rules?.rules?.fixed_cards) } :
          otherList ? { cards: otherList.cards } : recommendations.find(d => "rec:" + d.id === opponent)?.deck;
        if (!opponentDeck) throw Error("Choose another deck for your opponent.");
        if ((opponent === "paste" || opponent.startsWith("local:")) && typeof opponentDeck !== "string" && rules?.rules) {
          const problems = deckWarnings(pack, formatRules(pack, rules.rules, m.format ?? undefined), { id: "", name: "", cards: opponentDeck.cards });
          if (problems.length) throw Error(problems[0]);
        }
      }
      const value: Saved = { version: m.pack_version, format: m.format, timer, limit, deck: deckId };
      const remember = () => {
        try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* Optional preference. */ }
      };
      const confirmed = await submit({ setup, beta: release.beta, deck: own, deckId, opponentDeck, remember });
      if (confirmed && initial) remember();
    } catch (e) { setProblem(message(e)); }
  }
  return <fieldset className="session-form min-w-0" disabled={busy || blocked}>
    {join && <div className="session-row"><strong>Invitation</strong><div className="session-who">
      <span>Share the code after creating your session.</span>
      <div className="session-join"><input className="hub-field" aria-label="Join code" placeholder="Have a code?" maxLength={16}
        autoComplete="off" spellCheck={false} value={code} onChange={e => setCode(e.target.value.toUpperCase().replace(/\s/g, ""))}
        onKeyDown={e => { if (e.key === "Enter" && !busy && code.length === 12) join(code, deckId); }} />
        <Button disabled={busy || code.length !== 12} onClick={() => join(code, deckId)}>Join</Button></div>
    </div></div>}
    {loading && <PlayStatus>Checking game versions…</PlayStatus>}
    {notice && <PlayStatus state="unavailable">{notice}</PlayStatus>}
    {m && <div className="session-row"><strong>Rules</strong><div className="setup-columns">
      <label>Format<select className="hub-field" aria-label="Format" value={m.format ?? ""} onChange={e => {
        const options = choices.filter(r => (r.manifest.format ?? "") === e.target.value);
        select(automaticRelease(options, pack));
      }}>
        {legacy && <option value={m.format ?? ""} disabled>Existing session · {format(pack, release)}</option>}
        {currentChoices.filter((r, i) => currentChoices.findIndex(o => o.manifest.format === r.manifest.format) === i)
        .map(r => <option key={r.manifest.format ?? "default"} value={r.manifest.format ?? ""}>{format(pack, r)}</option>)}</select></label>
      {new Set(sameFormat.map(r => version(r.manifest))).size > 1 && <label>Game version<select className="hub-field" value={version(m)} onChange={e => {
        const options = sameFormat.filter(r => version(r.manifest) === e.target.value);
        select(automaticRelease(options, pack));
      }}>{[...new Set(sameFormat.map(r => version(r.manifest)))].map(v => <option key={v}>{v}</option>)}</select></label>}
    </div></div>}
    <div className="session-row"><strong>Clock</strong><div className="setup-columns">
      <select className="hub-field" aria-label="Clock" value={timer.preset} onChange={e => {
        const preset = e.target.value as RoomTimer["preset"];
        setTimer(preset === "custom" ? { preset, minutes: 30 } : { preset });
      }}>
        <option value="off">Off</option><option value="store">{roundLabels.store}</option>
        <option value="championship">{roundLabels.championship}</option><option value="custom">Custom</option>
      </select>
      {timer.preset === "custom" && <label>Minutes<input className="hub-field" type="number" min={1} max={180} value={timer.minutes || ""}
        onChange={e => setTimer({ preset: "custom", minutes: Number(e.target.value) })} /></label>}
    </div></div>
    {pack.supports_rewind && <div className="session-row"><strong>Practice</strong><div>
      <label className="session-rewind"><input type="checkbox" checked={limit !== 0} onChange={e => setLimit(e.target.checked ? 5 : 0)} />Allow rewind with your opponent’s OK</label>
      {limit !== 0 && <RewindLimit value={limit} change={setLimit} disabled={busy} />}
    </div></div>}
    <div className="session-row"><strong>Your deck</strong>
      <DeckPicker pack={pack} deck={ownPreview} format={m?.format} value={deckId}
        change={value => { changed(); setDeck(value); }}>
          {submitted && <option value="submitted">Submitted list</option>}
          {!deckId && <option value="">No legal decks in this format</option>}
          {[...available, ...decks.filter(d => !valid(d))].map(d => <option key={d.id} disabled={!valid(d)} value={d.id}>{deckOptionName(d, decks)}</option>)}
      </DeckPicker>
    </div>
    {program && <div className="session-row"><strong>Opponent’s deck</strong><div>
      <DeckPicker pack={pack} deck={otherPreview} format={m?.format} opponent value={opponent}
        change={value => { setOther(value); setProblem(""); }}>
          <option value="">Their choice</option>
          {!!recommendations.length && <optgroup label="Recommended">{recommendations.map(d =>
            <option key={d.id} value={"rec:" + d.id}>{d.name}</option>)}</optgroup>}
          {previous === "current" && <option value="current">Current deck</option>}
          {!!local.length && <optgroup label="Your saved decks · Experimental">{local.map(d =>
            <option key={d.id} disabled={!valid(d)} value={"local:" + d.id}>{deckOptionName(d, local)}</option>)}</optgroup>}
          <option value="paste">Paste a list · Experimental</option>
      </DeckPicker>
      {loadMenu && !currentMenu && <PlayStatus>Loading recommended decks…</PlayStatus>}
      {currentMenu?.failed && <PlayStatus state="unavailable">Couldn’t load recommended decks.{" "}
        <button type="button" className="friend-leave" onClick={() => { setMenu(undefined); setRetry(n => n + 1); }}>Try again</button></PlayStatus>}
      {opponent === "paste" && <textarea aria-label="Opponent’s deck list" className="hub-field" placeholder="Paste the card list here" value={text} onChange={e => { setText(e.target.value); setProblem(""); }} />}
      {(opponent === "paste" || opponent.startsWith("local:")) &&
        <small>Experimental · {program.name} may decline this deck.</small>}
      {opponent.startsWith("rec:") && <small>Recommended by {program.name}</small>}
      {opponent && <small>Only the selected list goes to {program.name} before play.</small>}
    </div></div>}
    {!waiting && <>
      {busy ? <PlayStatus>{initial ? "Sending changes…" : program ? "Connecting to " + program.name + "…" : "Connecting…"}</PlayStatus> :
        <ErrorNote message={problem || (dismissedError === error ? null : error) || null} />}
      <div className="session-submit">
        <div className="gym-sub">{limit !== 0 ? "Practice game · Won’t count toward public stats." : clockName(timer) + " · Rewind off"}
          {limit !== 0 && <small>Both players may have seen cards that a rewind puts back.</small>}
          {program && initial && <small>If {program.name} is busy, you’ll join the queue.</small>}
          {program && <small>{program.name} receives the complete game after it ends.</small>}</div>
        <Button disabled={busy} onClick={cancel}>Back</Button>
        <Button kind="primary" disabled={busy || !release || !deckId || blocked || (timer.preset === "custom" &&
          (!Number.isInteger(timer.minutes) || timer.minutes < 1 || timer.minutes > 180))} onClick={() => void apply()}>{action}</Button>
      </div>
    </>}
  </fieldset>;
}

export function StartSession({ pack, program }: { pack: PackInfo; program?: Program }) {
  const { client, room, settings, account } = useServices();
  const nav = useNavigate();
  const terms = useProgramTerms(program);
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<Selection>();
  const [queued, setQueued] = useState<{ choice: Selection }>();
  const local = useProfile(s => s.decks[pack.game]) ?? [];
  const address = import.meta.env.VITE_TCGGYM_ONLINE === "1" ? "https://tcggym-rooms.fly.dev" : "127.0.0.1:8787";
  async function enter(choice?: Selection, code?: string, deckId?: string) {
    if (!canPlayOnline(account.getState().status) || busy || room.getState().connecting || room.getState().lobby) return false;
    if (program && !terms.check()) { setPending(choice); return false; }
    setBusy(true); setError(null);
    room.setState({ connecting: true });
    const owner = account.getState().status?.public_id;
    try {
      const preview = code ? await client.previewRoom!(address, code) : null;
      if (!mounted.current || owner !== account.getState().status?.public_id) return false;
      const m = preview?.manifest ?? choice?.setup.manifest;
      if (!m || m.pack !== pack.pack_id) throw Error("Open the matching game to join this session.");
      const id = choice?.deckId ?? deckId ?? "";
      const custom = local.find(d => d.id === id);
      const submission = choice?.deck ?? (custom ? { cards: custom.cards } : id);
      const admission = await client.enterRoom!(address, pack.pack_id, submission, code, !!program,
        code ? undefined : { version: m.pack_version, format: m.format ?? undefined, requested_program: program?.id,
          manifest: m.catalog ? m : undefined, program_deck: choice?.opponentDeck },
        preview?.rewind ?? choice?.setup.rewind, settings.getState().chatName,
        preview ? preview.rewind_limit : choice?.setup.rewind_limit, preview ? preview.timer ?? undefined : choice?.setup.timer);
      // A reply arriving after navigation must not take over another screen.
      if (!mounted.current || owner !== account.getState().status?.public_id) {
        await client.leaveLobby?.(admission.game_id).catch(() => {});
        await client.closeGame(admission.game_id);
        return false;
      }
      choice?.remember();
      room.setState({ lobby: { modern: true, admission, pack, opponent: program, deck: id, format: m.format ?? undefined,
        invitation: code ?? admission.code, automatic: !code && !program, status: null }, attached: false });
      void nav({ to: "/room" });
      return true;
    } catch (e) {
      setError(message(e));
      setQueued(choice && message(e).includes("in the queue") ? { choice } : undefined);
      return false;
    } finally { room.setState({ connecting: false }); setBusy(false); }
  }
  useEffect(() => {
    if (!queued || busy) return;
    const timer = setTimeout(() => void enter(queued.choice), 20_000);
    return () => clearTimeout(timer);
  }, [queued, busy]);
  return <section className="session-create">
    <header className="play-flow-head">
      {program && <span className="friend-avatar" aria-hidden="true">{initials(program.name)}</span>}
      <h2>{program ? "Play " + program.name : "Play a friend"}</h2>
      {program?.maker && <span className="gym-sub">by {program.maker}</span>}
      {!program && <button className="friend-leave" onClick={() => void nav({ to: "/play/$mode", params: { mode: "friend-local" } })}>Play on this computer</button>}
    </header>
    <div className="gym-panel">
      <SessionSetupForm pack={pack} program={program} busy={busy} error={queued ? null : error} blocked={!!queued} waiting={!!queued}
        action={program ? "Start" : "Create session"} cancel={() => void nav({ to: "/hub" })} submit={enter}
        join={program ? undefined : (code, deck) => void enter(undefined, code, deck)} />
      {busy && <Button onClick={() => { mounted.current = false; void nav({ to: "/hub" }); }}>Cancel</Button>}
      {queued && <PlayStatus className="session-capacity">
        <div><strong>Waiting for a game room</strong>
          <small>We’ll try again automatically every 20 seconds.</small>
        </div>
        <Button disabled={busy} onClick={() => { setQueued(undefined); setError(null); }}>Stop waiting</Button>
      </PlayStatus>}
      {terms.dialog(() => void enter(pending))}
    </div>
  </section>;
}
