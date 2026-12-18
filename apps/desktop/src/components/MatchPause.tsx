import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useGame, useServices } from "../app/context.tsx";
import { clockText } from "../lib/matchTimer.ts";
import { Button, ErrorNote } from "./Ui.tsx";

function PauseIcon() {
  return <svg aria-hidden="true" width="20" height="20" viewBox="0 0 20 20" fill="currentColor">
    <rect x="4" y="3" width="4" height="14" rx="1.4"/><rect x="12" y="3" width="4" height="14" rx="1.4"/>
  </svg>;
}

export function MatchPause({ leave }: { leave: () => Promise<void> }) {
  const { game } = useServices();
  const { paused, review, recovering } = useGame(s => s);
  useEffect(() => {
    function press(event: KeyboardEvent) {
      const t = event.target;
      if (event.defaultPrevented || event.repeat || !["p", "P"].includes(event.key) ||
          event.ctrlKey || event.metaKey || event.altKey || (t instanceof HTMLElement &&
          (t.isContentEditable || t.closest("input, select, textarea")))) return;
      if (game.getState().paused) return;
      event.preventDefault();
      game.getState().pause();
    }
    window.addEventListener("keydown", press);
    return () => window.removeEventListener("keydown", press);
  }, [game]);
  return <>
    {review ? <div className="review-heading"><PauseIcon /> Match paused</div> :
    <button type="button" aria-label="Pause match" aria-keyshortcuts="P" title="Pause match (P)"
      className="match-pause" onClick={() => game.getState().pause()}><PauseIcon /></button>}
    {paused && (!review || recovering) && createPortal(<PausedMatch leave={leave} />, document.body)}
  </>;
}

function PausedMatch({ leave }: { leave: () => Promise<void> }) {
  const { game } = useServices();
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const [saving, setSaving] = useState(false);
  const { snapshot, busy, recovering, recovered, allowUndo, historyLength, clock, error } = useGame(s => s);
  const locked = busy || saving;
  // A response already on its way can open a Life or search dialog. Keep
  // Pause on top and leave the unanswered prompt intact underneath.
  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    heading.current?.focus();
    return () => node.close();
  }, [snapshot]);
  const cancel = () => {
    if (locked || recovering) return;
    game.getState().continuePlay();
  };
  const save = async () => {
    setSaving(true);
    if (await game.getState().save()) await leave();
    else setSaving(false);
  };
  return <dialog ref={dialog} className="pause-dialog" aria-labelledby="pause-title"
      onCancel={e => { e.preventDefault(); cancel(); }}>
    <div className="pause-line"><span><PauseIcon /> Turn {snapshot?.observation.view.turn}</span>
      {clock && <span>{clockText(clock.elapsed)} elapsed</span>}</div>
    <h2 ref={heading} tabIndex={-1} id="pause-title">{recovering ? "Restoring position" :
      recovered ? "Match recovered" : "Match paused"}</h2>
    <p>{recovering ? "The position could not be verified. Retry here or return to the hub to open the last save." :
      recovered ? "You’re back at the last saved position. Resume when you’re ready." + (allowUndo ? " Undo history starts here." : "") :
      busy ? "The clocks are stopped. Finishing the current action…" :
      "Both clocks are stopped. For a longer break, save and come back from the game hub."}</p>
    <ErrorNote message={error} />
    <div className="pause-actions" key={recovering ? "retry" : "pause"}>
      {recovering ? <>
        <Button disabled={locked} kind="primary" onClick={() => void game.getState().undoAction()}>{busy ? "Restoring…" : "Retry"}</Button>
        <Button disabled={locked} onClick={leave}>Back to game hub</Button>
      </> : <>
        <Button kind="primary" disabled={locked} onClick={cancel}>Resume match</Button>
        {allowUndo && <Button disabled={locked || !historyLength} onClick={() => game.getState().seek(historyLength - 1)}>
          Review actions</Button>}
        <Button disabled={locked} onClick={save}>{saving ? "Saving…" : "Save and leave"}</Button>
      </>}
    </div>
    {allowUndo && !recovering && <small>Saving keeps this position. Action history ends when you leave.</small>}
  </dialog>;
}

export function ActionHistory() {
  const { game } = useServices();
  const { review, historyLength: end, busy, recovering, log, snapshot } = useGame(s => s);
  const index = review?.index ?? end;
  const locked = recovering || (busy && (!!review || snapshot?.status !== "waiting-for-opponent"));
  const latest = index === end;
  const seek = (n: number) => game.getState().seek(n);
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (!e.defaultPrevented && e.key === "Escape" && game.getState().review && !document.querySelector("dialog[open]")) {
        game.getState().returnLive();
        return;
      }
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || document.querySelector("dialog[open]") ||
        (e.target instanceof HTMLElement && (e.target.isContentEditable || e.target.closest("textarea,select,input")))) return;
      const state = game.getState();
      const pos = state.review?.index ?? state.historyLength;
      if (e.key === "ArrowLeft" && pos > 0) state.seek(pos - 1);
      else if (e.key === "ArrowRight" && state.review) state.seek(pos + 1);
      else return;
      e.preventDefault();
    }
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [game]);

  const step = (back: boolean) => <button type="button" title={back ? "Previous action (←)" : "Next action (→)"}
      aria-keyshortcuts={back ? "ArrowLeft" : "ArrowRight"} disabled={locked || (back ? !index : latest)}
      onClick={() => seek(index + (back ? -1 : 1))}>
    <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor"
      strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <path d={back ? "M13 8H3m4-4L3 8l4 4" : "M3 8h10m-4-4 4 4-4 4"}/>
    </svg>{back ? "Back" : "Forward"}
  </button>;
  return <section className="action-history" aria-label="Action history">
    <div className="action-steps">{step(true)}{step(false)}</div>
    {review && <div className="history-detail">
      <div className="history-label" role="status">
        <strong>{latest ? "Latest" : "Review"}</strong>
        <span>{index} / {end}</span>
      </div>
      <input type="range" min={0} max={end} value={index} disabled={locked} aria-label="Action position"
        onChange={e => seek(e.currentTarget.valueAsNumber)} />
      {!latest && <p><span>Next action</span>{log[review.logLength]?.text ?? "Your next choice"}</p>}
      <Button kind="primary" disabled={locked} onClick={() => latest ? game.getState().returnLive() : void game.getState().undoAction()}>
        {busy ? "Please wait…" : latest ? "Resume match" : "Resume from here"}
      </Button>
      {!latest && <>
        <Button disabled={locked} onClick={() => game.getState().returnLive()}>Return to live</Button>
        <small>Resuming here replaces later moves.</small>
      </>}
    </div>}
  </section>;
}
