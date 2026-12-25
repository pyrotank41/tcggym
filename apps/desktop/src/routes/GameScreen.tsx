import { lostSeat } from "../lib/roomUpdates.ts";
import { PaymentPanel, useDonPayment } from "../components/DonPayment.tsx";
import { usesSharedPlaymat } from "../lib/shared-playmat.ts";
import { ReportProblem } from "../components/ReportProblem.tsx";
import { createPortal } from "react-dom";
import { Sheet } from "../components/Sheet.tsx";
import { ActionHistory, MatchPause } from "../components/MatchPause.tsx";
import { RewindNotice, useRewind } from "../components/RewindRail.tsx";
import { OnlineRoom } from "./OnlineRoom.tsx";
import { clockText, roomMinutes } from "../lib/matchTimer.ts";
import type { FinalZones, RoomAdmission } from "@tcggym/engine-client";
import { canPause } from "../lib/review.ts";
import { playedFormat } from "../lib/formats.ts";
import { useEffect, useId, useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { Choice, View, Handle, Outcome, PackInfo } from "@tcggym/engine-client";
import { useGame, useRoom, useServices, useSettings } from "../app/context.tsx";
import { Banner, TurnGuidance, TurnLine } from "../components/Banner.tsx";
import { boardPromptChoices, boardRestedGift, unreachableChoices } from "../lib/reach.ts";
import { ConfirmSkip } from "../components/AbilityDecision.tsx";
import { LeaveConfirm } from "../components/LeaveConfirm.tsx";
import { currentAbility, declineText } from "../lib/ability.ts";
import { privateCardPrompt, requiredOrder } from "../lib/cardSelection.ts";
import { automaticPromptChoice, cardIndex } from "../lib/choices.ts";
import { variantBonuses } from "../lib/cards.ts";
import { useCoarsePointer } from "../lib/viewport.ts";
import { FinalCards } from "../components/FinalCards.tsx";
import { LogPanel } from "../components/LogPanel.tsx";
import { choiceForKey, MovesList } from "../components/MovesList.tsx";
import { PreviewContext, PreviewPanel, currentPreview, usePreviewState } from "../components/Preview.tsx";
import { PromptPanel } from "../components/PromptPanel.tsx";
import { mulliganKey, OpeningMulligan, TurnOrderNotice } from "../components/TurnOrderNotice.tsx";
import { Table } from "../components/Table.tsx";
import { tide } from "../prints/tide.ts";
import { GinHandover, GinTable } from "../components/gin/GinTable.tsx";
import { isGinPack } from "../components/gin/ginView.ts";
import { Button, ErrorNote } from "../components/Ui.tsx";
import { SeatEnded, SeatProblem } from "../components/Connection.tsx";
import { PROGRAM_LEVELS } from "../stores/profile.ts";

/** A file the player chose is named; a replay kept in the app's own list is not shown by its internal id. */
function replayNote(file: string): string {
  return /[\\/]/.test(file) ? `Replay written to ${file}.` : "Replay saved. Find it under Replays.";
}

function resultReason({ reason, winner, conceded_by }: Outcome, seat: number, onePiece: boolean) {
  switch (reason.kind) {
    case "conceded":
      if (winner === null && conceded_by === undefined) return "A player conceded";
      return (conceded_by !== undefined ? conceded_by === seat : winner !== seat) ? "You conceded" : "Your opponent conceded";
    case "abandoned": return winner === null ? "The game was abandoned" : winner === seat ? "Your opponent left" : "You left";
    case "timeout": return "Time ran out";
    case "counter-loss": return `${reason.counter} reached zero`;
    case "deck-out": return "A player ran out of cards to draw";
    case "turn-limit": return "The turn limit was reached";
    case "damage-out": return onePiece ? "Damage with no Life cards left" : "Damage with no cards left to lose";
    case "loop": return "Effects kept triggering each other";
    case "effect": return "A card effect decided the game";
    case "score": return "The final score decided the game";
  }
}

export function GameScreen() {
  const handover = useGame((s) => s.handover);
  const viewer = useGame((s) => s.snapshot?.observation.view.viewer);
  const gameId = useGame((s) => s.snapshot?.game_id);
  const game = useServices().game;
  const busy = useGame((s) => s.busy);
  const error = useGame((s) => s.error);
  const savedAs = useGame((s) => s.savedAs);
  const gin = useGame((s) => isGinPack(s.pack));
  const nav = useNavigate();
  const lost = useGame(s => s.snapshot?.online && s.snapshot.status !== "over" && lostSeat(s.error));
  if (lost) return <main>
    <SeatEnded reason={lost} onBack={() => { void game.getState().leave(); void nav({ to: "/hub" }); }} />
  </main>;
  if (handover) {
    const player = handover.handover + 1;
    return <main className="handover">
      <div className="handover-content">
        <div className="handover-fan" aria-hidden="true">
          {gin ? <GinHandover /> : [0, 1, 2].map(i => <img key={i} src={tide.backPrint} alt="" draggable={false} />)}
        </div>
        <p className="handover-mode">Pass and play</p>
        <h1>Player {player}’s turn to act</h1>
        <p>Pass the computer to Player {player}.</p>
        <Button kind="primary" className="handover-ready" disabled={busy} onClick={() => game.getState().revealSeat()} autoFocus>
          Player {player} is ready
          <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="M4 12h16m-7-7 7 7-7 7" />
          </svg>
        </Button>
        <div className="handover-actions">
          <button disabled={busy} onClick={() => game.getState().save()}>Save game</button>
          <button disabled={busy} onClick={async () => { if (await game.getState().tryLeave() === "left") void nav({ to: "/hub" }); }}>Leave game</button>
        </div>
        {savedAs && <p role="status">Game saved.</p>}
        {error && <p role="alert">Couldn’t complete that action. Please try again.</p>}
      </div>
      <LeaveConfirm />
    </main>;
  }
  return <><VisibleGame key={`${gameId}-${viewer}`} /><LeaveConfirm /></>;
}

function VisibleGame() {
  const { platform, replay, client } = useServices();
  const occupied = useRoom(s => !!s.lobby || s.connecting || s.restoring);
  const [nextRoom, setNextRoom] = useState<RoomAdmission | null>(null);
  const [joining, setJoining] = useState(false);
  const [watching, setWatching] = useState(false);
  const opening = joining || watching;
  const nav = useNavigate();
  const game = useServices().game;
  const review = useGame(s => s.review);
  const liveGame = useGame(s => s.snapshot);
  const paused = useGame(s => s.paused);
  const rewind = useRewind(review?.snapshot ?? liveGame);
  const { snapshot } = rewind;
  const pack = useGame((s) => s.pack);
  const roundResult = useGame(s => s.roundResult);
  const appMatch = useGame(s => s.appMatch);
  const [recordCards, setRecordCards] = useState<{ id: number; cards?: FinalZones[] }>();
  const [retryCards, setRetryCards] = useState(0);
  const recordId = liveGame?.status === "over" && liveGame.online && !liveGame.final_zones && !liveGame.post_game_reveal &&
    (appMatch || liveGame.online.programs?.[1 - liveGame.human_seat]) ? liveGame.game_id : undefined;
  const seat = liveGame?.human_seat;
  useEffect(() => {
    if (recordId === undefined || seat === undefined) return;
    let current = true;
    const read = async () => {
      // Older referees may omit ordered zones or reject the portable download.
      // The record endpoint independently authorizes completed program games.
      const downloaded = await client.finishedReplayCards?.(recordId).catch(() => undefined);
      if (downloaded?.cards) return downloaded.cards;
      if (!current || !client.openRoomRecord || !client.roomRecordFrame) return;
      const last = await client.openRoomRecord(recordId);
      if (last == null || !current) return;
      return (await client.roomRecordFrame(recordId, last, seat)).final_zones;
    };
    void read().catch(() => undefined).then(cards => {
      if (current) setRecordCards({ id: recordId, cards });
    });
    return () => { current = false; };
  }, [client, recordId, seat, retryCards]);
  const [resultClosed, setResultClosed] = useState(false);
  const allowUndo = useGame(s => s.allowUndo);
  const fullLog = useGame(s => s.log);
  const log = review ? fullLog.slice(0, review.logLength) : fullLog;
  const busy = useGame((s) => s.busy);
  const error = useGame((s) => s.error);
  const savedAs = useGame((s) => s.savedAs);
  const replayFile = useGame((s) => s.replayFile);
  const [confirmConcede, setConfirmConcede] = useState(false);
  const [matchOpen, setMatchOpen] = useState(false);
  const matchMenuId = useId();
  const matchControlsRef = useRef<HTMLElement>(null);
  const matchToggle = useRef<HTMLButtonElement>(null);
  const concedeDialog = useRef<HTMLDialogElement>(null);
  const [heldPreview, setPreviewed] = usePreviewState();
  const touch = useCoarsePointer();
  const confirmEffectSkip = useSettings(s => s.confirmEffectSkip);
  const showAllMovesSetting = useSettings((s) => s.showAllMoves);
  const view = snapshot?.observation.view;
  const status = rewind.active ? "preview" : snapshot?.status;
  const payment = useDonPayment(!review && status === "your-move" ? view : undefined, pack, choose, snapshot?.online?.revision);
  // A pack without a board layout has no board to reach every move from: its list of moves is always there.
  // The knock-rummy table offers every legal choice on the table itself.
  const privateCards = pack?.game === "onepiece" && !!view && privateCardPrompt(view);
  const showAllMoves = !privateCards && !payment && !isGinPack(pack) && (showAllMovesSetting || !pack?.layout);
  useEffect(() => { if (review || status === "over") setMatchOpen(false); }, [review, status]);
  const [skip, setSkip] = useState<{ view: View; choice: Choice; action: string } | null>(null);
  // Every input path (including All moves and its number keys) comes here.
  // A confirmation only applies to the exact position that opened it.
  const blindPick = useRef<{ view: View; index: number } | null>(null);
  function choose(c: Choice) {
    const state = game.getState();
    if (rewind.active || !view || !pack || state.paused || state.busy || state.snapshot?.observation.view !== view || status !== "your-move") return;
    blindPick.current = view.prompt?.purpose === "blind-hand" && c.type === "mode" ? { view, index: c.index } : null;
    const action = confirmEffectSkip && declineText(view, pack, state.snapshot.observation.pending, c);
    if (action) setSkip({ view, choice: c, action });
    else void state.choose(c);
  }
  function chooseOrder(cards: Handle[]) {
    const state = game.getState();
    if (rewind.active || review || !view || !requiredOrder(view) || state.snapshot?.observation.view !== view) return;
    const [first, ...rest] = cards;
    if (first !== undefined) void state.choose({ type: "select", card: first }, undefined, rest);
  }
  useEffect(() => { setSkip(null); }, [view]);

  // The preview is not cleared by a new position: it follows the pointer (see usePreviewState), and shows the card's current state.
  const previewed = currentPreview(heldPreview, view);

  useEffect(() => {
    if (!matchOpen) return;
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !matchControlsRef.current?.contains(event.target)) setMatchOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      setMatchOpen(false);
      matchToggle.current?.focus();
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape, true);
    };
  }, [matchOpen]);

  // Keys 1-9 pick the matching entry of the options list.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (e.repeat || document.querySelector("dialog[open], .leave-room-confirm, .gift-guard") || !view || !showAllMoves || status !== "your-move" || e.ctrlKey || e.metaKey || e.altKey) return;
      if (t && (t.tagName === "INPUT" || t.tagName === "SELECT" || t.tagName === "TEXTAREA")) return;
      const c = choiceForKey(view, e.key);
      if (c) {
        e.preventDefault();
        choose(c);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view, status, game, showAllMoves, pack, confirmEffectSkip]);

  if (!snapshot || !view || !pack) {
    return (
      <main className="mx-auto max-w-xl p-6">
        <p className="mb-3">No game is open.</p>
        <Button kind="primary" onClick={() => nav({ to: "/" })}>
          Back to Home
        </Button>
      </main>
    );
  }
  if (nextRoom) return <main className="mx-auto max-w-xl p-6">
    <OnlineRoom pack={pack} rematch={{ room: nextRoom, deck: snapshot.observation.decks[view.viewer] ?? "", back: () => setNextRoom(null) }} />
  </main>;
  const friendRoom = snapshot.online && !snapshot.online.session_id && !appMatch && !snapshot.online.programs?.some(Boolean);
  const onlineRematch = friendRoom && !roundResult && client.rematchRoom && !occupied && <Button disabled={opening} onClick={async () => {
    setJoining(true);
    game.getState().clearError();
    try { setNextRoom(await client.rematchRoom!(snapshot.game_id)); }
    catch (e) { game.setState({ error: String(e) }); }
    finally { setJoining(false); }
  }}>Rematch</Button>;
  const over = snapshot.status === "over";
  const chat = { messages: snapshot.online?.messages, chatSeat: snapshot.human_seat,
    roomId: !rewind.active && snapshot.online?.chat_enabled ? snapshot.game_id : undefined, over };
  const outcome = snapshot.outcome;
  const friend = snapshot.hub?.mode === "friend";
  const back = snapshot.hub || snapshot.online ? "/hub" : "/";
  const builtIn = snapshot.hub ? `${PROGRAM_LEVELS[snapshot.hub.level].label} built-in program` : "Built-in program";
  const opponent = pack.game === "onepiece" && !friend && !snapshot.online ? builtIn : null;
  const readyText = friend ? `Player ${view.viewer + 1} to act` : opponent ?? "Your move";
  const thinkingText = opponent ? `${opponent} is thinking…` : "Opponent is thinking...";
  const program = snapshot.online?.programs?.[1 - view.viewer];
  const programName = appMatch?.name ?? (program && `${program.program_name} · ${program.level}`);
  const onlineClock = snapshot.online?.clock;
  const minutes = pack.layout && pack.life_tiebreaks ? 0 : roomMinutes(onlineClock?.timer);
  const overtime = onlineClock?.overtime_turn != null;
  const time = onlineClock && minutes ? `${overtime ? "Extra " : ""}${clockText((minutes + (overtime ? 5 : 0)) * 60000 - onlineClock.elapsed_ms, true)}${onlineClock.paused ? (rewind.active ? " · Paused" : " · Reconnecting") : ""}` : null;
  const openingKey = !rewind.active && !review && pack.layout ? mulliganKey(snapshot, pack) : null;
  const statusText = [openingKey ? "" : rewind.active ? (rewind.preview ? "Rewind preview" : "Rewind mode") : over ? "Game over" : snapshot.status === "your-move" ? readyText : thinkingText,
    programName, time].filter(Boolean).join(" · ");
  const mat = !!pack.layout;
  const shared = mat && usesSharedPlaymat(pack, view.players.length);
  const endPhase = !rewind.active && !over && snapshot.status === "your-move" && !view.prompt && view.legal_choices.some((c) => c.type === "end-phase") ? () => choose({ type: "end-phase" }) : null;

  const exportReplay = async () => {
    const path = await platform.pickReplaySavePath("my-game.replay.json");
    if (path) await game.getState().exportReplay(path);
  };
  const watch = async () => {
    if (snapshot.online || roundResult) {
      const result = roundResult ? {
        winner: roundResult.winner, turn: view.turn, decks: [],
        reason: { kind: "timeout" as const, cutoff: roundResult.cutoff, comparison: roundResult.reason },
      } : outcome;
      const opened = snapshot.online && await replay.getState().openRoom(snapshot, pack);
      if (game.getState().snapshot !== snapshot) return;
      if (opened || await replay.getState().openVisible(game.getState().visibleFrames(), pack, result)) {
        void nav({ to: "/replay" });
      } else game.setState({ error: replay.getState().error ?? "Replay unavailable." });
      return;
    }
    const id = await game.getState().exportReplay();
    if (!id || game.getState().snapshot !== snapshot) return;
    const opened = await replay.getState().open({ kind: "saved", id });
    if (game.getState().snapshot !== snapshot) return;
    if (opened) void nav({ to: "/replay" });
    else game.setState({ error: replay.getState().error });
  };
  const leave = async () => {
    // A closed referee must not delay leaving a finished board.
    if (over) {
      void game.getState().leave();
      void nav({ to: "/hub" });
    } else if (await game.getState().tryLeave() === "left") void nav({ to: back });
  };
  const concede = async () => {
    await game.getState().concede();
    if (snapshot.online && !game.getState().snapshot) void nav({ to: "/hub" });
  };
  const rematch = () => game.getState().rematch();

  const result = roundResult ?? outcome;
  const title = !result || result.winner === null ? "Draw" : result.winner === view.viewer ? "You win" : "You lose";
  const finishedSession = over && !!snapshot.online?.session_id;
  const piles = over ? snapshot.final_zones ?? (recordId !== undefined && recordCards?.id === recordId ? recordCards.cards : undefined) : undefined;
  const reveal = over && !piles ? snapshot.post_game_reveal : undefined;
  const backToPlay = finishedSession ? <Button kind="primary" onClick={() => void nav({ to: "/room" })}>Back to session</Button> : friendRoom
    ? <Button className="leave-result" aria-label="Back to Play" aria-description="Leaves the room" disabled={opening} onClick={leave}>
        Back to Play<small>Leaves the room</small>
      </Button>
    : <Button onClick={leave}>Back to Play</Button>;
  const resultBox = over && result && !resultClosed && createPortal(
    <Sheet title={title} className="match-result" onClose={() => setResultClosed(true)}
      actions={<>
        {finishedSession && <Button onClick={() => setResultClosed(true)}>View board</Button>}
        {!friendRoom && backToPlay}
        {onlineRematch}
        <Button kind="primary" disabled={opening} onClick={async () => {
          setWatching(true);
          try { await watch(); } finally { setWatching(false); }
        }}>Watch replay</Button>
        {friendRoom && backToPlay}
      </>}>
      <p className="text-muted">{roundResult ? `${roundResult.cutoff} · ${roundResult.reason}` :
        outcome && resultReason(outcome, view.viewer, pack.game === "onepiece")}</p>
      {snapshot.online && !snapshot.online.session_id && !appMatch && client.sessionRead &&
        !snapshot.online.programs?.some(Boolean) && <p className="text-muted">Both players need to update TCGgym for sessions</p>}
      {appMatch && !finishedSession && <button type="button" className="play-again" onClick={() => {
        void game.getState().leave();
        void nav({ to: "/play/$mode", params: { mode: "app" }, search: { program: appMatch.id }, state: { playAgain: appMatch } });
      }}>Play {appMatch.name} again</button>}
      <ErrorNote message={error} onClose={() => game.getState().clearError()} />
    </Sheet>, document.body);

  const finishedActions = <>
    {!finishedSession && backToPlay}
    <Button onClick={() => { setMatchOpen(false); setResultClosed(false); }}>Show result</Button>
    {roundResult && piles && <FinalCards piles={piles} viewer={view.viewer} pack={pack} />}
    {!roundResult && <>
      {onlineRematch}
      {!snapshot.online && <Button disabled={busy} onClick={rematch}>Rematch</Button>}
      {!snapshot.online && platform.native && <Button onClick={exportReplay}>Export replay</Button>}
      {!finishedSession && <FinalCards piles={piles} reveal={reveal} viewer={view.viewer} pack={pack} />}
      {!snapshot.online && outcome?.seed && <p className="break-words text-xs text-muted">Deal {outcome.seed}</p>}
    </>}
  </>;
  const live = !rewind.active && !review && !over && snapshot.status === "your-move" && !busy;
  const rewindButton = rewind.enabled && <Button disabled={busy || !rewind.view || rewind.active}
    onClick={() => { setMatchOpen(false); rewind.open(); }}>Rewind mode</Button>;
  const rewindRail = rewind.rail;
  const sessionButtons = (
    <section key="session" aria-label="Game" className="flex shrink-0 flex-col gap-1.5">
      {!over && (
        <>
          {rewindButton}
          {!snapshot.online && <Button className="session-btn" onClick={() => game.getState().save()} disabled={busy}>
            Save game
          </Button>}
          {confirmConcede ? (
            <div className="flex gap-1.5">
              <Button kind="danger" onClick={() => (setConfirmConcede(false), concede())}>
                Yes, concede
              </Button>
              <Button onClick={() => setConfirmConcede(false)}>Keep playing</Button>
            </div>
          ) : (
            <Button className="session-btn" onClick={() => setConfirmConcede(true)}>Concede</Button>
          )}
        </>
      )}
      {(!snapshot.online?.session_id || over) && <Button
        className="session-btn"
        onClick={leave}
      >
        {snapshot.online?.session_id ? "Leave session…" : "Leave game"}
      </Button>}
      {savedAs && <p role="status" className="text-xs text-good">Saved as {savedAs}. Resume it from Home.</p>}
    </section>
  );
  const matchControls = (
    <div className="match-strip" data-open-above={over && !shared || undefined}>
      <section ref={matchControlsRef} aria-label="Match" className="match-controls">
        {canPause(snapshot) && <MatchPause leave={leave} />}
        {!review && <>
          <button ref={matchToggle} type="button" className="match-toggle" aria-label="Match menu" aria-controls={matchMenuId} aria-expanded={matchOpen}
            onClick={() => setMatchOpen((open) => !open)}><svg width="20" height="20" viewBox="0 0 20 20" aria-hidden="true"><path d="M7 5h10M7 10h10M7 15h10" fill="none" stroke="currentColor" strokeWidth="1.7" /><circle cx="3" cy="5" r="1.3" fill="currentColor" /><circle cx="3" cy="10" r="1.3" fill="currentColor" /><circle cx="3" cy="15" r="1.3" fill="currentColor" /></svg></button>
          <div id={matchMenuId} hidden={!matchOpen} className="match-menu" role="group" aria-label="Match actions">
            {!over && <>
              {rewindButton}
              {snapshot.online ? null : allowUndo ? <Button onClick={() => { setMatchOpen(false); game.getState().pause(); }}>Review options</Button> :
                <Button disabled={busy} onClick={() => { setMatchOpen(false); matchToggle.current?.focus(); void game.getState().save(); }}>Save game</Button>}
              <Button disabled={busy} onClick={() => { setMatchOpen(false); concedeDialog.current?.showModal(); }}>Concede…</Button>
            </>}
            {over && finishedActions}
            <ReportProblem match={{ pack, format: playedFormat(snapshot) }} />
            {replayFile && <p role="status" className="text-xs text-good">{replayNote(replayFile)}</p>}
          </div>
          {!over && <dialog ref={concedeDialog} className="match-confirm" aria-label="Concede this match?" onClose={() => matchToggle.current?.focus()}>
            <h2 className="font-semibold">Concede this match?</h2>
            <div className="mt-3 flex flex-wrap gap-2">
              <Button autoFocus onClick={() => concedeDialog.current?.close()}>Keep playing</Button>
              <Button kind="danger" onClick={() => {
                concedeDialog.current?.close();
                void concede();
              }}>Concede</Button>
            </div>
          </dialog>}
        </>}
      </section>
      {allowUndo && !over && <ActionHistory />}
    </div>
  );
  const restedGift = boardRestedGift(view, pack);
  const confirmSkip = confirmEffectSkip && live && skip?.view === view && <ConfirmSkip
    action={skip.action} ability={currentAbility(view, pack, snapshot.observation.pending)}
    cancel={() => setSkip(null)}
    confirm={() => {
      setSkip(null);
      const state = game.getState();
      if (state.snapshot?.observation.view === skip.view && !state.busy) void state.choose(skip.choice);
    }} />;
  const skipGift = restedGift && <Button disabled={!live} onClick={() => choose({ type: "mode", index: 0 })}>Skip DON!!</Button>;
  const giftHint = restedGift && (restedGift.max === 1
    ? `${touch ? "Tap" : "Click"} a rested DON!! to attach it.`
    : `Pick up to ${restedGift.max} rested DON!!, then ${touch ? "tap" : "click"} the marked card.`) +
    // A format's variant (the Double DON!!) is one of them: it has its own spot and face, so say it is a choice too.
    giftVariantNote(view, pack, restedGift.cards);
  const clearingPrompt = busy && !!automaticPromptChoice(view, snapshot.observation.pending, pack);
  const onTable = boardPromptChoices(view, pack);
  const extra = mat ? unreachableChoices(view, pack) : [];
  const prompt = rewind.active || review || over || clearingPrompt ? null : openingKey ? (
    <OpeningMulligan key={openingKey} snapshot={snapshot} disabled={busy || !!error || paused} choose={choose} />
  ) : payment ? (
    <PaymentPanel payment={payment} disabled={!live} />
  ) : restedGift ? (
    <section aria-label="Give rested DON!!" className="prompt-box">
      <p className="text-sm font-semibold">{giftHint}</p>
      {skipGift}
    </section>
  ) : <PromptPanel key={snapshot.game_id} view={view} pack={pack} pending={snapshot.observation.pending} onChoose={live ? choose : undefined} onOrder={chooseOrder} extra={extra} touch={touch} onTable={onTable} />;
  const moves = !over && !clearingPrompt && showAllMoves ? <MovesList view={view} pack={pack} onChoose={choose} disabled={!live} open /> : null;
  const canEnd = live && !view.prompt && view.legal_choices.some((c) => c.type === "end-phase");
  const endButton = !openingKey && !over && !(mat && pack.game === "onepiece" && view.prompt) ? (
    <button type="button" disabled={!canEnd} onClick={() => choose({ type: "end-phase" })} className="end-btn rounded-md bg-accent px-3 py-2 text-sm font-semibold text-accent-ink hover:opacity-90">
      {canEnd || view.legal_choices.some((c) => c.type === "end-phase") ? `End ${view.phase} phase` : clearingPrompt ? (view.prompt?.purpose === "end-phase-order" ? "Ending turn…" : "Resolving…") : snapshot.status === "your-move" ? "Answer the question" : "Waiting..."}
    </button>
  ) : null;
  const controls = rewind.active || review ? null : (
    <section key="controls" aria-label="Turn controls" className="flex shrink-0 flex-col gap-1.5">
      {finishedSession && <>
        <strong>{title}</strong>
        {piles || reveal ? <FinalCards piles={piles} reveal={reveal} viewer={view.viewer} pack={pack} /> :
          recordId !== undefined && (client.finishedReplayCards || (client.openRoomRecord && client.roomRecordFrame)) && (recordCards?.id === recordId ?
            <Button onClick={() => { setRecordCards(undefined); setRetryCards(n => n + 1); }}>Retry loading cards</Button> :
            <small role="status">Loading opponent’s cards…</small>)}
        {backToPlay}
      </>}
      {moves}
      {endButton}
      {shared && savedAs && <p role="status" className="text-xs text-good">Saved as {savedAs}.</p>}
    </section>
  );
  const guidance = { canAct: live, pending: snapshot.observation.pending, ending: snapshot.observation.ending ?? false };
  const turn = <TurnLine over={over} view={view} pack={pack} status={review ? "" : statusText} {...(shared ? {} : guidance)} />;

  if (isGinPack(pack)) {
    const seatNames = view.players.map((p) => friend ? `Player ${p.seat + 1}` : p.seat === view.viewer ? "You" : snapshot.online ? snapshot.online.names?.[p.seat] || "Opponent" : "Built-in program");
    return (
      <main className="relative h-full min-h-0" data-rewind={rewind.active || undefined}>
          <RewindNotice live={liveGame} />
        <GinTable key={rewind.active ? "rewind" : review ? "history" : "live"}
          view={view}
          onChoose={!rewind.active && !review && !over && snapshot.status === "your-move" ? choose : undefined}
          busy={busy}
          names={seatNames}
          scope={String(snapshot.game_id)}
          outcome={outcome}
          rulesMarkdown={pack.rules_markdown ?? ""}
          status={[programName, time].filter(Boolean).join(" · ") || undefined}
          side={<>
            {snapshot.online && !over
              ? <SeatProblem message={error} busy={busy} retry={() => void game.getState().reconnect()} onClose={() => game.getState().clearError()} />
              : <ErrorNote message={error} onClose={() => game.getState().clearError()} />}
            <LogPanel navigation={rewind.navigation} log={log} {...chat} viewer={view.viewer} pack={pack} collapsible />
            {finishedSession && controls}
            {over ? matchControls : sessionButtons}
          </>}
          deferFinalScore
        />
        {resultBox}
        {rewindRail}
      </main>
    );
  }

  if (mat) {
    return (
      <PreviewContext.Provider value={setPreviewed}>
        <main className="relative h-full min-h-0" data-rewind={rewind.active || undefined}>
          <RewindNotice live={liveGame} />
          {confirmSkip}
          <section className="rotate-to-play" aria-label="Landscape required">
            <h1 className="text-lg font-semibold">Rotate your device to play</h1>
          </section>
          <div className="game-board-screen relative flex h-full min-h-0 w-full flex-col gap-1 overflow-hidden">
            {snapshot.online && !over && !review
              ? <SeatProblem message={error} busy={busy} retry={() => void game.getState().reconnect()} onClose={() => game.getState().clearError()} />
              : <ErrorNote message={error} onClose={() => game.getState().clearError()} />}
            <div className="min-h-0 flex-1">
              <Table key={rewind.active ? "rewind" : review ? "history" : "live"}
                view={view}
                pack={pack}
                payment={payment}
                sharedPlaymat={shared} hoveredCard={previewed}
                mode={rewind.active ? "rewind" : over ? "finished" : "live"}
                opponentReveal={reveal} finalZones={piles}
                onChoose={!rewind.active && !review && !over && snapshot.status === "your-move" ? choose : undefined}
                onGiveMany={rewind.active ? undefined : (first, then) => void game.getState().chooseAttachRun(first, then)}
                onGiveRested={rewind.active ? undefined : (cards) => {
                  const state = game.getState();
                  if (state.snapshot?.observation.view === view) void state.choose({ type: "mode", index: cards.length }, cards);
                }}
                busy={busy}
                moves={review || rewind.active ? undefined : snapshot.moves}
                blindPick={rewind.active ? null : blindPick.current}
                pending={snapshot.observation.pending}
                format={playedFormat(snapshot)}
                turn={turn}
                slots={{
                  log: <LogPanel key="log" navigation={rewind.navigation} log={log} {...chat} viewer={view.viewer} pack={pack} collapsible={!shared} resizable={shared} />,
                  preview: !shared && <PreviewPanel key="preview" card={previewed} pack={pack} stacked emptyHint={touch ? "Hold a card to read it." : ""} enlargeHint={!touch} />,
                  prompt: <>
                    {shared && !review && !over && <TurnGuidance view={view} pack={pack} {...guidance} />}
                    {!review && !over && <TurnOrderNotice observation={snapshot.observation} pack={pack} />}
                    {prompt}
                  </>,
                  controls,
                  session: shared || over ? matchControls : sessionButtons,
                }}
              />
            </div>
            {resultBox}
            {rewindRail}
          </div>
        </main>
      </PreviewContext.Provider>
    );
  }

  return (
    <PreviewContext.Provider value={setPreviewed}>
    <div className="relative flex h-full min-h-0 w-full flex-col gap-2 overflow-y-auto p-2" data-rewind={rewind.active || undefined}>
      <RewindNotice live={liveGame} />
      {confirmSkip}
      <Banner view={view} pack={pack} status={statusText} onEndPhase={endPhase} pending={snapshot.observation.pending} ending={snapshot.observation.ending ?? false} />
      {snapshot.online && !over
        ? <SeatProblem message={error} busy={busy} retry={() => void game.getState().reconnect()} onClose={() => game.getState().clearError()} />
        : <ErrorNote message={error} onClose={() => game.getState().clearError()} />}
      <div className="grid min-h-0 flex-1 gap-2 lg:grid-cols-[minmax(0,1fr)_300px]">
        <div className="flex min-h-0 flex-col gap-2">
          {prompt}
          <div className="min-h-0 flex-1">
            <Table key={rewind.active ? "rewind" : "live"} view={view} pack={pack} mode={rewind.active ? "rewind" : over ? "finished" : "live"} opponentReveal={reveal} finalZones={piles} onChoose={!rewind.active && !over && snapshot.status === "your-move" ? choose : undefined} busy={busy} pending={snapshot.observation.pending} format={playedFormat(snapshot)} />
          </div>
        </div>
        <aside className="flex min-h-0 flex-col gap-2 overflow-y-auto">
          <PreviewPanel card={previewed} pack={pack} />
          {!over && !privateCards && <MovesList view={view} pack={pack} onChoose={choose} disabled={!live} />}
          <div className="flex min-h-[7rem] flex-1 flex-col overflow-hidden">
            <LogPanel navigation={rewind.navigation} log={log} {...chat} viewer={view.viewer} pack={pack} />
          </div>
          {finishedSession && controls}
          {over ? matchControls : sessionButtons}
        </aside>
      </div>
      {resultBox}
      {rewindRail}
    </div>
    </PreviewContext.Provider>
  );
}

/** A rested-gift question that offers a format's variant DON!! (for example the Double DON!!): say it is one of the choices. */
function giftVariantNote(view: View, pack: PackInfo, cards: Handle[]): string {
  const idx = cardIndex(view);
  const id = cards.map((h) => idx.get(h)?.card.id).find((x) => x !== undefined && variantBonuses(pack).has(x));
  return id ? ` The ${pack.cards.find((c) => c.id === id)?.name ?? id} (+${variantBonuses(pack).get(id)}, in its own spot) is one of them.` : "";
}
