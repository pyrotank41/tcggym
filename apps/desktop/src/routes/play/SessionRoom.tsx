import { useEffect, useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { PackInfo, RoomDeck, RoomManifest, SessionAction, SessionGame, SessionView } from "@tcggym/engine-client";
import { useAccount, useLibrary, useProfile, useServices, useSettings } from "../../app/context.tsx";
import { ChatInput, ChatLine } from "../../components/RoomChat.tsx";
import { Sheet } from "../../components/Sheet.tsx";
import { BrandMark } from "../../components/BrandMark.tsx";
import { Button, ErrorNote } from "../../components/Ui.tsx";
import { initials } from "../../stores/account.ts";
import type { Lobby } from "../../stores/room.ts";
import { clockName, Invitation, rewindCount } from "./FriendRoom.tsx";

import { replyText } from "./SessionLobby.tsx";
import { ProgramMessage } from "./ProgramMessage.tsx";
import { usePrograms } from "./usePrograms.ts";
import { SessionSetupForm, format } from "./SessionSetup.tsx";
const version = (m: RoomManifest) => m.pack_version.split("+cards.")[0]!;
const cards = (m: RoomManifest) => m.pack_version.split("+cards.")[1] ?? "Included";
const description = (m: RoomManifest) => `Game ${version(m)} · Card list ${cards(m)}`;
const message = (e: unknown) => e instanceof Error ? e.message : String(e);
const time = (ms: number) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;
const result = (g: SessionGame, me: number) => g.winner === null ? "Draw" : g.winner === me ? "Win" : "Loss";

export function SessionRoom({ lobby, visible }: { lobby: Lobby; visible: boolean }) {
  const { client, room, game, replay, settings } = useServices();
  const nav = useNavigate();
  const { game_id: id, seat } = lobby.admission;
  const other = 1 - seat;
  const chat = useSettings(s => s.chat);
  const [chatOpen, setChatOpen] = useState(false);
  const chatLog = useRef<HTMLOListElement>(null);
  const library = useLibrary(s => s.pack);
  const pack = library?.pack_id === lobby.pack.pack_id ? library : lobby.pack;
  const own = useAccount(s => s.status?.username);
  const local = useProfile(s => s.decks[pack.game]);
  const [view, setView] = useState<SessionView>();
  const [programDeck, setProgramDeck] = useState<RoomDeck>();
  const [selected, setSelected] = useState<RoomDeck>();
  const [editing, setEditing] = useState<"deck" | "setup" | "leave">();
  const [beforeEdit, setBeforeEdit] = useState<RoomDeck>();
  const [error, setError] = useState<string | null>(null);
  const [offline, setOffline] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [queuedOffer, setQueuedOffer] = useState<string>();
  const [lost, setLost] = useState(false);
  const [notice, setNotice] = useState("");
  const previous = useRef<SessionView | undefined>(undefined);
  const moving = useRef(false);
  const deckLoaded = useRef(false);
  const current = () => room.getState().lobby?.admission.game_id === id;
  const offer = view?.offer;
  const sent = offer?.from === seat;
  const queued = !!offer && queuedOffer === offer.id;
  const programId = view?.program_id ?? lobby.opponent?.id;
  const directory = usePrograms(programId ? pack : undefined, "main");
  const program = directory?.find(p => p.id === programId) ?? lobby.opponent ?? (programId ? { id: programId, name: programId } : undefined);
  const peer = program?.name || view?.names[other] || "Friend";
  const declined = offer?.reply?.state === "declined";
  const ended = !!view?.ending;
  useEffect(() => {
    if (chatOpen && chatLog.current) chatLog.current.scrollTop = chatLog.current.scrollHeight;
  }, [chatOpen, view?.content_version]);
  const paused = busy || !!view?.next || offline;
  const decks = [...pack.decks, ...(local ?? [])];
  const deckId = typeof selected === "string" ? selected :
    local?.find(d => JSON.stringify(d.cards) === JSON.stringify(selected?.cards))?.id;
  const deckName = decks.find(d => d.id === deckId)?.name ?? (selected ? "Submitted list" : "Loading deck…");

  useEffect(() => {
    let stopped = false;
    let timeout: ReturnType<typeof setTimeout>;
    const read = async () => {
      if (stopped || !current() || moving.current) return;
      try {
        if (!deckLoaded.current) {
          const status = await client.roomStatus!(id);
          if (stopped || !current()) return;
          deckLoaded.current = true;
          setSelected(status.own_deck);
          setProgramDeck(status.program_deck);
        }
        // Park on main. Only contact beta while it has a pending proposal.
        const before = previous.current;
        const next = await client.sessionRead!(id, before?.offer?.beta ?? false, before?.content_version);
        if (before && next.content_version !== undefined && next.content_version === before.content_version) {
          next.games = before.games;
          next.messages = before.messages;
        }
        if (stopped || !current()) return;
        if (previous.current?.offer?.id !== next.offer?.id) setQueuedOffer(undefined);
        if (previous.current?.offer && !next.offer && !next.next && !next.ending) {
          setNotice("The offer closed. You can make another one.");
          setQueuedOffer(undefined);
        }
        if (next.offer || next.ending) setEditing(e => e === "setup" || next.ending ? undefined : e);
        previous.current = next;
        setView(next);
        setOffline(false);
        room.setState(s => s.lobby && { failed: false, lobby: { ...s.lobby, ended: !!next.ending, away: !next.present } } || {});
        if (next.ending) return;
        if (next.next) {
          moving.current = true;
          try {
            const admission = await client.sessionNext!(id, next.next, next.beta, next.setup.manifest);
            if (!current()) { await client.closeGame(admission.game_id); return; }
            room.setState({ lobby: { admission, pack, modern: true, opponent: lobby.opponent, invitation: next.id, automatic: false, status: null,
              deck: deckId ?? "", format: next.setup.manifest.format ?? undefined }, failed: false });
            void nav({ to: "/room" });
            return;
          } catch (e) { setError("Couldn’t open the next game. Trying again… " + message(e)); }
          finally { moving.current = false; }
        }
        timeout = setTimeout(read, next.offer || next.next ? 1800 : 4600 + Math.random() * 600);
      } catch (e) {
        if (stopped || !current()) return;
        if (/unavailable or expired|seat replaced|Room closed/.test(message(e))) {
          setLost(true);
          room.setState(s => s.lobby ? { lobby: { ...s.lobby, ended: true } } : {});
          return;
        }
        setOffline(true);
        room.setState({ failed: true });
        timeout = setTimeout(read, 4000);
      }
    };
    if (!busy && !ended) void read();
    return () => { stopped = true; clearTimeout(timeout); };
  }, [id, busy, refresh, ended, client, room, nav]);

  function offerGame(setup: SessionView["setup"], deck: RoomDeck, beta: boolean, opponentDeck?: RoomDeck) {
    return act({ kind: "offer", setup, deck, ...(program && { share_record: true }),
      ...(program && opponentDeck && { program_deck: opponentDeck }) }, beta);
  }

  async function act(change: SessionAction, target = false) {
    if (busy || !view || !current()) return false;
    setBusy(true); setError(null); setNotice("");
    try {
      await client.sessionAct!(id, change, target, change.kind === "accept" ? offer?.setup.manifest : undefined);
      if (!current()) return false;
      setEditing(undefined);
      setQueuedOffer(undefined);
      if (change.kind === "leave") await close();
      return true;
    } catch (e) {
      if (change.kind === "accept" && message(e).includes("in the queue")) setQueuedOffer(change.offer);
      else setError(message(e));
      return false;
    } finally { setBusy(false); }
  }
  useEffect(() => {
    if (!queued || !offer || !selected || busy || ended) return;
    const timer = setTimeout(() => void act({ kind: "accept", offer: offer.id, deck: selected }, offer.beta), 20000);
    return () => clearTimeout(timer);
  }, [queued, offer?.id, selected, busy, ended]);

  async function close() {
    room.getState().clear(id);
    if (game.getState().snapshot?.game_id === id) await game.getState().leave();
    else await client.closeGame(id);
    void nav({ to: "/hub" });
  }
  async function watch(g: SessionGame) {
    setBusy(true); setError(null);
    try {
      const s = game.getState().snapshot;
      const opened = s?.game_id === id && g.code === view?.games[0]?.code && await replay.getState().openRoom(s, lobby.pack);
      if (opened || await replay.getState().open({ kind: "history", code: g.code, beta: g.beta })) void nav({ to: "/replay" });
      else setError(replay.getState().error ?? "Replay unavailable.");
    } finally { setBusy(false); }
  }
  async function fresh() {
    if (!selected || !view || busy) return;
    if (program) {
      room.getState().clear(id);
      if (game.getState().snapshot?.game_id === id) await game.getState().leave();
      else await client.closeGame(id);
      void nav({ to: "/play/$mode", params: { mode: "app" }, search: { program: program.id } });
      return;
    }
    setBusy(true);
    try {
      const admission = await client.newSession!(id, selected, settings.getState().chatName || undefined);
      if (!current()) { await client.closeGame(admission.game_id); return; }
      room.setState({ lobby: { admission, pack, modern: true, opponent: program, invitation: admission.code, automatic: !program, status: null,
        deck: deckId ?? "", format: view.setup.manifest.format ?? undefined } });
      if (game.getState().snapshot?.game_id === id) await game.getState().leave();
      else await client.closeGame(id);
    } catch (e) { setError(message(e)); }
    finally { setBusy(false); }
  }

  function cancel() {
    if (busy) return;
    if (beforeEdit && (editing === "deck" || editing === "setup")) setSelected(beforeEdit);
    setError(null);
    setEditing(undefined);
  }
  if (lost) return <section className="friend-room">
    <h2 role="status">This seat is no longer available.</h2>
    <p>Your completed games are in Stats.</p>
    <Button onClick={() => void close()}>Back to Play</Button>
  </section>;
  if (!view) return <section className="friend-room"><h2 role="status">{offline ? "Reconnecting…" : "Getting the score…"}</h2>
    {offline && <Button onClick={() => setRefresh(n => n + 1)}>Try again</Button>}</section>;
  const currentSetup = offer?.setup ?? view.setup;
  const last = view.games[0];
  const title = ended ? view.ending === "idle" ? "Session ended after a break" : `${peer} left the session` :
    view.next ? "Starting the next game…" : queued ? "Waiting for a table…" : offer ?
      program ? replyText(offer.reply, peer) : sent ? `Waiting for ${peer} to accept` : `${peer} offered ${offer.setup.manifest.catalog === view.setup.manifest.catalog &&
        offer.setup.manifest.format === view.setup.manifest.format && offer.setup.rewind_limit === view.setup.rewind_limit &&
        JSON.stringify(offer.setup.timer) === JSON.stringify(view.setup.timer) ? "a rematch" : "a new setup"}` :
      last ? last.winner === null ? "You drew the last game" : last.winner === seat ? "You won the last game" : `${peer} won the last game` : "Between games";
  const number = (i: number) => (view.game_count ?? view.games.length) - i;
  const release = { manifest: currentSetup.manifest, beta: offer?.beta ?? view.beta };
  const deckSelect = <label>Your deck<select className="hub-field" value={deckId ?? ""} disabled={busy}
    onChange={e => {
      const saved = local?.find(d => d.id === e.target.value);
      setSelected(saved ? { cards: saved.cards } : e.target.value);
    }}>
    {!decks.some(d => d.id === deckId) && <option value={deckId ?? ""}>{deckName}</option>}
    {decks.map(d => <option key={d.id} value={d.id}>{d.name}</option>)}
  </select></label>;
  return <section className="friend-room session-room" aria-label={program ? "Program session" : "Friend session"}>
    <header className="play-flow-head">
      <h2>{program ? "Play " + program.name : "Play a friend"}</h2><span className="gym-sub">{ended ? "Final score" : "In a session"}</span>
      <button className="friend-leave" type="button" disabled={busy || !!view.next}
        onClick={() => ended ? void close() : setEditing("leave")}>{ended ? "Back to Play" : "Leave session"}</button>
    </header>
    <div className="gym-panel friend-summary">
      <div className="friend-header">
        {!program && <Invitation value={view.id} copy={false} />}
        <span className="friend-format">{format(pack, release)} · {clockName(currentSetup.timer)}{currentSetup.rewind && " · Practice"}</span>
        <span className="friend-presence">{ended ? "Session ended" : offline ? "Reconnecting…" : view.present ? "Both here" : `${peer} · Reconnecting…`}</span>
      </div>
      <div className="friend-score">
        <div><span className="friend-avatar" aria-hidden="true">{initials(view.names[seat] || own || "You")}</span>You</div>
        <strong>{view.score[seat]} – {view.score[other]}</strong>
        <div>{peer}<span className="friend-avatar" aria-hidden="true">{initials(peer)}</span></div>
      </div>
      <div className="friend-actions">
        {title && <h3 role="status">{title}</h3>}
        {ended ? <Button kind="primary" disabled={busy || !selected} onClick={() => void fresh()}>New session</Button> :
          view.next ? <span>{format(pack, release)}</span> : offer ? <>
            {!declined && <span className="gym-sub">{time(view.offer_ms)} left</span>}
            <Button disabled={busy} onClick={() => void act({ kind: "cancel", offer: offer.id })}>
              {declined ? "Dismiss" : queued ? "Stop waiting" : sent ? "Cancel offer" : "Decline"}</Button>
            {!sent && !queued && <Button kind="primary" disabled={paused || !selected || !view.present}
              onClick={() => selected && void act({ kind: "accept", offer: offer.id, deck: selected }, offer.beta)}>Accept and play</Button>}
          </> : <>
            <Button disabled={paused} onClick={() => { setBeforeEdit(selected); setEditing("setup"); }}>Change setup</Button>
            <Button kind="primary" disabled={paused || !selected || !view.present}
              onClick={() => selected && void offerGame(view.setup, selected, view.beta, programDeck)}>Offer rematch</Button>
          </>}
      </div>
      {offer?.reply && program && <ProgramMessage program={program} reply={offer.reply} />}
      {offer && <div className="session-offer">
        <strong>Next game</strong> · {format(pack, release)} · {description(currentSetup.manifest)} · {clockName(currentSetup.timer)}
        <p>{currentSetup.rewind ? rewindCount(currentSetup.rewind_limit) + ", shared by both players. Cards may already have been seen. This game won’t count toward public stats." : "Rewind off"}</p>
      </div>}
      {!ended && !view.next && <div className="friend-deck">
        <span className="friend-sleeve"><BrandMark /></span>
        <div><span className="gym-sub">Your deck</span><strong>{deckName}</strong></div>
        {!sent && !queued && <Button disabled={paused} onClick={() => { setBeforeEdit(selected); setEditing("deck"); }}>Change deck</Button>}
      </div>}
      {!ended && !view.next && view.idle_ms <= 120000 && <div className="session-warning" role="status">
        {view.break_ms <= 120000 ? "One-hour break ends" : "Session closes"} in {time(view.idle_ms)}
        {view.break_ms > 120000 && <Button disabled={paused || !view.present} onClick={() => void act({ kind: "stay" })}>Stay in session</Button>}
      </div>}
      {notice && !offer && !ended && <p role="status" className="gym-sub">{notice}</p>}
      {!editing && <ErrorNote message={error} onClose={() => setError(null)} />}
    </div>
    {chat && !program && !ended && !view.next && <details className="gym-panel session-chat" onToggle={e => setChatOpen(e.currentTarget.open)}>
      <summary>Session chat{!chatOpen && view.messages?.length ? " · " + view.messages.length : ""}</summary>
      <p className="gym-sub">Only you and {peer} can see these messages. The last 40 stay here until this session ends.</p>
      <ol ref={chatLog} aria-live="polite">{view.messages?.map(m =>
        <li key={m.seat + "-" + m.message.id}><ChatLine seat={seat} entry={m} /></li>)}</ol>
      <ChatInput roomId={id} seat={seat} messages={view.messages} sendBetween={async (messageId, text) => {
        await client.sessionAct!(id, { kind: "message", id: messageId, text }, false);
        if (current()) setRefresh(n => n + 1);
      }} />
    </details>}
    <section className="gym-panel friend-history">
      <h3>Games in this session</h3>
      {(view.game_count ?? 0) > view.games.length && <p className="gym-sub">Showing the latest {view.games.length}. Find earlier games in Stats.</p>}
      {view.games.map((g, i) => <div key={g.code}>
        <span><strong>Game {number(i)} · {result(g, seat)}</strong> · {format(pack, { manifest: g.setup.manifest, beta: g.beta })}
          {g.reason === "conceded" && " · Concession"}{g.setup.rewind && " · Practice"}</span>
        <Button disabled={busy || !!view.next || sent} onClick={() => void watch(g)}>Watch replay</Button>
      </div>)}
    </section>
    <div className="friend-foot"><details className="room-options"><summary>Details</summary>
      <p>{description(currentSetup.manifest)}</p><p>Rules {currentSetup.manifest.rules_version} · Catalog {currentSetup.manifest.catalog}</p>
    </details><span>{ended ? "You can find these games in Stats." : program ? "Set your opponent’s deck in Change setup." : "Your friend can change decks too."}</span></div>
    {visible && editing === "setup" && <Sheet title={"Change setup · " + peer} className="setup-dialog" onClose={cancel}>
      <SessionSetupForm pack={pack} program={program} currentDeck={selected} currentOpponentDeck={programDeck} initial={view.setup} beta={view.beta}
        cancel={cancel} busy={busy} blocked={paused || !view.present} action="Propose setup" error={error}
        submit={async c => {
          const ok = await offerGame(c.setup, c.deck, c.beta, c.opponentDeck);
          if (ok) setSelected(c.deck);
          return ok;
        }} />
    </Sheet>}
    {visible && (editing === "deck" || editing === "leave") && <Sheet title={editing === "leave" ? "Leave this session?" : "Change deck"}
      onClose={cancel} actions={<>
        <Button disabled={busy} onClick={cancel}>{editing === "leave" ? "Stay" : "Cancel"}</Button>
        {editing === "leave" ? <Button kind="danger" disabled={busy} onClick={() => void act({ kind: "leave" })}>Leave session</Button> :
          <Button kind="primary" onClick={() => setEditing(undefined)}>Use deck</Button>}
      </>}>
      {editing === "leave" ? <p>This ends the session for both of you. Your score and replays will still be in Stats.</p> :
        <div className="session-fields">{deckSelect}</div>}
      <ErrorNote message={error} onClose={() => setError(null)} />
    </Sheet>}
  </section>;
}
