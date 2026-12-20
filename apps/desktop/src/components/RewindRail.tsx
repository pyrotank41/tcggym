import { useEffect, useRef, useState } from "react";
import type { GameSnapshot, ReplayFrame, RewindAction, RewindView } from "@tcggym/engine-client";
import { useServices } from "../app/context.tsx";
import { Button } from "./Ui.tsx";

// The live snapshot stays in the store and keeps polling. A historical frame
// never becomes a legal input source, even if it once belonged to our turn.
export function useRewind(live: GameSnapshot | null) {
  const { client } = useServices();
  const [cursor, setCursor] = useState<{ revision: number; target: number } | null>(null);
  const [frame, setFrame] = useState<ReplayFrame>();
  const [error, setError] = useState(false);
  const [retry, setRetry] = useState(0);
  const online = live?.online;
  const enabled = live?.status !== "over" && online?.rewind && !!client.rewindRoom;
  const view = enabled ? online?.take_back : undefined;
  const pending = view?.pending;
  const browsing = !!view && cursor?.revision === view.revision;
  const target = pending?.target_revision ?? (browsing ? cursor.target : undefined);
  const id = live?.game_id;
  const viewer = live?.human_seat;
  const historical = target !== undefined && target !== online?.revision;
  const preview = historical && frame?.replay_id === id && frame?.step === target &&
    frame.observation.view.viewer === viewer ? frame : undefined;
  useEffect(() => {
    if (pending || !browsing) setCursor(null);
  }, [pending, browsing]);
  useEffect(() => {
    setError(false);
    if (!historical || target === undefined || id === undefined || viewer === undefined) return;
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
  }, [client, historical, id, target, viewer, retry, pending?.request]);
  const active = !!pending || browsing;
  const snapshot = preview && live ? { ...live, observation: preview.observation, moves: undefined } : live;
  return {
    snapshot, preview, active, enabled, view,
    open: () => { if (view) setCursor({ revision: view.revision, target: view.revision }); },
    close: () => setCursor(null),
    rail: active && view && live && target !== undefined && <RewindRail
      key={pending?.request ?? view.revision} id={live.game_id} view={view} target={target}
      frame={preview} failed={error} retry={() => setRetry(n => n + 1)}
      select={step => setCursor({ revision: view.revision, target: step })}
      close={() => setCursor(null)} />,
  };
}

export function RewindRail({ id, view, target, frame, failed, retry, select, close }: {
  id: number; view: RewindView; target: number; frame?: ReplayFrame; failed: boolean;
  retry(): void; select(step: number): void; close(): void;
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
  const board = frame?.observation.view;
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
    const escape = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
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
      close();
    } catch {
      setError(true);
      if (game.getState().snapshot?.game_id === id) await game.getState().pollRoom();
    } finally { setSending(false); }
  }
  const wait = !ready && (failed ? <>
    <p role="alert">Couldn’t load this position.</p><Button onClick={retry}>Retry preview</Button>
  </> : <p role="status">Loading preview…</p>);
  const label = count ? count + (count === 1 ? " move back" : " moves back") : "Live position";
  return <section className="prompt-box rewind-rail" aria-label="Rewind">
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
        <strong aria-live="polite">{label}</strong>
        <div className="rewind-slider">
          <button type="button" aria-label="Previous move" disabled={sending || !index} onClick={() => select(points[index-1]!)}>‹</button>
          <input type="range" aria-label="Game timeline" aria-valuetext={label} min={0} max={timeline.length}
            disabled={sending} value={index} onChange={e => select(points[Number(e.target.value)]!)} />
          <button type="button" aria-label="Next move" disabled={sending || !count} onClick={() => select(points[index+1]!)}>›</button>
        </div>
        {wait || (board ? <p>{board.active === board.viewer ? "Your turn" : "Opponent’s turn"} {board.turn} · {board.phase} phase</p>
          : <p>Move the slider back to preview an earlier position.</p>)}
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
