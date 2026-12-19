import { ActionHistory, MatchPause } from "../components/MatchPause.tsx";
import { OnlineRoom } from "./OnlineRoom.tsx";
import { clockText, roomMinutes } from "../lib/matchTimer.ts";
import type { RoomAdmission } from "@tcggym/engine-client";
import { canPause } from "../lib/review.ts";
import { playedFormat } from "../lib/formats.ts";
import { useEffect, useId, useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { Choice, View, Handle, Outcome, PackInfo } from "@tcggym/engine-client";
import { useGame, useServices, useSettings } from "../app/context.tsx";
import { Banner, TurnLine } from "../components/Banner.tsx";
import { boardPromptChoices, boardRestedGift, unreachableChoices } from "../lib/reach.ts";
import { ConfirmSkip } from "../components/AbilityDecision.tsx";
import { LeaveConfirm } from "../components/LeaveConfirm.tsx";
import { currentAbility, declineText } from "../lib/ability.ts";
import { automaticExpiryChoice, cardIndex } from "../lib/choices.ts";
import { variantBonuses } from "../lib/cards.ts";
import { useCoarsePointer } from "../lib/viewport.ts";
import { FinalCards } from "../components/FinalCards.tsx";
import { LogPanel } from "../components/LogPanel.tsx";
import { choiceForKey, MovesList } from "../components/MovesList.tsx";
import { PreviewContext, PreviewPanel, currentPreview, usePreviewState } from "../components/Preview.tsx";
import { PromptPanel } from "../components/PromptPanel.tsx";
import { Table } from "../components/Table.tsx";
import { tide } from "../prints/tide.ts";
import { GinHandover, GinTable } from "../components/gin/GinTable.tsx";
import { isGinPack } from "../components/gin/ginView.ts";
import { Button, ErrorNote } from "../components/Ui.tsx";
import { PROGRAM_LEVELS } from "../stores/profile.ts";

/** A file the player chose is named; a replay kept in the app's own list is not shown by its internal id. */
function replayNote(file: string): string {
  return /[\\/]/.test(file) ? `Replay written to ${file}.` : "Replay saved. Find it under Replays.";
}

function resultLine(o: Outcome, seat: number) {
  const how = o.reason.kind === "timeout" ? `Time ran out · ${o.reason.cutoff} · ${o.reason.comparison}` :
    o.reason.kind === "counter-loss"
      ? `a player's ${o.reason.counter} ran out`
      : o.reason.kind === "deck-out"
        ? "a player could not draw"
        : o.reason.kind === "turn-limit"
          ? "the turn limit was reached"
          : o.reason.kind === "damage-out"
            ? "a player was hit with nothing left to lose"
            : o.reason.kind === "loop"
              ? "effects kept triggering each other without end"
              : o.reason.kind === "effect"
                ? "a card's effect decided the game"
                : o.reason.kind === "score"
                  ? "a player reached the target score"
                  : o.winner === seat ? "your opponent conceded" : "you conceded";
  if (o.winner === null) return { head: o.reason.kind === "timeout" ? "Time ran out. No winner." : "The game is a draw.", how };
  return o.winner === seat ? { head: "You win!", how } : { head: o.reason.kind === "conceded" ? "You conceded." : "You lose.", how };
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
  const [nextRoom, setNextRoom] = useState<RoomAdmission | null>(null);
  const [joining, setJoining] = useState(false);
  const nav = useNavigate();
  const game = useServices().game;
  const review = useGame(s => s.review);
  const snapshot = useGame(s => s.review?.snapshot ?? s.snapshot);
  const pack = useGame((s) => s.pack);
  const roundResult = useGame(s => s.roundResult);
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
  // A pack without a board layout has no board to reach every move from: its list of moves is always there.
  // The knock-rummy table offers every legal choice on the table itself.
  const showAllMoves = !isGinPack(pack) && (showAllMovesSetting || !pack?.layout);
  const view = snapshot?.observation.view;
  const status = snapshot?.status;
  const room = snapshot?.online && status !== "over" ? snapshot.game_id : null;
  // While this player decides, the referee updates chat and the clock. The
  // timer counts locally between checks. Check less often, well inside the
  // referee's 5-second contact window. Waiting for the opponent, including
  // right after this player's move, keeps fast updates.
  const every = status === "your-move" ? 2000 : 750;
  useEffect(() => {
    if (room === null) return;
    let stopped = false;
    const poll = async () => {
      await game.getState().pollRoom();
      if (!stopped) timer = setTimeout(poll, every);
    };
    let timer = setTimeout(poll, every);
    return () => { stopped = true; clearTimeout(timer); };
  }, [game, room, every]);

  useEffect(() => { if (review) setMatchOpen(false); }, [review]);
  const [skip, setSkip] = useState<{ view: View; choice: Choice; action: string } | null>(null);
  // Every input path (including All moves and its number keys) comes here.
  // A confirmation only applies to the exact position that opened it.
  const blindPick = useRef<{ view: View; index: number } | null>(null);
  function choose(c: Choice) {
    const state = game.getState();
    if (!view || !pack || state.paused || state.busy || state.snapshot?.observation.view !== view || status !== "your-move") return;
    blindPick.current = view.prompt?.purpose === "blind-hand" && c.type === "mode" ? { view, index: c.index } : null;
    const action = confirmEffectSkip && declineText(view, pack, state.snapshot.observation.pending, c);
    if (action) setSkip({ view, choice: c, action });
    else void state.choose(c);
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
      if (e.repeat || document.querySelector("dialog[open]") || !view || !showAllMoves || status !== "your-move" || e.ctrlKey || e.metaKey || e.altKey) return;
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
  const onlineRematch = snapshot.online && client.rematchRoom && !snapshot.online.programs?.some(Boolean) && <Button disabled={joining} onClick={async () => {
    setJoining(true);
    try { setNextRoom(await client.rematchRoom!(snapshot.game_id)); }
    catch (e) { game.setState({ error: String(e) }); }
    finally { setJoining(false); }
  }}>Rematch</Button>;
  const over = snapshot.status === "over";
  const chat = { messages: snapshot.online?.messages, chatSeat: snapshot.human_seat,
    roomId: snapshot.online?.chat_enabled ? snapshot.game_id : undefined, over };
  const outcome = snapshot.outcome;
  const friend = snapshot.hub?.mode === "friend";
  const back = snapshot.hub || snapshot.online ? "/hub" : "/";
  const builtIn = snapshot.hub ? `${PROGRAM_LEVELS[snapshot.hub.level].label} built-in program` : "Built-in program";
  const opponent = pack.game === "onepiece" && !friend && !snapshot.online ? builtIn : null;
  const readyText = friend ? `Player ${view.viewer + 1} to act` : opponent ?? "Your move";
  const thinkingText = opponent ? `${opponent} is thinking…` : "Opponent is thinking...";
  const program = snapshot.online?.programs?.[1 - view.viewer];
  const onlineClock = snapshot.online?.clock;
  const minutes = pack.layout && pack.game === "onepiece" ? 0 : roomMinutes(onlineClock?.timer);
  const overtime = onlineClock?.overtime_turn != null;
  const time = onlineClock && minutes ? `${overtime ? "Extra " : ""}${clockText((minutes + (overtime ? 5 : 0)) * 60000 - onlineClock.elapsed_ms, true)}${onlineClock.paused ? " · Reconnecting" : ""}` : null;
  const statusText = [over ? "Game over" : snapshot.status === "your-move" ? readyText : thinkingText,
    program && `${program.program_name} · ${program.level}`, time].filter(Boolean).join(" · ");
  const mat = !!pack.layout;
  const shared = mat && pack.game === "onepiece" && view.players.length === 2;
  const endPhase = !over && snapshot.status === "your-move" && !view.prompt && view.legal_choices.some((c) => c.type === "end-phase") ? () => choose({ type: "end-phase" }) : null;

  const exportReplay = async () => {
    const path = await platform.pickReplaySavePath("my-game.replay.json");
    if (path) await game.getState().exportReplay(path);
  };
  const watch = async () => {
    if (snapshot.online) {
      if (await replay.getState().openRoom(snapshot, pack)) void nav({ to: "/replay" });
      else game.setState({ error: replay.getState().error });
      return;
    }
    const id = await game.getState().exportReplay();
    if (id && (await replay.getState().open({ kind: "saved", id }))) void nav({ to: "/replay" });
  };
  const leave = async () => {
    if (await game.getState().tryLeave() === "left") void nav({ to: back });
  };
  const rematch = () => game.getState().rematch();

  const resultBox = (outcome: NonNullable<typeof snapshot.outcome>) => (
        <section role="dialog" aria-modal="false" aria-label="Game result" className={`rounded-xl border-2 border-accent bg-surface p-4 shadow-lg ${mat ? "absolute left-1/2 top-1/2 z-50 w-[min(560px,90%)] -translate-x-1/2 -translate-y-1/2" : ""}`}>
          <h2 className="text-2xl font-semibold">{friend && outcome.winner !== null ? `Player ${outcome.winner + 1} wins!` : resultLine(outcome, view.viewer).head}</h2>
          <p className="text-muted">
            {resultLine(outcome, view.viewer).how}; turn {outcome.turn}. {!snapshot.online && <>Decks: {outcome.decks.join(" vs ")}.</>}
          </p>
          {outcome.seed && <p className="mt-1 text-sm">
            Seed for this game: <code className="rounded bg-surface2 px-1.5 py-0.5">{outcome.seed}</code> <span className="text-muted">(use it in the advanced panel to replay the same deal)</span>
          </p>}
          <div className="mt-3 flex flex-wrap gap-2">
            {onlineRematch}
            {!snapshot.online && <><Button kind="primary" onClick={rematch}>
              Rematch
            </Button>
            <Button onClick={exportReplay} disabled={!platform.native}>Export replay</Button></>}
            <FinalCards piles={snapshot.final_zones} reveal={snapshot.post_game_reveal} viewer={view.viewer} pack={pack} />
            <Button onClick={watch}>Watch replay</Button>
            <Button onClick={leave}>
              {snapshot.hub || snapshot.online ? "Back to hub" : "Back to Home"}
            </Button>
          </div>
          {replayFile && <p role="status" className="mt-2 text-sm text-good">{replayNote(replayFile)}</p>}
        </section>
  );
  const live = !review && !over && snapshot.status === "your-move" && !busy;
  const sessionButtons = (
    <section key="session" aria-label="Game" className="flex shrink-0 flex-col gap-1.5">
      {!over && (
        <>
          {!snapshot.online && <Button className="session-btn" onClick={() => game.getState().save()} disabled={busy}>
            Save game
          </Button>}
          {confirmConcede ? (
            <div className="flex gap-1.5">
              <Button kind="danger" onClick={() => (setConfirmConcede(false), game.getState().concede())}>
                Yes, concede
              </Button>
              <Button onClick={() => setConfirmConcede(false)}>Keep playing</Button>
            </div>
          ) : (
            <Button className="session-btn" onClick={() => setConfirmConcede(true)}>Concede</Button>
          )}
        </>
      )}
      <Button
        className="session-btn"
        onClick={leave}
      >
        Leave game
      </Button>
      {savedAs && <p role="status" className="text-xs text-good">Saved as {savedAs}. Resume it from Home.</p>}
    </section>
  );
  const matchControls = shared && !roundResult && (!over || (platform.native && !snapshot.online)) ? (
    <div className="match-strip">
      <section ref={matchControlsRef} aria-label="Match" className="match-controls">
        {canPause(snapshot) && <MatchPause leave={leave} />}
        {!review && <>
          <button ref={matchToggle} type="button" className="match-toggle" aria-controls={matchMenuId} aria-expanded={matchOpen}
            onClick={() => setMatchOpen((open) => !open)}>{over ? "Replay options" : "Match menu"}</button>
          <div id={matchMenuId} hidden={!matchOpen} className="match-menu" role="group" aria-label="Match actions">
            {!over && <>
              {snapshot.online ? null : allowUndo ? <Button onClick={() => { setMatchOpen(false); game.getState().pause(); }}>Review options</Button> :
                <Button disabled={busy} onClick={() => { setMatchOpen(false); matchToggle.current?.focus(); void game.getState().save(); }}>Save game</Button>}
              <Button disabled={busy} onClick={() => { setMatchOpen(false); concedeDialog.current?.showModal(); }}>Concede…</Button>
            </>}
            {over && platform.native && !snapshot.online && <Button onClick={exportReplay}>Export replay</Button>}
            {!over && <Button onClick={leave}>Leave game</Button>}
            {replayFile && <p role="status" className="text-xs text-good">{replayNote(replayFile)}</p>}
          </div>
          {!over && <dialog ref={concedeDialog} className="match-confirm" aria-label="Concede this match?" onClose={() => matchToggle.current?.focus()}>
            <h2 className="font-semibold">Concede this match?</h2>
            <div className="mt-3 flex flex-wrap gap-2">
              <Button autoFocus onClick={() => concedeDialog.current?.close()}>Keep playing</Button>
              <Button kind="danger" onClick={() => {
                concedeDialog.current?.close();
                void game.getState().concede();
              }}>Concede</Button>
            </div>
          </dialog>}
        </>}
      </section>
      {allowUndo && !over && <ActionHistory />}
    </div>
  ) : <div />;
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
  const clearingExpiries = busy && !!automaticExpiryChoice(view);
  const onTable = boardPromptChoices(view, pack);
  const extra = mat ? unreachableChoices(view, pack) : [];
  const prompt = review || over || clearingExpiries ? null : restedGift ? (
    <section aria-label="Give rested DON!!" className="prompt-box">
      <p className="text-sm font-semibold">{giftHint}</p>
      {skipGift}
    </section>
  ) : <PromptPanel view={view} pack={pack} pending={snapshot.observation.pending} onChoose={live ? choose : undefined} extra={extra} touch={touch} onTable={onTable} />;
  const moves = !over && showAllMoves ? <MovesList view={view} pack={pack} onChoose={choose} disabled={!live} open /> : null;
  const canEnd = live && !view.prompt && view.legal_choices.some((c) => c.type === "end-phase");
  const endButton = !over && !(mat && pack.game === "onepiece" && view.prompt) ? (
    <button type="button" disabled={!canEnd} onClick={() => choose({ type: "end-phase" })} className="end-btn rounded-md bg-accent px-3 py-2 text-sm font-semibold text-accent-ink hover:opacity-90">
      {canEnd || view.legal_choices.some((c) => c.type === "end-phase") ? `End ${view.phase} phase` : clearingExpiries ? "Ending turn…" : snapshot.status === "your-move" ? "Answer the question" : "Waiting..."}
    </button>
  ) : null;
  const controls = review ? null : (
    <section key="controls" aria-label="Turn controls" className="flex shrink-0 flex-col gap-1.5">
      {moves}
      {endButton}
      {shared && savedAs && <p role="status" className="text-xs text-good">Saved as {savedAs}.</p>}
      {shared && roundResult && <>
        <section className="prompt-box" role="status">
          <h2>{roundResult.winner === null ? "Draw" : friend ? "Player " + (roundResult.winner + 1) + " wins" :
            roundResult.winner === view.viewer ? "You win!" : "Opponent wins"}</h2>
          <p>{roundResult.cutoff}</p>
          <p>{roundResult.reason}</p>
        </section>
        <Button kind="primary" disabled={busy} onClick={leave}>Back to game hub</Button>
      </>}
      {shared && over && !roundResult && <>
        {outcome && <p className="text-sm font-semibold" role="status">
          {friend && outcome.winner !== null ? `Player ${outcome.winner + 1} wins!` : resultLine(outcome, view.viewer).head}
        </p>}
        {outcome?.reason.kind === "timeout" && <p>{resultLine(outcome, view.viewer).how}</p>}
        {onlineRematch}
        {!snapshot.online && <Button kind="primary" className="end-btn" disabled={busy} onClick={rematch}>Rematch</Button>}
        <FinalCards piles={snapshot.final_zones} reveal={snapshot.post_game_reveal} viewer={view.viewer} pack={pack} />
        <Button onClick={watch}>Watch replay</Button>
        <Button onClick={leave}>{snapshot.online ? "Back to hub" : snapshot.hub ? "Change decks" : "Back to Home"}</Button>
      </>}
    </section>
  );
  const turn = <TurnLine over={over} view={view} pack={pack} status={review ? "" : statusText} canAct={live} pending={snapshot.observation.pending} ending={snapshot.observation.ending ?? false} />;

  if (isGinPack(pack)) {
    const seatNames = view.players.map((p) => friend ? `Player ${p.seat + 1}` : p.seat === view.viewer ? "You" : snapshot.online ? "Opponent" : "Built-in program");
    return (
      <main className="relative h-full min-h-0">
        <GinTable key={review ? "history" : "live"}
          view={view}
          onChoose={!review && !over && snapshot.status === "your-move" ? choose : undefined}
          busy={busy}
          names={seatNames}
          scope={String(snapshot.game_id)}
          outcome={outcome}
          rulesMarkdown={pack.rules_markdown ?? ""}
          status={[program && `${program.program_name} · ${program.level}`, time].filter(Boolean).join(" · ") || undefined}
          side={<>
            <ErrorNote message={error} onClose={() => game.getState().clearError()} />
            {error && snapshot.online && !over && <Button disabled={busy} onClick={() => void game.getState().reconnect()}>Reconnect to match</Button>}
            <LogPanel log={log} {...chat} viewer={view.viewer} pack={pack} collapsible />
            {over ? <section aria-label="Game" className="flex shrink-0 flex-col gap-1.5">
              {onlineRematch}
              {!snapshot.online && <Button kind="primary" disabled={busy} onClick={rematch}>Rematch</Button>}
              <Button onClick={watch}>Watch replay</Button>
              <Button onClick={leave}>{back === "/hub" ? "Back to hub" : "Back to Home"}</Button>
              {replayFile && <p role="status" className="text-xs text-good">{replayNote(replayFile)}</p>}
            </section> : sessionButtons}
          </>}
          matchEnd={<>
            {onlineRematch}
            {!snapshot.online && <Button kind="primary" disabled={busy} onClick={rematch}>Rematch</Button>}
            {!snapshot.online && platform.native && <Button onClick={exportReplay}>Export replay</Button>}
            <Button onClick={watch}>Watch replay</Button>
          </>}
        />
      </main>
    );
  }

  if (mat) {
    return (
      <PreviewContext.Provider value={setPreviewed}>
        <main className="relative h-full min-h-0">
          {confirmSkip}
          <section className="rotate-to-play" aria-label="Landscape required">
            <h1 className="text-lg font-semibold">Rotate your device to play</h1>
          </section>
          <div className="game-board-screen relative flex h-full min-h-0 w-full flex-col gap-1 overflow-hidden">
            <ErrorNote message={error} onClose={() => game.getState().clearError()} />
            {error && snapshot.online && !over && !review && <Button disabled={busy} onClick={() => void game.getState().reconnect()}>Reconnect to match</Button>}
            <div className="min-h-0 flex-1">
              <Table key={review ? "history" : "live"}
                view={view}
                pack={pack}
                sharedPlaymat={shared}
                mode={over ? "finished" : "live"}
                finalZones={over ? snapshot.final_zones : undefined}
                onChoose={!review && !over && snapshot.status === "your-move" ? choose : undefined}
                onGiveMany={(first, then) => void game.getState().chooseAttachRun(first, then)}
                onGiveRested={(cards) => void game.getState().choose({ type: "mode", index: cards.length }, cards)}
                busy={busy}
                moves={review ? undefined : snapshot.moves}
                blindPick={blindPick.current}
                pending={snapshot.observation.pending}
                format={playedFormat(snapshot)}
                turn={turn}
                slots={{
                  log: <LogPanel key="log" log={log} {...chat} viewer={view.viewer} pack={pack} collapsible={!shared} />,
                  preview: <PreviewPanel key="preview" card={shared && previewed ? { info: previewed.info, id: previewed.id } : previewed} pack={pack} stacked emptyHint={touch ? "Hold a card to read it." : ""} enlargeHint={!touch} />,
                  prompt,
                  controls,
                  session: shared ? matchControls : sessionButtons,
                }}
              />
            </div>
            {!shared && over && outcome && resultBox(outcome)}
          </div>
        </main>
      </PreviewContext.Provider>
    );
  }

  return (
    <PreviewContext.Provider value={setPreviewed}>
    <div className="relative flex h-full min-h-0 w-full flex-col gap-2 overflow-y-auto p-2">
      {confirmSkip}
      <Banner view={view} pack={pack} status={statusText} onEndPhase={endPhase} pending={snapshot.observation.pending} ending={snapshot.observation.ending ?? false} />
      <ErrorNote message={error} onClose={() => game.getState().clearError()} />
            {error && snapshot.online && !over && <Button disabled={busy} onClick={() => void game.getState().reconnect()}>Reconnect to match</Button>}
      <div className="grid min-h-0 flex-1 gap-2 lg:grid-cols-[minmax(0,1fr)_300px]">
        <div className="flex min-h-0 flex-col gap-2">
          {prompt}
          <div className="min-h-0 flex-1">
            <Table view={view} pack={pack} mode={over ? "finished" : "live"} finalZones={over ? snapshot.final_zones : undefined} onChoose={!over && snapshot.status === "your-move" ? choose : undefined} busy={busy} pending={snapshot.observation.pending} format={playedFormat(snapshot)} />
          </div>
        </div>
        <aside className="flex min-h-0 flex-col gap-2 overflow-y-auto">
          <PreviewPanel card={previewed} pack={pack} />
          {!over && <MovesList view={view} pack={pack} onChoose={choose} disabled={!live} />}
          <div className="flex min-h-[7rem] flex-1 flex-col overflow-hidden">
            <LogPanel log={log} {...chat} viewer={view.viewer} pack={pack} />
          </div>
          {sessionButtons}
        </aside>
      </div>
      {over && outcome && resultBox(outcome)}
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
