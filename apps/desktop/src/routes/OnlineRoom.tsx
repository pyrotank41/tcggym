import { roundLabels } from "../lib/matchTimer.ts";
import { DeckPicker } from "./play/DeckPreview.tsx";
import { deckOptionName } from "../lib/decks.ts";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { onlineTable, type Lobby } from "../stores/room.ts";
import { SessionLobby } from "./play/SessionLobby.tsx";
import { FriendRoom, RewindLimit, rewindCount } from "./play/FriendRoom.tsx";
import { leaveSeat, lostSeat, nextRoomRead, onRoomWake, retryMs, roomFailure, type SeatUpdate } from "../lib/roomUpdates.ts";
import { copyText } from "../lib/clipboard.ts";
import { isBetaFormat } from "../lib/formats.ts";
import { ProgramWait } from "./play/ProgramWait.tsx";
import { useProgramTerms } from "./play/ProgramTerms.tsx";
import { useProgramUpdate } from "./play/ProgramUpdate.tsx";
import { ProgramAvailability, ProgramLabel } from "./play/ProgramLabel.tsx";
import { usePrograms, type Program } from "./play/usePrograms.ts";
import { COMMUNITY, isCommunity } from "../components/OnePieceCards.tsx";
import { useNavigate } from "@tanstack/react-router";
import type { PackInfo, RoomAdmission, RoomDeck, RoomPreview, RoomStatus, RoomTimer } from "@tcggym/engine-client";
import { useProfile, useServices } from "../app/context.tsx";
import { Button, Card, ErrorNote } from "../components/Ui.tsx";
import { PlayStatus } from "./play/PlayStatus.tsx";

type Rematch = { room: RoomAdmission; deck: string; back(): void };
type Queued = { invite?: string; attempts: number };

/** The referee keeps a queued place for 90 seconds; retrying sooner keeps it. */
export const QUEUE_RETRY_MS = 20_000;
const QUEUE_ATTEMPTS = 15;
const queuedReply = (message: string) => message.includes("in the queue");

function RoomCode({ invite }: { invite: string }) {
  const [copied, setCopied] = useState<boolean | null>(null);
  return <div className="room-code">
    <span className="gym-sub">Room code</span>
    <div>
      <strong>{invite}</strong>
      <Button onClick={async () => setCopied(await copyText(invite))}>{copied ? "Copied" : "Copy"}</Button>
    </div>
    {copied === false && <p role="status">Select the code to copy it.</p>}
  </div>;
}

export function OnlineRoom({ pack: selectedGame, format, rematch, onDevice = false, programCode = false, opponent, initialDeck, deckAllowed, onDeckNotAllowed, initialCode, onRoomChange, resumed, background }: {
  resumed?: Lobby; background?: boolean;
  pack: PackInfo; format?: string; rematch?: Rematch; onDevice?: boolean; programCode?: boolean; opponent?: Program;
  /** The deck picked on the play flow's deck step. */
  initialDeck?: string;
  /** Whether a deck may be played in a format (the play flow's legality check). */
  deckAllowed?: (deckId: string, format: string) => boolean;
  /** The joined room plays a format the deck isn't allowed in: leave and pick another deck for it. */
  onDeckNotAllowed?: (format: string, code: string) => void;
  initialCode?: string;
  onRoomChange?(inRoom: boolean): void;
}) {
  const { client, game, account, library, settings, room: session } = useServices();
  const nav = useNavigate();
  const [room, setRoom] = useState<RoomAdmission | null>(resumed?.admission ?? rematch?.room ?? null);
  const pack = room?.board ?? selectedGame;
  const saved = useProfile(s => s.decks[pack.game]);
  const ids = new Set(pack.cards.map(c => c.id));
  const local = (saved ?? []).filter(d => d.cards.every(([id]) => ids.has(id)));
  const options = [...local, ...pack.decks];
  const first = (pack.decks[0] ?? local[0])?.id ?? "";
  function submission(id: string): RoomDeck {
    const custom = local.find(d => d.id === id);
    return custom ? { cards: custom.cards } : id;
  }
  const hosted = import.meta.env.VITE_TCGGYM_ONLINE === "1";
  const [address, setAddress] = useState(hosted ? "https://tcggym-rooms.fly.dev" : "127.0.0.1:8787");
  const [deck, setDeck] = useState(rematch?.deck ?? (options.some(d => d.id === initialDeck) ? initialDeck! : first));
  // The admitted board is a room snapshot, not the installed game used to select a referee.
  const beta = isBetaFormat(selectedGame, format);
  const programs = usePrograms(opponent || rematch || programCode ? selectedGame : undefined, beta ? "beta" : "main");
  const selectedProgram = programs?.find(p => p.id === opponent?.id);
  const update = useProgramUpdate();
  const terms = useProgramTerms(selectedProgram);
  const [rewind, setRewind] = useState(false);
  const [limit, setLimit] = useState<number | null>(2);
  const [preview, setPreview] = useState<RoomPreview | null>(null);
  const [code, setCode] = useState(initialCode ?? "");
  // Keep only the public invitation for display after pairing. The admission code identifies the match.
  const [invitation, setInvitation] = useState(resumed?.invitation ?? "");
  const [status, setStatus] = useState<RoomStatus | null>(resumed?.status ?? null);
  const [readyOnJoin, setReadyOnJoin] = useState(resumed?.automatic ?? false);
  const [editing, setEditing] = useState(false);
  const [timer, setTimer] = useState<RoomTimer>({ preset: "store" });
  const [draft, setDraft] = useState(deck);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [queued, setQueued] = useState<Queued | null>(null);
  const closed = lostSeat(error);
  const [reconnecting, setReconnecting] = useState(false);
  // Hand the existing seat to the shell on navigation. Only an explicit departure
  // closes it. Carry the confirmed deck and readiness, never an unfinished edit.
  useLayoutEffect(() => {
    if (!room) return;
    session.setState({ attached: !resumed, failed: !!error || reconnecting, lobby: {
      ended: !!closed, endReason: closed ?? undefined,
      modern: resumed?.modern, admission: room, pack: selectedGame, format, deck, invitation, status,
      automatic: readyOnJoin, programCode, onDevice, opponent, deckAllowed,
      leave: () => { leave(); rematch?.back(); },
    } });
  }, [session, room, status, readyOnJoin, deck, invitation, error, reconnecting, closed]);
  useLayoutEffect(() => {
    if (!room || resumed) return;
    return () => {
      if (session.getState().lobby?.admission === room) session.setState({ attached: false });
    };
  }, [session, room]);
  const pending = useRef<RoomAdmission | null>(resumed?.admission ?? rematch?.room ?? null);
  const mounted = useRef(false);
  const entry = useRef(0);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, [client]);

  async function checkRoom() {
    if (busy || !client.previewRoom) return;
    setBusy(true);
    setError(null);
    try {
      const details = await client.previewRoom(address.trim(), code.trim());
      if (details.manifest.pack !== pack.pack_id) throw new Error("Open the matching game to join this room.");
      setPreview(details);
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }

  async function enter(invite?: string, attempts = 0) {
    if (busy || (opponent && (!selectedProgram || update.check(selectedProgram)))) return;
    if (selectedProgram && !terms.check()) return;
    const held = session.getState();
    if (held.lobby || held.connecting || held.restoring || onlineTable(game.getState())) return;
    session.setState({ connecting: true });
    const owner = account.getState().status?.public_id;
    const attempt = ++entry.current;
    const hasProgramSeat = programCode || !!selectedProgram;
    const sessionTerms: [string?, (number | null)?, RoomTimer?] = !hasProgramSeat && client.sessionRead
      ? [settings.getState().chatName, invite ? preview?.rewind_limit : limit, invite ? preview?.timer ?? undefined : undefined]
      : hasProgramSeat && rewind ? [undefined, limit] : [];
    setBusy(true);
    setError(null);
    setQueued(null);
    try {
      const admission = onDevice
        ? await client.connectProgram!(pack.pack_id, submission(deck), format, ...(rewind ? [limit] as const : [] as const))
        : await client.enterRoom!(address.trim(), pack.pack_id, submission(deck), invite, hasProgramSeat, invite ? undefined : { version: pack.pack_version, format, ...(selectedProgram && { requested_program: selectedProgram.id }) },
            invite ? !!preview?.rewind : rewind, ...sessionTerms);
      if (!mounted.current || attempt !== entry.current || (!onDevice && account.getState().status?.public_id !== owner)) {
        if (!onDevice) await leaveSeat(client.leaveLobby?.(admission.game_id));
        return await client.closeGame(admission.game_id);
      }
      pending.current = admission;
      setInvitation(invite ?? "");
      setStatus(null);
      setReadyOnJoin(!onDevice && !hasProgramSeat && !rematch);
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
      session.setState({ connecting: false });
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

  async function confirm(action: "apply" | "pause" | "ready", program?: string) {
    if (!room || !status || busy) return;
    setBusy(true);
    try {
      // Reapplying the current settings clears readiness without changing the deck or clock.
      const update = action === "pause"
        ? await client.configureRoom!(room.game_id, status.generation, status.own_deck, status.clock.timer)
        : action === "apply"
        ? await client.configureRoom!(room.game_id, status.generation, submission(draft),
          friend && !canEditClock ? status.clock.timer : timer)
        : program ? await client.readyRoom!(room.game_id, status.generation, program)
        : await client.readyRoom!(room.game_id, status.generation);
      if (pending.current !== room) return;
      if (action === "apply") setDeck(draft);
      setEditing(action === "pause");
      setStatus(update);
    } catch (e) {
      if (pending.current === room) setError(String(e));
    } finally {
      if (pending.current === room) setBusy(false);
    }
  }

  const [wake, setWake] = useState(0);
  const signed = useRef<{ room: RoomAdmission; generation: number } | null>(null);
  useEffect(() => {
    if (!room || closed || busy || (error && roomFailure(error) !== "retry")) return;
    const retry = () => { if (error) setReconnecting(true); setError(null); setWake(n => n + 1); };
    const timer = error ? setTimeout(retry, retryMs) : undefined;
    const unsubscribe = onRoomWake(retry);
    return () => { clearTimeout(timer); unsubscribe(); };
  }, [room, error, closed, busy]);

  const invited = opponent?.id;
  const appName = opponent?.name;
  useEffect(() => {
    if (!room || error || busy) return;
    let stopped = false;
    let cancel: (() => void) | undefined;
    const { board, seat } = room;
    async function read(id: number, update?: SeatUpdate) {
      try {
        const prior = signed.current?.room === room ? signed.current.generation : -1;
        const needsReady = (s: RoomStatus) => invited && !s.started && s.joined.every(Boolean) && !s.ready[seat] && s.generation > prior;
        // A push can predate a Ready reply or the referee's 90-second reset.
        let setup = update?.lobby && !needsReady(update.lobby) ? update.lobby : await client.roomStatus!(id);
        if (stopped || pending.current !== room) return;
        if (invited && needsReady(setup)) {
          if (setup.program_id !== invited) throw new Error("The invited app couldn't join this room.");
          const attempt = { room: room!, generation: setup.generation };
          signed.current = attempt;
          try {
            setup = setup.session_id ? await client.readyRoom!(id, setup.generation, invited) : await client.readyRoom!(id, setup.generation);
          } catch (e) {
            if (signed.current === attempt && roomFailure(e) === "retry") signed.current = null;
            if (!(e instanceof Error) || e.message !== "Room full or position changed. Read the position again.") throw e;
            // The generation can change between the status read and Ready.
            setup = await client.roomStatus!(id);
            if (!setup.started && setup.generation === attempt.generation) throw e;
          }
          if (stopped || pending.current !== room) return;
        }
        if (setup.invite) setInvitation(setup.invite);
        setStatus(setup);
        if (setup.invite_status?.state === "declined") { setReconnecting(false); return; }
        const position = setup.started ? update?.board ?? await client.roomPosition!(id) : null;
        if (stopped || pending.current !== room) return;
        setReconnecting(false);
        // Keep the seat connected while browsing. Never replace local practice in the background.
        const table = game.getState();
        const browsing = library.getState().pack;
        const keepLocal = table.snapshot || table.handover || (browsing && browsing.pack_id !== selectedGame.pack_id);
        if (!position || (background && keepLocal) || table.busy) {
          cancel = nextRoomRead(client, id, 750, next => void read(id, next));
          return;
        }
        if (!await game.getState().autosaved()) {
          throw new Error("Save or leave your local game before returning to this match.");
        }
        if (stopped || pending.current !== room) return;
        pending.current = null;
        const appMatch = invited && appName ? { id: invited, name: appName, packId: selectedGame.pack_id, format, deckId: deck } : undefined;
        if (await game.getState().openRoom(position, board, appMatch)) {
          if (position.status !== "over" || !position.online?.session_id) session.getState().clear(id);
          if (!stopped && !background) void nav({ to: "/game" });
        } else {
          await client.closeGame(id);
          session.getState().clear(id);
          setRoom(null);
          setError(game.getState().error ?? "Cannot open this match.");
        }
      } catch (e) {
        if (!stopped && pending.current === room) setError(e instanceof Error ? e.message : String(e));
      }
    }
    void read(room.game_id);
    return () => { stopped = true; cancel?.(); };
  }, [room, wake, error, busy, client, game, nav, invited, appName, selectedGame.pack_id, format, deck, session, background, library]);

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
    if (resumed?.modern || !room || !selectedProgram || reply?.state !== "declined" || reply.reason !== "update_required") return;
    pending.current = null;
    if (room) session.getState().clear(room.game_id);
    setRoom(null);
    setStatus(null);
    setRequest({ program: selectedProgram, component: reply.component, reply });
    void client.closeGame(room.game_id);
  }, [room, selectedProgram, reply, client, setRequest]);
  const changing = room && status && !status.started && editing;
  const roomFormat = manifest?.format ?? undefined;
  const wrongFormat = !!room && !onDevice && !!roomFormat && roomFormat !== format && !!deckAllowed && !!onDeckNotAllowed &&
    !status?.started && !deckAllowed(selected, roomFormat);
  const formatInfo = pack.formats?.find(f => f.id === roomFormat) ?? selectedGame.formats?.find(f => f.id === roomFormat);
  const name = formatInfo?.name ?? roomFormat?.replace(/-\d{4}-\d{2}-\d{2}$/, "").replaceAll("-", " ") ?? "Open";
  const formatName = formatInfo?.beta && !/\(beta\)$/i.test(name) ? name + " (beta)" : name;
  const friend = !onDevice && !programCode && !opponent && !rematch && !status?.program_id && !status?.programs.some(Boolean);
  const inFriendRoom = !!room && friend;
  useLayoutEffect(() => {
    if (!inFriendRoom || !onRoomChange) return;
    onRoomChange(true);
    return () => onRoomChange(false);
  }, [inFriendRoom, onRoomChange]);
  const canEditClock = room?.seat === 0 && !!status && !paired && !status.started;
  // Joining resets both seats. Confirm once, against the first paired generation only.
  // Later settings changes require explicit confirmation from each player.
  const automatic = friend && readyOnJoin && !wrongFormat;
  useEffect(() => {
    if (!automatic || !room || !status || !paired || busy || error || editing || status.started) return;
    setReadyOnJoin(false);
    if (!status.ready[room.seat]) void confirm("ready");
  }, [automatic, room, status, paired, busy, error, editing]);

  const leave = async () => {
    if (!closed && room && !onDevice && (status?.started ? client.abandonRoom : client.leaveLobby)) {
      pending.current = null;
      setBusy(true);
      await leaveSeat(status?.started ? client.abandonRoom?.(room.game_id, 0) : client.leaveLobby?.(room.game_id));
    }
    setReadyOnJoin(false);
    // A cancelled create may still return an admission. Close it in enter().
    entry.current++;
    if (room) void client.closeGame(room.game_id).catch(() => {});
    pending.current = null;
    if (room) session.getState().clear(room.game_id);
    setRoom(null);
    setStatus(null);
    setReconnecting(false);
    setQueued(null);
    setBusy(false);
    setEditing(false);
    setError(null);
    if (resumed || closed) void nav({ to: "/hub" });
  };

  const retry = async () => {
    if (busy) return;
    if (!room) return enter();
    if (status?.started || (!onDevice && roomFailure(error) === "retry")) return setError(null);
    setBusy(true);
    try {
      await client.closeGame(room.game_id);
      session.getState().clear(room.game_id);
      pending.current = null;
      if (!mounted.current) return;
      setRoom(null);
      setStatus(null);
      await enter();
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  };

  if (background) return null;
  if (room && closed) return <section className="friend-room">
    <h2 role="status">{closed}</h2>
    <Button onClick={leave}>Back to Play</Button>
  </section>;
  const programRewind = pack.supports_rewind && client.rewindRoom && <>
    <label className="rewind-option">
      <input type="checkbox" checked={rewind} disabled={busy || !!queued} onChange={e => setRewind(e.target.checked)} />
      <span><strong>Allow rewind with the program’s OK</strong>
        <span>Practice only. Both players may have seen cards that a rewind puts back. Requires a compatible program.</span>
      </span>
    </label>
    {rewind && <RewindLimit value={limit} change={setLimit} disabled={busy || !!queued} />}
  </>;
  const stopWaiting = queued && <Button disabled={busy} onClick={() => { setQueued(null); setError(null); }}>Stop waiting</Button>;
  if (opponent && !resumed?.modern) {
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
          <Button onClick={leave}>Close</Button>
          <Button kind="primary" disabled={busy} onClick={() => void retry()}>Try again</Button>
        </div>
      </> : queued ? <>
        <PlayStatus>{error}</PlayStatus>
        <Button onClick={leave}>Cancel</Button>
      </> : waiting ? <ProgramWait key={room?.game_id} program={program} joined={paired}
        reply={paired ? undefined : reply} busy={busy && !!room} cancel={leave} retry={() => void retry()} /> :
        !programs ? <PlayStatus>Finding opponent…</PlayStatus> :
        !selectedProgram ? <PlayStatus state="unavailable">{opponent.name} isn't available right now. Try again later.</PlayStatus> : <>
          <p className="gym-sub break-words">TCGgym shares nothing hidden during the game. The complete game goes to {program.maker ?? program.name} only when it ends.</p>
          {programRewind}
          <div className="play-start">
            <Button kind="primary" className="play-main" disabled={!deck} onClick={() => void enter()}>Start</Button>
          </div>
        </>}
    </div>;
  }

  function edit() {
    if (!room || !status || !current || status.started || busy) return;
    setReadyOnJoin(false);
    setDraft(options.some(d => d.id === selected) ? selected : first);
    setTimer(current);
    if (friend && status.ready[room.seat]) void confirm("pause");
    else setEditing(true);
  }
  const editorFields = changing && <>
    <DeckPicker showLabel pack={pack} deck={options.find(d => d.id === draft)} format={manifest?.format ?? format}
      value={draft} change={setDraft}>
        {options.map(d => <option key={d.id} value={d.id}>{deckOptionName(d, options)}</option>)}
    </DeckPicker>
    {(!friend || canEditClock) && <><label>Clock<select className="hub-field" value={timer.preset} onChange={e => {
      const preset = e.target.value as RoomTimer["preset"];
      setTimer(preset === "custom" ? { preset, minutes: 30 } : { preset });
    }}>
      <option value="off">Off</option>
      <option value="store">{roundLabels.store}</option>
      <option value="championship">{roundLabels.championship}</option>
      <option value="custom">Custom</option>
    </select></label>
    {timer.preset === "custom" && <label>Minutes<input className="hub-field" type="number" min={1} max={180} value={timer.minutes}
      onChange={e => setTimer({ preset: "custom", minutes: Number(e.target.value) })} /></label>}</>}
  </>;
  const details = manifest && <details className="room-options">
    <summary>Details</summary>
    <p>{pack.title ?? pack.game} · Game version {manifest.pack_version ?? manifest.rules_version}</p>
    <p>Protocol {manifest.protocol} · Engine {manifest.engine} · Catalog {manifest.catalog}</p>
  </details>;
  const mismatch = wrongFormat && <div className="play-note" role="note">
    <p>This room plays {formatName}, and your deck isn't allowed there.</p>
    <Button onClick={() => { const joined = code; leave(); onDeckNotAllowed!(roomFormat!, joined); }}>Pick another deck</Button>
  </div>;
  const problem = error ?? (reconnecting ? "Reconnecting…" : null);
  if (room && resumed?.modern) {
    return <SessionLobby lobby={selectedProgram ? { ...resumed, opponent: selectedProgram } : resumed} status={status} busy={busy} error={problem} leave={leave}
      accept={() => void confirm("ready")} editDeck={edit} refresh={() => setError(null)}
      editor={changing ? <div className="friend-editor hub-form">{editorFields}
        <Button onClick={() => setEditing(false)}>Cancel</Button>
        <Button kind="primary" disabled={busy} onClick={() => void confirm("apply")}>Use deck</Button></div> : undefined}
      stay={async () => {
        if (busy || !client.stayLobby) return;
        setBusy(true);
        try { setStatus(await client.stayLobby(room.game_id)); } catch (e) { setError(String(e)); }
        finally { setBusy(false); }
      }} />;
  }
  if (room && friend) {
    return <FriendRoom stay={async () => {
      if (busy || !client.stayLobby) return;
      setBusy(true);
      try { setStatus(await client.stayLobby(room.game_id)); }
      catch (e) { setError(String(e)); }
      finally { setBusy(false); }
    }} room={room} status={status} invitation={invitation} formatName={formatName}
      pack={pack} deckId={selected}
      deckName={options.find(d => d.id === selected)?.name ?? "Submitted list"}
      busy={busy} automatic={automatic} canEditClock={canEditClock} mismatch={mismatch}
      editor={editorFields} edit={edit} cancel={() => setEditing(false)}
      apply={() => void confirm("apply")} ready={() => paired ? void confirm("ready") : setReadyOnJoin(true)}
      error={problem} reconnect={() => setError(null)} details={details} leave={leave} />;
  }

  const content = <>
    {onDevice && <div className="space-y-2 text-sm">
      <p>Only programs on this computer can connect. Give the one-time code only to the program you want to play.</p>
      <p>The program supplies its own deck and sees only its seat view, including public moves. Your deck list, hand and the deal seed stay hidden during play.</p>
      <p>Ready keeps the record private. If you choose the connected program when you confirm, it can request the full record, including both decks, the seed and all moves, only after the game ends.</p>
    </div>}
    {room ? <div className="room-lobby">
      {onDevice && room.address && <p>Seat endpoint <code>http://{room.address}/rooms/v2</code></p>}
      {status?.invite && (onDevice ? <p>One-time code <strong>{status.invite}</strong></p> :
        <RoomCode key={status.invite} invite={status.invite} />)}
      {onDevice && status?.program_id && <p>Check that your program shows connection ID <strong>{status.program_id}</strong> before choosing it. The name and level are self-reported.</p>}
      <PlayStatus state={status?.started || !paired || status?.ready[room.seat] ? "pending" : "idle"}>{status?.started ? "Starting match…" :
        !paired ? (onDevice ? "Waiting for the program…" : "Waiting for another player…") :
          status?.ready[room.seat] ? "Ready · Waiting for your opponent…" :
          status?.ready[1 - room.seat] ? "Opponent ready · Confirm within 90 seconds" : "Review the match settings"}</PlayStatus>
      {mismatch}
      {program && <p>Program · {verifiedName ?? program.program_name} · {program.level}</p>}
      {manifest && status && current && <>
        <div className="room-facts">
          <p>Format · {formatName}</p>
          <p>Your deck · {options.find(d => d.id === selected)?.name ?? "Submitted list"}</p>
          <p>Clock · {current.preset === "off" ? "Off" : current.preset === "store" ? roundLabels.store :
            current.preset === "championship" ? roundLabels.championship : `Custom (${current.minutes} min)`}</p>
        </div>
        {details}
        {!status.started && (changing ? <div className="hub-form">
          {editorFields}
          <Button disabled={busy || !!error} onClick={() => void confirm("apply")}>Apply and clear ready</Button>
          <Button disabled={busy} onClick={() => setEditing(false)}>Cancel</Button>
        </div> : <div className="room-actions">
          {status.program_id && paired && !status.ready[room.seat] && <div>
            <p>Choosing {choice} lets it request this game's full record after the match, including both decks and all moves, the deal seed and hidden cards. Ready alone keeps its replay seat-only.</p>
            <Button disabled={busy || !!error} onClick={() => void confirm("ready", status.program_id)}>Choose {choice} and ready</Button>
          </div>}
          {!wrongFormat && !status.ready[room.seat] &&
            <Button disabled={busy || !!error || !paired} onClick={() => void confirm("ready")}>Ready</Button>}
          <Button disabled={busy || !!error} onClick={edit}>Change settings</Button>
        </div>)}
      </>}
      {error && <Button onClick={() => setError(null)}>Reconnect to match</Button>}
      {(!onDevice || !status?.started || problem) && <Button disabled={onDevice && busy} onClick={() => { leave(); rematch?.back(); }}>Leave room</Button>}
    </div> : <>
      {!onDevice && !programCode && <p className="gym-sub">Create a room and send your friend the code. Creating or joining a room marks you ready.</p>}
      <details className="room-options" open={onDevice || !hosted}>
        <summary>Deck and advanced options</summary>
        <div className="hub-form">
          <p>{pack.title ?? pack.game} · Game version {pack.pack_version}{isCommunity(pack.pack_version) && ` · ${COMMUNITY}`}</p>
          {!onDevice && code.trim() && <p>Joining uses the host’s game version and format.</p>}
          {!onDevice && !hosted && <label>Server address<input className="hub-field" disabled={busy} value={address} onChange={e => { setPreview(null); setAddress(e.target.value); }} /></label>}
          <DeckPicker showLabel pack={pack} deck={options.find(d => d.id === deck)} format={manifest?.format ?? format}
            value={deck} change={setDeck}>
              {options.map(d => <option key={d.id} value={d.id}>{deckOptionName(d, options)}</option>)}
          </DeckPicker>
          {local.some(d => d.id === deck) && <p>Only your card IDs and counts go to the referee.</p>}
        </div>
      </details>
      {stopWaiting}
      {!onDevice && busy && <Button onClick={leave}>Cancel</Button>}
      {(programCode || onDevice) && programRewind}
      {programCode ? <Button kind="primary" disabled={busy || !deck} onClick={() => void enter()}>Create room for a program</Button> :
        onDevice ? <Button kind="primary" disabled={busy || !deck} onClick={() => void enter()}>Open connection</Button> : <>
        {pack.supports_rewind && client.rewindRoom && !code.trim() && <label className="rewind-option">
          <input type="checkbox" checked={rewind} disabled={busy || !!queued} onChange={e => setRewind(e.target.checked)} />
          <span><strong>Allow rewind with opponent’s OK</strong>
            <span>Both players may have seen cards that a rewind puts back.</span>
            <span>This is a practice game. It won’t count toward public stats.</span>
          </span>
        </label>}
        {rewind && !code.trim() && <RewindLimit value={limit} change={setLimit} disabled={busy || !!queued} />}
        {!code.trim() && <div className="play-start">
          <Button kind="primary" disabled={busy || !deck} onClick={() => void enter()}>Create room</Button>
        </div>}
        <label className="play-field" htmlFor="join-code">Joining a friend's room instead?</label>
        <div className="room-join">
          <input id="join-code" name="join-code" autoComplete="off" spellCheck={false} aria-label="Join code" placeholder="12-character room code" className="hub-field"
            disabled={busy} value={code} onChange={e => { setPreview(null); setError(null); setCode(e.target.value.replace(/\s/g, "").toUpperCase()); }} />
          {client.previewRoom
            ? !preview && <Button disabled={busy || !deck || code.trim().length !== 12} onClick={() => void checkRoom()}>Check room</Button>
            : <Button aria-label="Join room" kind="primary" disabled={busy || !deck || code.trim().length !== 12} onClick={() => void enter(code.trim())}>Join</Button>}
        </div>
        {preview ? <div role="status" className="room-preview">
          <strong>{preview.rewind ? "Practice game · Rewind with opponent’s OK" : "Rewind off"}</strong>
          {preview.rewind && <p>Joining accepts take-backs for this game. {rewindCount(preview.rewind_limit)}, shared by both players. Both players may have seen cards that a rewind puts back. This game won’t count toward public stats.</p>}
          <p>{pack.formats?.find(f => f.id === preview.manifest.format)?.name ?? preview.manifest.format ?? "Default format"} · Version {preview.manifest.pack_version} · {!preview.timer ? "Clock shown in room" : preview.timer.preset === "off" ? "Clock off" : preview.timer.preset === "custom" ? preview.timer.minutes + " min" : preview.timer.preset === "store" ? roundLabels.store : roundLabels.championship}</p>
          <div className="play-start">
            <Button aria-label="Join room" kind="primary" disabled={busy || !deck} onClick={() => void enter(code.trim())}>Join room</Button>
          </div>
        </div> : <p className="gym-sub">When you join, the room's format and clock are used.</p>}
      </>}
    </>}
    {onDevice ? <p className="text-sm text-muted">Leaving closes the connection and removes the in-memory game record.</p> :
    room && <p className="gym-sub">{!hosted && "Local test only. "}Keep this window open to reconnect.</p>}
    {queued ? <PlayStatus>{error}</PlayStatus> : <ErrorNote message={error} />}
  </>;
  return <Card title={onDevice ? "Local program connection" : hosted ? "Play online" : "Play online (test)"}>{content}</Card>;
}
