import { EXTRA_MS } from "../lib/round.ts";
import { useEffect, useMemo, useReducer } from "react";
import { useGame, useServices, useSettings } from "../app/context.tsx";
import { clockAt, clockText, defaultTimer, roomMinutes, urgency, roundSettings, type RoundSetup } from "../lib/matchTimer.ts";

// The referee pauses a silent player after 5 s, so never count further alone.
const LOCAL_MS = 5000;
const names = { off: "Off", practice: "Practice", tournament: "Tournament", chess: "Chess clock" };
const presets = { off: "Off", store: "Store", championship: "Championship", custom: "Custom" } as const;

export function TimerSettingsPanel({ program, setup, onChange }: {
  program: boolean; setup: RoundSetup; onChange: (next: RoundSetup) => void;
}) {
  const allowUndo = useSettings(s => s.allowUndo);
  const { settings } = useServices();
  const { preset, minutes } = setup;
  const active = roundSettings(setup);
  return <div className="setup-options">
    <div className="timer-settings">
      <span className="option-title">Match timer <small>{preset === "off" ? "Untimed" :
        active ? active.roundMinutes + " min + 5 min extra" : "Shared round"}</small></span>
      <div role="group" aria-label="Timer mode" className="timer-options">
        {(Object.keys(presets) as RoundSetup["preset"][]).map(value =>
          <button key={value} type="button" aria-pressed={preset === value}
            onClick={() => onChange({ ...setup, preset: value })}>{presets[value]}</button>
        )}
      </div>
      {preset === "custom" && <label className="timer-limit">
        Minutes per round
        <input type="number" min="1" max="180" step="1" required value={minutes}
          aria-invalid={!active} onChange={e => onChange({ ...setup, minutes: e.currentTarget.value })} />
      </label>}
      {!active ? <small role="alert" className="text-bad">Enter 1 to 180 whole minutes.</small> :
        preset !== "off" && <small className="text-muted">
          {preset === "championship" && "Swiss qualifying · "}One round clock tracks both players’ time.
          Finish Turn 0, then up to 3 more turns within 5:00.
        </small>}
    </div>
    {program && <div className="review-option">
      <label><input type="checkbox" role="switch" checked={allowUndo}
        onChange={e => settings.getState().set({ allowUndo: e.target.checked })} />
        Allow undo</label>
      <p>{allowUndo ? "Use Back and Forward to review your choices, then resume from any one." : "Step through your decisions and try another move."}</p>
    </div>}
  </div>;
}

function Reading({ ms, countdown, label }: { ms: number; countdown: boolean; label: string }) {
  const text = clockText(ms, countdown);
  return <span role="timer" aria-label={label} title={label} data-urgency={countdown ? urgency(ms) : undefined}>{text}</span>;
}

export function MatchTimer({ turn }: { turn: number }) {
  const clock = useGame(s => s.review?.clock ?? s.clock);
  const online = useGame(s => s.snapshot?.online);
  const remote = online?.clock;
  const due = useGame(s => s.snapshot?.observation.view.decision_maker);
  const human = useGame(s => s.snapshot?.human_seat ?? 0);
  const friend = useGame(s => s.snapshot?.hub?.mode === "friend");
  const over = useGame(s => s.snapshot?.status === "over");
  const [, refresh] = useReducer((n: number) => n + 1, 0);

  // Only this small readout wakes at second boundaries. Re-read timestamps
  // after a late callback or navigation instead of counting timer callbacks.
  useEffect(() => {
    if (!clock || clock.settings.mode === "off" || clock.since === null) return;
    let timeout: number;
    const schedule = () => {
      const { elapsed, spent } = clockAt(clock, performance.now());
      const seat = clock.seat;
      const next = seat === 0 || seat === 1 ? Math.min(1000 - elapsed % 1000, 1000 - spent[seat] % 1000) : 1000 - elapsed % 1000;
      timeout = window.setTimeout(() => { refresh(); schedule(); }, Math.ceil(next) + 1);
    };
    schedule();
    return () => window.clearTimeout(timeout);
  }, [clock]);

  const minutes = roomMinutes(remote?.timer);
  // Network clocks are checkpoints. Between polls the running seat's time is
  // counted here for display only, up to the next round boundary and the
  // referee's contact window. Only the referee pauses, starts overtime or
  // decides a result, and every new checkpoint replaces this estimate.
  const arrived = useMemo(() => remote ? performance.now() : 0, [remote]);
  const running = remote && minutes && !remote.paused && !over && (due === 0 || due === 1) ? due : null;
  useEffect(() => {
    if (running === null) return;
    const id = window.setInterval(refresh, 250);
    return () => window.clearInterval(id);
  }, [remote, running]);
  const reading = remote && minutes ? (() => {
    const boundary = minutes * 60000 + (remote.overtime_turn != null ? EXTRA_MS : 0);
    const drift = running === null ? 0 : Math.min(Math.max(0, performance.now() - arrived), LOCAL_MS,
      Math.max(0, boundary - 1 - remote.elapsed_ms));
    return {
      elapsed: remote.elapsed_ms + drift, spent: remote.spent_ms.map((ms, i) => i === running ? ms + drift : ms),
      seat: remote.paused ? null : due, settings: { ...defaultTimer, mode: "tournament" as const, roundMinutes: minutes },
    };
  })() : clock ? clockAt(clock, performance.now()) : null;
  if (!reading || reading.settings.mode === "off") return <span>Turn {turn}</span>;
  const { elapsed, spent, settings } = reading;
  const round = settings.mode === "tournament" && !over;
  const chess = settings.mode === "chess" && !over;
  const regular = settings.roundMinutes * 60000 - elapsed;
  const zero = remote?.overtime_turn ?? clock?.round?.zero;
  const extra = round && regular <= 0 && zero != null;
  const remaining = regular + (extra ? EXTRA_MS : 0);
  const turnIndex = Math.min(3, Math.max(0, turn - (zero ?? turn)));
  const limit = settings.playerMinutes * 60000;
  const first = !friend && human === 1 ? 1 : 0;
  const order = first === 1 ? [1, 0] as const : [0, 1] as const;
  const label = (seat: number) => friend ? "P" + (seat + 1) : seat === human ? "You" : "Opponent";
  const overtime = chess && settings.playerMinutes === defaultTimer.playerMinutes ?
    order.filter(i => spent[i] >= 15 * 60000 && spent[i] < limit) : [];
  const expired = order.filter(i => spent[i] >= limit);
  const notice = round && !extra && remaining <= 0 ? "Time is up" : chess && expired.length ? expired.map(label).join(" & ") + " · Time is up" : null;

  return <div className="match-timer" role="group" aria-label={names[settings.mode] + " timer"}>
    <div className="clock-line">
      <span>Turn {turn}</span>
      <span className="clock-main">
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
          <circle cx="8" cy="8" r="6.4" /><path d="M8 4v4l3 1.5" />
        </svg>
        <Reading ms={round ? remaining : elapsed} countdown={round} label={extra ? "Overtime left" : round ? "Round time left" : "Match elapsed"} />
      </span>
    </div>
    {remote?.paused && !over && <div role="status" className="extra-turn">Paused · Reconnecting</div>}
    {extra && <div role="status" className="extra-turn">
      {remaining <= 0 ? "Finish the current resolution" : "Overtime · Turn " + turnIndex + " of 3"}
    </div>}
    <div className="seat-clocks">
      {order.map(i => <div key={i} data-running={reading.seat === i || undefined}>
        <span>{label(i)}</span>
        <Reading ms={chess ? limit - spent[i] : spent[i]} countdown={chess}
          label={label(i) + (chess ? " · Time left" : i !== human && !friend && !online ? " · Response time" : " · Decision time")} />
      </div>)}
    </div>
    {overtime.length > 0 && <div role="status" data-urgency="warning" className="text-center font-semibold">{overtime.map(label).join(" & ")} · Overtime</div>}
    {notice && <div role="status" className="clock-expired">{notice}</div>}
  </div>;
}
