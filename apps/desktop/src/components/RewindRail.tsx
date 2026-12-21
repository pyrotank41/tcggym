import { useEffect, useRef, useState } from "react";
import type { GameSnapshot, ReplayFrame, RewindAction, RewindView } from "@tcggym/engine-client";
import { useServices } from "../app/context.tsx";
import { Button } from "./Ui.tsx";
import "./rewind-log.css";

// The live snapshot stays in the store and keeps polling. A historical frame
// never becomes a legal input source, even if it once belonged to our turn.
export function useRewind(live: GameSnapshot | null) {
  const { client } = useServices();
  const [cursor, setCursor] = useState<{ id: number; viewer: number; revision: number; target: number } | null>(null);
  const [frame, setFrame] = useState<ReplayFrame>();
  const [error, setError] = useState(false);
  const [retry, setRetry] = useState(0);
  const online = live?.online;
  const enabled = live?.status !== "over" && online?.rewind && !!client.rewindRoom;
  const view = enabled ? online?.take_back : undefined;
  const pending = view?.pending;
  const id = live?.game_id;
  const viewer = live?.human_seat;
  const browsing = !!view && cursor?.id === id && cursor?.viewer === viewer && cursor?.revision === view.revision;
  const target = pending?.target_revision ?? (browsing ? cursor.target : undefined);
  const historical = target !== undefined && target !== online?.revision;
  // Keep the last position painted during a scrub. Only the exact target
  // can be proposed or accepted, even while a previous position is visible.
  const preview = historical && frame && frame.replay_id === id &&
    frame.observation.view.viewer === viewer ? frame : undefined;
  const selected = preview?.step === target ? preview : undefined;
  useEffect(() => {
    if (!historical) setFrame(undefined);
  }, [historical, id, viewer]);
  useEffect(() => {
    if (pending || !browsing) setCursor(null);
  }, [pending, browsing]);
  useEffect(() => {
    setError(false);
    if (selected || !historical || target === undefined || id === undefined || viewer === undefined) return;
    let stop = false;
    // Coalesce a drag. Ignore responses from a previous selection or seat.
    const timer = window.setTimeout(() => {
      void client.replayFrame(id, target, viewer).then(next => {
        if (stop) return;
        if (next.replay_id !== id || next.step !== target || next.observation.view.viewer !== viewer) setError(true);
        else setFrame(next);
      }, () => { if (!stop) setError(true); });
    }, pending ? 0 : 65);
    return () => { stop = true; window.clearTimeout(timer); };
  }, [client, historical, id, target, viewer, retry, pending?.request, selected]);
  const active = !!pending || browsing;
  const snapshot = preview && live ? { ...live, observation: preview.observation, moves: undefined } : live;
  function select(step: number, loaded?: ReplayFrame) {
    if (!view || pending || id === undefined || viewer === undefined ||
        (step !== view.revision && !view.timeline.includes(step))) return;
    if (loaded) setFrame(loaded);
    setCursor({ id, viewer, revision: view.revision, target: step });
  }
  return {
    snapshot, preview, active, enabled, view,
    navigation: browsing && !pending && view ? { points: new Set([...view.timeline, view.revision]), target, select } : undefined,
    open: () => { if (view) select(view.revision); },
    close: () => setCursor(null),
    rail: active && view && live && target !== undefined && <RewindRail
      key={JSON.stringify([id, viewer, view.revision, pending?.request])} id={live.game_id} liveBoard={live.observation.view} view={view} target={target}
      frame={selected} failed={error} retry={() => setRetry(n => n + 1)}
      select={select}
      close={() => setCursor(null)} />,
  };
}

// Use the referee's chronological log. The program may answer between polls,
// so a pending state or a change of turn alone cannot tell us the outcome.
export function RewindNotice({ live }: { live: GameSnapshot | null }) {
  const id = live?.game_id;
  const log = live?.log;
  const seen = useRef({ id, length: log?.length ?? 0 });
  const [notice, setNotice] = useState<{ text: string }>();
  useEffect(() => {
    const previous = seen.current;
    seen.current = { id, length: log?.length ?? 0 };
    if (id !== previous.id || !log) { setNotice(undefined); return; }
    for (let i = log.length - 1; i >= previous.length; i--) {
      const text = log[i]!.text.split(" Program: ")[0]!;
      if (/^Rewind (accepted|declined|proposal expired|proposal cancelled)\./.test(text)) {
        setNotice({ text });
        break;
      }
    }
  }, [id, log]);
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(undefined), 4500);
    return () => window.clearTimeout(timer);
  }, [notice]);
  return notice && <div className="rewind-notice" role="status">{notice.text}</div>;
}

export function RewindRail({ id, view, liveBoard, target, frame, failed, retry, select, close }: {
  id: number; view: RewindView; target: number; frame?: ReplayFrame; failed: boolean;
  liveBoard?: GameSnapshot["observation"]["view"];
  retry(): void; select(step: number, loaded?: ReplayFrame): void; close(): void;
}) {
  const { client, game } = useServices();
  const [sending, setSending] = useState(false);
  const [error, setError] = useState(false);
  const { timeline, pending, remaining, cooldown_ms } = view;
  const [seconds, setSeconds] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const points = [...timeline, view.revision];
  const index = points.indexOf(target);
  const count = timeline.length - index;
  const board = target === view.revision ? liveBoard : frame?.observation.view;
  const remembered = useRef(new Map<number, number>());
  const legacy = useLegacyTurns(id, view, liveBoard, !pending);
  const starts = view.turn_starts?.length
    ? points.filter(step => step === points[0] || view.turn_starts!.includes(step))
      .map((step, i, all) => ({ step, turn: (liveBoard?.turn ?? all.length) - all.length + i + 1 }))
    : legacy.starts;
  const nextTurnIndex = starts.findIndex(start => start.step > target);
  const turnIndex = (nextTurnIndex < 0 ? starts.length : nextTurnIndex) - 1;
  const start = starts[turnIndex];
  const next = starts[turnIndex + 1];
  const moves = start ? points.filter(step => step >= start.step && (!next || step < next.step)) : [];
  const moveIndex = moves.indexOf(target);
  useEffect(() => {
    if (start) remembered.current.set(start.step, target);
  }, [start?.step, target]);

  function goTurn(i: number) {
    const destination = starts[i];
    if (destination) select(remembered.current.get(destination.step) ?? destination.step);
  }
  const ready = target === view.revision || !!frame;
  useEffect(() => {
    if (!pending) return;
    const end = performance.now() + pending.left_ms;
    const tick = () => setSeconds(Math.max(0, Math.ceil((end - performance.now()) / 1000)));
    tick();
    const timer = window.setInterval(tick, 200);
    return () => clearInterval(timer);
  }, [pending?.request, pending?.left_ms]);
  useEffect(() => { heading.current?.focus({ preventScroll: true }); }, []);
  useEffect(() => {
    if (pending) return;
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented && !document.querySelector("dialog[open]")) close();
    };
    document.addEventListener("keydown", escape);
    return () => document.removeEventListener("keydown", escape);
  }, [pending, close]);

  async function act(op: RewindAction) {
    if (sending || !client.rewindRoom) return;
    setSending(true);
    setError(false);
    try {
      await client.rewindRoom(id, op);
      if (game.getState().snapshot?.game_id === id) await game.getState().pollRoom();
      // Keep the proposal visible while the other player decides. The next
      // poll replaces the browsing state with the referee's pending request.
      if (op.kind !== "ask") close();
    } catch {
      setError(true);
      if (game.getState().snapshot?.game_id === id) await game.getState().pollRoom();
    } finally { setSending(false); }
  }
  const wait = !ready && (failed ? <>
    <p role="alert">Couldn’t load this position.</p><Button onClick={retry}>Retry preview</Button>
  </> : <p role="status">Loading preview…</p>);
  const label = count ? count + (count === 1 ? " move back" : " moves back") : "Live position";
  return <section className="rewind-tray" data-browsing={!pending || undefined} data-proposed={pending?.mine || undefined} aria-label="Rewind">
    <h2 ref={heading} tabIndex={-1}>{!pending ? "Rewind mode" : pending.mine ? "Rewind proposed" : "Accept rewind?"}</h2>
    {pending ? <>
      <strong>{pending.description}</strong>
      {wait}
      <p>Both players may have seen cards since then. Card order will be restored exactly.</p>
      <p className="rewind-time"><strong>0:{String(seconds).padStart(2, "0")}</strong> left · Clock paused</p>
      {pending.mine
        ? <Button disabled={sending || !seconds} onClick={() => void act({ kind: "cancel", request: pending.request })}>Cancel proposal</Button>
        : <>
          <div className="rewind-actions">
            <Button kind="primary" disabled={sending || !seconds || !ready} onClick={() => void act({ kind: "accept", request: pending.request })}>Accept</Button>
            <Button disabled={sending || !seconds} onClick={() => void act({ kind: "decline", request: pending.request })}>Decline</Button>
          </div>
          <button className="rewind-mute" type="button" disabled={sending || !seconds}
            onClick={() => void act({ kind: "mute", request: pending.request })}>Decline and mute this game</button>
        </>}
    </> : <>
      {timeline.length ? <>
        <div className="rewind-timeline">
          {start && <>
            <div className="rewind-turn-picker">
              <button type="button" aria-label="Previous turn" disabled={sending || turnIndex <= 0} onClick={() => goTurn(turnIndex - 1)}>‹</button>
              <select aria-label="Turn" value={turnIndex} disabled={sending} onChange={e => goTurn(Number(e.target.value))}>
                {starts.map(({ step, turn }, i) => <option key={step} value={i}>Turn {turn}</option>)}
              </select>
              <button type="button" aria-label="Next turn" disabled={sending || !next} onClick={() => goTurn(turnIndex + 1)}>›</button>
            </div>
            <div className="rewind-range">
              <input className="rewind-tray-slider" type="range" aria-label="Moves in this turn"
                aria-valuetext={`Move ${moveIndex + 1} of ${moves.length} · ${label}`}
                min={0} max={moves.length - 1} disabled={sending || moves.length < 2}
                value={moveIndex} onChange={e => select(moves[Number(e.target.value)]!)} />
              <div className="rewind-stops" aria-hidden="true">
                {moves.map((step, i) => <span key={step} data-selected={i === moveIndex || undefined} />)}
              </div>
            </div>
            <div className="rewind-move-picker">
              <button type="button" aria-label="Previous move" disabled={sending || index <= 0} onClick={() => select(points[index - 1]!)}>‹</button>
              <span>Move {moveIndex + 1}/{moves.length}</span>
              <button type="button" aria-label="Next move" disabled={sending || !count} onClick={() => select(points[index + 1]!)}>›</button>
            </div>
          </>}
        </div>
        <strong aria-live="polite">{label}</strong>
        {legacy.failed ? <p role="alert">Couldn’t load the turn list. <Button onClick={legacy.retry}>Retry</Button></p> :
          !start ? <p role="status">Finding turns…</p> :
          wait || (board && <p className="rewind-phase">{board.active === board.viewer ? "Your turn" : "Opponent’s turn"} {board.turn} · {board.phase} phase</p>)}
        {remaining === 0 ? <p>No agreed rewinds left this game.</p> : cooldown_ms > 0 ?
          <p>Wait {Math.ceil(cooldown_ms / 1000)}s before proposing again.</p> :
          <p className="rewind-time">{remaining === null ? "Unlimited rewinds" : remaining + (remaining === 1 ? " rewind left" : " rewinds left") + " · Shared limit"}<br />The clock runs until you send.</p>}
        <Button kind="primary" disabled={sending || !count || !ready || remaining === 0 || cooldown_ms > 0}
          onClick={() => void act({ kind: "ask", revision: view.revision, target_revision: target })}>Rewind to here</Button>
      </> : <p>No earlier moves yet. Rewind starts after opening choices.</p>}
      <Button disabled={sending} onClick={close}>Back to game</Button>
    </>}
    {error && <p role="alert">Couldn’t confirm. Check the match log.</p>}
  </section>;
}

/** Older referees omit turn starts. Discover them using only this seat's supplied positions. */
function useLegacyTurns(id: number, view: RewindView, liveBoard: GameSnapshot["observation"]["view"] | undefined, enabled: boolean) {
  const { client } = useServices();
  const [starts, setStarts] = useState<{ step: number; turn: number }[]>([]);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const timeline = view.timeline.join(",");
  const viewer = liveBoard?.viewer;
  const liveTurn = liveBoard?.turn;
  const needed = enabled && !view.turn_starts?.length && !!timeline;
  useEffect(() => {
    if (!needed || viewer === undefined || liveTurn === undefined) return;
    let cancelled = false;
    const points = [...timeline.split(",").map(Number), view.revision];
    async function turn(index: number) {
      if (cancelled) throw Error("Rewind closed");
      const step = points[index]!;
      const frame = await client.replayFrame(id, step, viewer!);
      if (frame.replay_id !== id || frame.step !== step || frame.observation.view.viewer !== viewer)
        throw Error("Unexpected seat frame");
      return frame.observation.view.turn;
    }
    const boundaries: typeof starts = [];
    async function scan(lo: number, hi: number, first: number, last: number) {
      if (first === last) return;
      if (hi === lo + 1) {
        boundaries.push({ step: points[hi]!, turn: last });
        return;
      }
      const mid = Math.floor((lo + hi) / 2);
      const middle = await turn(mid);
      await scan(lo, mid, first, middle);
      await scan(mid, hi, middle, last);
    }
    setFailed(false);
    void (async () => {
      const first = await turn(0);
      boundaries.push({ step: points[0]!, turn: first });
      await scan(0, points.length - 1, first, liveTurn);
      if (!cancelled) setStarts(boundaries);
    })().catch(() => { if (!cancelled) setFailed(true); });
    return () => { cancelled = true; };
  }, [client, id, viewer, liveTurn, needed, timeline, view.revision, attempt]);
  return { starts, failed, retry: () => setAttempt(n => n + 1) };
}
