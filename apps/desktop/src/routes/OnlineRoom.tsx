import { useEffect, useRef, useState } from "react";
import { isBetaFormat } from "../lib/formats.ts";
import { ProgramWait } from "./play/ProgramWait.tsx";
import { useProgramTerms } from "./play/ProgramTerms.tsx";
import { useProgramUpdate } from "./play/ProgramUpdate.tsx";
import { ProgramAvailability, ProgramLabel } from "./play/ProgramLabel.tsx";
import { usePrograms, type Program } from "./play/usePrograms.ts";
import { COMMUNITY, isCommunity } from "../components/OnePieceCards.tsx";
import { useNavigate } from "@tanstack/react-router";
import type { PackInfo, RoomAdmission, RoomDeck, RoomStatus, RoomTimer } from "@tcggym/engine-client";
import { useProfile, useServices } from "../app/context.tsx";
import { Button, Card, ErrorNote } from "../components/Ui.tsx";

type Rematch = { room: RoomAdmission; deck: string; back(): void };
type Queued = { invite?: string; attempts: number };

/** The referee keeps a queued place for 90 seconds; retrying sooner keeps it. */
export const QUEUE_RETRY_MS = 20_000;
const QUEUE_ATTEMPTS = 15;
const queuedReply = (message: string) => message.includes("in the queue");

export function OnlineRoom({ pack: selectedGame, format, rematch, onDevice = false, programCode = false, opponent, initialDeck, deckAllowed, onDeckNotAllowed, initialCode }: {
  pack: PackInfo; format?: string; rematch?: Rematch; onDevice?: boolean; programCode?: boolean; opponent?: Program;
  /** The deck picked on the play flow's deck step. */
  initialDeck?: string;
  /** Whether a deck may be played in a format (the play flow's legality check). */
  deckAllowed?: (deckId: string, format: string) => boolean;
  /** The joined room plays a format the deck isn't allowed in: leave and pick another deck for it. */
  onDeckNotAllowed?: (format: string, code: string) => void;
  initialCode?: string;
}) {
  const { client, game, updates } = useServices();
  const nav = useNavigate();
  const [room, setRoom] = useState<RoomAdmission | null>(rematch?.room ?? null);
  const pack = room?.board ?? selectedGame;
  const saved = useProfile(s => s.decks[pack.game]);
  const ids = new Set(pack.cards.map(c => c.id));
  const local = (saved ?? []).filter(d => d.cards.every(([id]) => ids.has(id)));
  const options = [...pack.decks, ...local];
  function submission(id: string): RoomDeck {
    const custom = local.find(d => d.id === id);
    return custom ? { cards: custom.cards } : id;
  }
  const hosted = import.meta.env.VITE_TCGGYM_ONLINE === "1";
  const [address, setAddress] = useState(hosted ? "https://tcggym-rooms.fly.dev" : "127.0.0.1:8787");
  const [deck, setDeck] = useState(rematch?.deck ?? (options.some(d => d.id === initialDeck) ? initialDeck! : options[0]?.id ?? ""));
  // The admitted board is a room snapshot, not the installed game used to select a referee.
  const beta = isBetaFormat(selectedGame, format);
  const programs = usePrograms(opponent || rematch || programCode ? selectedGame : undefined, beta ? "beta" : "main");
  const selectedProgram = programs?.find(p => p.id === opponent?.id);
  const update = useProgramUpdate();
  const terms = useProgramTerms(selectedProgram);
  const [code, setCode] = useState(initialCode ?? "");
  const [status, setStatus] = useState<RoomStatus | null>(null);
  const [editing, setEditing] = useState(false);
  const [timer, setTimer] = useState<RoomTimer>({ preset: "store" });
  const [draft, setDraft] = useState(deck);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [queued, setQueued] = useState<Queued | null>(null);
  useEffect(() => {
    if (!room && !busy) return;
    updates.setState({ roomActive: true });
    return () => updates.setState({ roomActive: false });
  }, [room, busy, updates]);
  const pending = useRef<RoomAdmission | null>(rematch?.room ?? null);
  const mounted = useRef(false);
  const entry = useRef(0);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      // Strict Mode immediately mounts again during its development check.
      queueMicrotask(() => {
        if (!mounted.current && pending.current) void client.closeGame(pending.current.game_id);
      });
    };
  }, [client]);

  async function enter(invite?: string, attempts = 0) {
    if (busy || (opponent && (!selectedProgram || update.check(selectedProgram)))) return;
    if (selectedProgram && !terms.check()) return;
    const attempt = ++entry.current;
    const hasProgramSeat = programCode || !!selectedProgram;
    setBusy(true);
    setError(null);
    setQueued(null);
    try {
      const admission = onDevice
        ? await client.connectProgram!(pack.pack_id, submission(deck), format)
        : await client.enterRoom!(address.trim(), pack.pack_id, submission(deck), invite, hasProgramSeat, invite ? undefined : { version: pack.pack_version, format, ...(selectedProgram && { requested_program: selectedProgram.id }) });
      if (!mounted.current || attempt !== entry.current) return await client.closeGame(admission.game_id);
      pending.current = admission;
      setStatus(null);
      setRoom(admission);
    } catch (e) {
      if (attempt !== entry.current) return;
      const message = e instanceof Error ? e.message : String(e);
      if (queuedReply(message) && attempts >= QUEUE_ATTEMPTS) {
        setError("Online play is still busy. Try again in a few minutes. Offline play still works.");
      } else {
        setError(message);
        if (queuedReply(message)) setQueued({ invite, attempts: attempts + 1 });
      }
    } finally {
      if (attempt === entry.current) setBusy(false);
    }
  }

  // Keep the queued place by asking again before the referee forgets it.
  useEffect(() => {
    if (!queued || busy || room) return;
    const timer = setTimeout(() => void enter(queued.invite, queued.attempts), QUEUE_RETRY_MS);
    return () => clearTimeout(timer);
    // enter is recreated each render; the timer fires with the current one.
  }, [queued, busy, room]);

  async function confirm(edit: boolean, program?: string) {
    if (!room || !status || busy) return;
    setBusy(true);
    try {
      const update = edit
        ? await client.configureRoom!(room.game_id, status.generation, submission(draft), timer)
        : program ? await client.readyRoom!(room.game_id, status.generation, program)
        : await client.readyRoom!(room.game_id, status.generation);
      if (edit) setDeck(draft);
      setStatus(update);
    } catch (e) {
      setError(String(e));
    } finally {
      setEditing(false);
      setBusy(false);
    }
  }

  const invited = opponent?.id;
  const appName = opponent?.name;
  useEffect(() => {
    if (!room || error || busy) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    const { board, seat } = room;
    async function read(id: number) {
      try {
        let setup = await client.roomStatus!(id);
        if (stopped || pending.current !== room) return;
        // Only Start on a named app has already confirmed the opponent and terms.
        if (invited && !setup.started && setup.joined.every(Boolean) && !setup.ready[seat]) {
          if (setup.program_id !== invited) throw new Error("The invited app couldn't join this room.");
          setup = await client.readyRoom!(id, setup.generation);
          if (stopped || pending.current !== room) return;
        }
        setStatus(setup);
        if (setup.invite_status?.state === "declined") return;
        const position = setup.started ? await client.roomPosition!(id) : null;
        if (stopped || pending.current !== room) return;
        if (!position) {
          timer = setTimeout(() => void read(id), 750);
          return;
        }
        pending.current = null;
        const appMatch = invited && appName ? { id: invited, name: appName, packId: selectedGame.pack_id, format, deckId: deck } : undefined;
        if (await game.getState().openRoom(position, board, appMatch)) {
          if (!stopped) void nav({ to: "/game" });
        } else {
          await client.closeGame(id);
          setRoom(null);
          setError(game.getState().error ?? "Cannot open this match.");
        }
      } catch (e) {
        if (!stopped && pending.current === room) setError(e instanceof Error ? e.message : String(e));
      }
    }
    void read(room.game_id);
    return () => { stopped = true; clearTimeout(timer); };
  }, [room, error, busy, client, game, nav, invited, appName, selectedGame.pack_id, format, deck]);

  const own = status?.own_deck;
  const selected = typeof own === "string" ? own : local.find(d => JSON.stringify(d.cards) === JSON.stringify(own?.cards))?.id ?? deck;
  const manifest = status?.manifest;
  const program = room && status?.programs[1 - room.seat];
  const current = status?.clock.timer;
  const paired = status?.joined.every(Boolean);
  const verifiedName = programs?.find(p => p.id === status?.program_id)?.name;
  const choice = verifiedName ?? status?.program_id;
  const reply = status?.invite_status;
  const { setRequest } = update;
  useEffect(() => {
    if (!room || !selectedProgram || reply?.state !== "declined" || reply.reason !== "update_required") return;
    pending.current = null;
    setRoom(null);
    setStatus(null);
    setRequest({ program: selectedProgram, component: reply.component, reply });
    void client.closeGame(room.game_id);
  }, [room, selectedProgram, reply, client, setRequest]);
  const changing = room && status && !status.started && editing;
  const roomFormat = manifest?.format ?? undefined;
  const wrongFormat = !!room && !onDevice && !!roomFormat && roomFormat !== format && !!deckAllowed && !!onDeckNotAllowed &&
    !status?.started && !deckAllowed(selected, roomFormat);
  const leave = () => {
    // A cancelled create may still return an admission. Close it in enter().
    entry.current++;
    if (pending.current) void client.closeGame(pending.current.game_id);
    pending.current = null;
    setRoom(null);
    setStatus(null);
    setQueued(null);
    setBusy(false);
    setEditing(false);
    setError(null);
  };

  const retry = async () => {
    if (busy) return;
    if (!room) return enter();
    if (status?.started) return setError(null);
    setBusy(true);
    try {
      await client.closeGame(room.game_id);
      pending.current = null;
      if (!mounted.current) return;
      setRoom(null);
      setStatus(null);
      await enter();
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  };

  const stopWaiting = queued && <Button disabled={busy} onClick={() => { setQueued(null); setError(null); }}>Stop waiting</Button>;
  if (opponent) {
    const program = selectedProgram ?? opponent;
    const waiting = room || busy || queued;
    return <div className="space-y-3">
      {update.dialog}
      {terms.dialog(() => void enter())}
      <div className="play-builtin">
        <ProgramLabel program={program} linkMaker />
        {selectedProgram && !waiting && !error && <ProgramAvailability id={program.id} beta={beta} />}
      </div>
      {error && !queued ? <>
        <ErrorNote message={error} />
        <div className="play-start">
          <Button disabled={busy} onClick={leave}>Close</Button>
          <Button kind="primary" disabled={busy} onClick={() => void retry()}>Try again</Button>
        </div>
      </> : queued ? <>
        <p role="status">{error}</p>
        <Button onClick={leave}>Cancel</Button>
      </> : waiting ? <ProgramWait key={room?.game_id} program={program} joined={paired}
        reply={paired ? undefined : reply} busy={busy && !!room} cancel={leave} retry={() => void retry()} /> :
        !programs ? <p role="status">Finding opponent…</p> :
        !selectedProgram ? <p role="status">{opponent.name} isn't available right now. Try again later.</p> : <>
          <p className="gym-sub break-words">TCGgym shares nothing hidden during the game. The complete game goes to {program.maker ?? program.name} only when it ends.</p>
          <div className="play-start">
            <Button kind="primary" className="play-main" disabled={!deck} onClick={() => void enter()}>Start</Button>
          </div>
        </>}
    </div>;
  }

  const content = <>
    {onDevice && <div className="space-y-2 text-sm">
      <p>Only programs on this computer can connect. Give the one-time code only to the program you want to play.</p>
      <p>The program supplies its own deck and sees only its seat view, including public moves. Your deck list, hand and the deal seed stay hidden during play.</p>
      <p>Ready keeps the record private. If you choose the connected program when you confirm, it can request the full record, including both decks, the seed and all moves, only after the game ends.</p>
    </div>}
    {room ? <>
      {onDevice && room.address && <p>Seat endpoint <code>http://{room.address}/rooms/v2</code></p>}
      {status?.invite && <p>{onDevice ? "One-time code" : "Room code"} <strong>{status.invite}</strong></p>}
      {onDevice && status?.program_id && <p>Check that your program shows connection ID <strong>{status.program_id}</strong> before choosing it. The name and level are self-reported.</p>}
      <p role="status">{!paired ? (onDevice ? "Waiting for the program…" : "Waiting for another player…") :
          status?.ready[room.seat] ? "Ready · Waiting for your opponent…" :
          status?.ready[1 - room.seat] ? "Opponent ready · Confirm within 90 seconds" : "Review the match settings"}</p>
      {wrongFormat && <div className="play-note" role="note">
        <p>This room plays {roomFormat}, and your deck isn't allowed there.</p>
        <Button onClick={() => { const joined = code; leave(); onDeckNotAllowed!(roomFormat!, joined); }}>Pick another deck</Button>
      </div>}
      {program && <p>Program · {verifiedName ?? program.program_name} · {program.level}</p>}
      {manifest && status && current && <>
        <p>{pack.title ?? pack.game} · Game version {manifest.pack_version ?? manifest.rules_version} · Format {manifest.format ?? "Open"}</p>
        <p className="text-sm text-muted">Protocol {manifest.protocol} · Engine {manifest.engine} · Catalog {manifest.catalog}</p>
        <p>Your deck · {options.find(d => d.id === selected)?.name ?? "Submitted list"}</p>
        <p>Clock · {current.preset === "off" ? "Off" : current.preset === "store" ? "Store (35 min)" :
          current.preset === "championship" ? "Championship (30 min)" : `Custom (${current.minutes} min)`}</p>
        {changing ? <div className="hub-form">
          <label>Your deck<select className="hub-field" value={draft} onChange={e => setDraft(e.target.value)}>
            {options.map(d => <option key={d.id} value={d.id}>{d.name}</option>)}
          </select></label>
          <label>Clock<select className="hub-field" value={timer.preset} onChange={e => {
            const preset = e.target.value as RoomTimer["preset"];
            setTimer(preset === "custom" ? { preset, minutes: 30 } : { preset });
          }}>
            <option value="off">Off</option>
            <option value="store">Store (35 min)</option>
            <option value="championship">Championship (30 min)</option>
            <option value="custom">Custom</option>
          </select></label>
          {timer.preset === "custom" && <label>Minutes<input className="hub-field" type="number" min={1} max={180} value={timer.minutes}
            onChange={e => setTimer({ preset: "custom", minutes: Number(e.target.value) })} /></label>}
          <Button disabled={busy || !!error} onClick={() => void confirm(true)}>Apply and clear ready</Button>
          <Button disabled={busy} onClick={() => setEditing(false)}>Cancel</Button>
        </div> : <div className="setup-actions">
          {status.program_id && paired && !status.ready[room.seat] && <div>
            <p>Choosing {choice} lets it request this game's full record after the match, including both decks and all moves, the deal seed and hidden cards. Ready alone keeps its replay seat-only.</p>
            <Button disabled={busy || !!error} onClick={() => void confirm(false, status.program_id)}>Choose {choice} and ready</Button>
          </div>}
          <Button disabled={busy || !!error || !paired || status.ready[room.seat]} onClick={() => void confirm(false)}>Ready</Button>
          <Button disabled={busy || !!error} onClick={() => { setDraft(options.some(d => d.id === selected) ? selected : options[0]?.id ?? ""); setTimer(current); setEditing(true); }}>Change settings</Button>
        </div>}
      </>}
      {error && <Button onClick={() => setError(null)}>Reconnect to match</Button>}
      <Button disabled={busy} onClick={() => { leave(); rematch?.back(); }}>Leave room</Button>
    </> : <>
      {!onDevice && !programCode && <p className="gym-sub">Create a room, then send your friend the code it shows. They join with their own deck.</p>}
      <details className="room-options" open={onDevice || !hosted}>
        <summary>Deck and advanced options</summary>
        <div className="hub-form">
          <p>{pack.title ?? pack.game} · Game version {pack.pack_version}{isCommunity(pack.pack_version) && ` · ${COMMUNITY}`}</p>
          {!onDevice && code.trim() && <p>Joining uses the host’s game version and format.</p>}
          {!onDevice && !hosted && <label>Server address<input className="hub-field" value={address} onChange={e => setAddress(e.target.value)} /></label>}
          <label>Your deck<select className="hub-field" value={deck} onChange={e => setDeck(e.target.value)}>
            {options.map(d => <option key={d.id} value={d.id}>{d.name}</option>)}
          </select></label>
          {local.some(d => d.id === deck) && <p>Only your card IDs and counts go to the referee.</p>}
        </div>
      </details>
      {stopWaiting}
      {programCode ? <Button kind="primary" disabled={busy || !deck} onClick={() => void enter()}>Create room for a program</Button> :
        onDevice ? <Button kind="primary" disabled={busy || !deck} onClick={() => void enter()}>Open connection</Button> : <>
        <label className="play-field" htmlFor="join-code">Joining a friend's room instead?</label>
        <div className="room-join">
          <input id="join-code" name="join-code" autoComplete="off" spellCheck={false} aria-label="Join code" placeholder="12-character room code" className="hub-field" maxLength={12}
            value={code} onChange={e => setCode(e.target.value.toUpperCase())} />
          <Button aria-label="Join room" disabled={busy || !deck || code.trim().length !== 12} onClick={() => void enter(code.trim())}>Join</Button>
        </div>
        <p className="gym-sub">When you join, the room's format and clock are used.</p>
        <div className="play-start">
          <Button kind="primary" disabled={busy || !deck} onClick={() => void enter()}>Create room</Button>
        </div>
      </>}
    </>}
    {onDevice ? <p className="text-sm text-muted">Leaving closes the connection and removes the in-memory game record.</p> :
    <p className="text-sm text-muted">{!hosted && "Local test only. "}Keep this window open to reconnect after a referee restart. Leaving closes your seat on this device.</p>}
    <ErrorNote message={error} />
  </>;
  return <Card title={onDevice ? "Local program connection" : hosted ? "Play online" : "Play online (test)"}>{content}</Card>;
}
