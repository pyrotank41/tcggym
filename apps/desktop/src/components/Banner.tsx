import { MatchTimer } from "./MatchTimer.tsx";
import type { PackInfo, PendingObs, View } from "@tcggym/engine-client";
import { useSettings } from "../app/context.tsx";

/**
 * The battle step now open, in words: the name of the response window the ruleset declares (declaration,
 * block, counter...), a note when it is a window nested in another, or "resolution" when an attack is
 * waiting to be carried out and no window is open any more. Null when there is no attack in progress.
 */
export function stepText(pack: PackInfo, pending: PendingObs[]): string | null {
  const win = [...pending].reverse().find((p) => p.kind === "window");
  if (win && win.kind === "window") {
    const name = pack.windows?.[win.window]?.name ?? `window ${win.window + 1}`;
    return (win.depth ?? 0) > 0 ? `Battle step: ${name} (an answer to a response)` : `Battle step: ${name}`;
  }
  return pending.some((p) => p.kind === "battle") ? "Battle step: resolution" : null;
}

/** Turn and phase banner, with the step of a battle in progress and the pass-the-phase button when the engine offers it. */
export function Banner({
  view,
  pack,
  status,
  onEndPhase,
  pending = [],
  ending = false,
}: {
  view: View;
  pack: PackInfo;
  status: string;
  onEndPhase?: (() => void) | null;
  pending?: PendingObs[];
  /** The last phase is over and the end-of-turn effects are resolving. */
  ending?: boolean;
}) {
  const mine = view.active === view.viewer;
  const who = mine ? "Your turn" : view.players.length === 2 ? "Opponent's turn" : `Seat ${view.active}'s turn`;
  const step = stepText(pack, pending) ?? (ending ? "End of turn: effects are resolving" : null);
  return (
    <header className="flex flex-wrap items-center gap-3 rounded-lg border border-line bg-surface px-3 py-2" aria-label="Turn and phase">
      <span className="text-lg font-semibold">Turn {view.turn}</span>
      <span className={`rounded-full px-2 py-0.5 text-sm font-medium ${mine ? "bg-accent-soft text-ink" : "bg-surface2 text-ink"}`}>{who}</span>
      <ol className="flex items-center gap-1 text-xs" aria-label="Phases">
        {pack.phases.map((p) => (
          <li key={p} aria-current={p === view.phase ? "step" : undefined} className={`rounded px-1.5 py-0.5 ${p === view.phase ? "bg-accent font-semibold text-accent-ink" : "text-muted"}`}>
            {p}
          </li>
        ))}
      </ol>
      {step && (
        <span role="status" title={step} aria-label={ending && !pending.some((p) => p.kind === "battle" || p.kind === "window") ? "Turn step" : "Battle step"} className="rounded-full border border-accent bg-accent-soft px-2 py-0.5 text-sm font-semibold">
          {step}
        </span>
      )}
      <span className="ml-auto text-sm text-muted" role="status" aria-live="polite">
        {status}
      </span>
      {onEndPhase && (
        <button type="button" onClick={onEndPhase} className="rounded-md bg-accent px-3 py-1.5 text-sm font-semibold text-accent-ink hover:opacity-90">
          End {view.phase} phase
        </button>
      )}
    </header>
  );
}

export function TurnGuidance({ view, pack, pending = [], ending = false, canAct = false }: {
  view: View; pack: PackInfo; pending?: PendingObs[]; ending?: boolean; canAct?: boolean;
}) {
  const panel = pack.game === "onepiece";
  const step = stepText(pack, pending) ?? (ending ? "End of turn: effects are resolving" : null);
  const actions = panel && canAct && !view.prompt && !step ? [
    view.legal_choices.some(choice => choice.type === "play") && "Play a card",
    view.legal_choices.some(choice => choice.type === "attach") && "Attach DON!!",
    view.legal_choices.some(choice => choice.type === "attack") && "Attack",
  ].filter(Boolean) : [];
  return <>
    {actions.length > 0 && <p className="turn-actions">{actions.join(" · ")}</p>}
      {step && (
        <span role="status" title={step} aria-label={ending && !pending.some((p) => p.kind === "battle" || p.kind === "window") ? "Turn step" : "Battle step"} className="rounded-full border border-accent bg-accent-soft px-2 text-xs font-semibold">
          {step}
        </span>
      )}
  </>;
}

export function TurnLine({ view, pack, status, replay = false, over = false, pending = [], ending = false, canAct = false }: { view: View; pack: PackInfo; status: string; pending?: PendingObs[]; ending?: boolean; canAct?: boolean; replay?: boolean; over?: boolean }) {
  const showPhase = useSettings((s) => s.showPhaseInTurn);
  const timed = !replay && pack.life_tiebreaks && view.players.length === 2;
  if (over) return <header className="turn-panel" aria-label="Match result">
    <div data-turn-text=""><strong>Final result</strong>{!timed && <span>Turn {view.turn}</span>}</div>
    {timed && <MatchTimer turn={view.turn} />}
    {replay && <span role="status" className="text-xs text-muted">{status}</span>}
  </header>;
  const mine = view.active === view.viewer;
  const who = replay ? `Player ${view.active + 1}’s turn` : mine ? "Your turn" : view.players.length === 2 ? "Opponent's turn" : `Seat ${view.active}'s turn`;
  const text = ["Turn " + view.turn, who, ...(showPhase ? [`${view.phase} phase`] : [])].join(" · ");
  const panel = pack.game === "onepiece";
  return (
    <header className={panel ? "turn-panel" : "turn-line"} aria-label="Turn and phase">
      {panel ? <>
        <div data-turn-text="" title={text}><strong>{who}</strong>{!timed && <span>Turn {view.turn}</span>}</div>
        {timed && <MatchTimer turn={view.turn} />}
        {showPhase && <ol aria-label="Phases">{pack.phases.map(phase => (
          <li key={phase} aria-current={phase === view.phase ? "step" : undefined}>{phase}</li>
        ))}</ol>}
      </> : <span className="font-semibold" data-turn-text="" title={text}>{text}</span>}
      {!panel && timed && <MatchTimer turn={view.turn} />}
      <TurnGuidance view={view} pack={pack} pending={pending} ending={ending} canAct={canAct} />
      {status && status !== "Your move" && (
        <span className="text-xs text-muted" role="status" aria-live="polite">
          {status}
        </span>
      )}
    </header>
  );
}
