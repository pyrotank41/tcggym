import { usesSharedPlaymat } from "../lib/shared-playmat.ts";
import { clockText } from "../lib/matchTimer.ts";
import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "@tanstack/react-router";
import { useReplay, useServices } from "../app/context.tsx";
import { FinalCards } from "../components/FinalCards.tsx";
import { LogPanel } from "../components/LogPanel.tsx";
import { Banner, TurnLine } from "../components/Banner.tsx";
import { PreviewContext, PreviewPanel, currentPreview, usePreviewState } from "../components/Preview.tsx";
import { Table } from "../components/Table.tsx";
import { GinTable } from "../components/gin/GinTable.tsx";
import { atHandEnd, isGinPack } from "../components/gin/ginView.ts";
import { Button, ErrorNote } from "../components/Ui.tsx";

export function ReplayViewer() {
  const seat = useReplay((s) => s.seat);
  const { replay, room } = useServices();
  const nav = useNavigate();
  const statsReturn = useLocation({ select: l => l.state.statsReturn });
  const info = useReplay((s) => s.info);
  const frame = useReplay((s) => s.frame);
  const pack = useReplay((s) => s.pack);
  const error = useReplay((s) => s.error);
  const revealed = useReplay(s => s.revealed);
  const [review, setReview] = useState(false);
  const [playing, setPlaying] = useState(false);
  // Auto-play stops at the end of each Gin hand so its summary can be read; Play again carries on from there.
  const [heldAt, setHeldAt] = useState<number | null>(null);
  const step = frame?.step ?? 0;
  const handEnd = !!pack && isGinPack(pack) && !!frame && atHandEnd(frame.observation.view);
  const elapsed = useReplay(s => s.steps.length ? (step === 0 ? 0 : s.steps[step - 1]) : undefined);

  useEffect(() => {
    if (!playing || !info) return;
    if (step >= info.total_steps) {
      setPlaying(false);
      return;
    }
    if (handEnd && heldAt !== step) {
      setHeldAt(step);
      setPlaying(false);
      return;
    }
    const t = setTimeout(() => void replay.getState().goto(step + 1), 500);
    return () => clearTimeout(t);
  }, [playing, step, info, replay, handEnd, heldAt]);

  if (!info || !frame || !pack) {
    return (
      <main className="mx-auto max-w-xl p-6">
        <ErrorNote message={error} />
        <p className="my-3">No replay is open.</p>
        <Button kind="primary" onClick={() => nav({ to: "/hub", search: { tab: "replays" } })}>
          Replays
        </Button>
      </main>
    );
  }
  const go = (n: number) => { setReview(false); setPlaying(false); void replay.getState().goto(n); };
  const o = info.outcome;
  const canRevealTimeline = !!o && info.players === 2 && !info.sessionOnly &&
    (info.onlineSeat === undefined || !!info.fullRoom);
  const canReveal = canRevealTimeline || (!!o && info.players === 2 &&
    step === info.total_steps && !!frame.final_zones);
  const finalPiles = revealed ? frame.final_zones : undefined;
  const legacyReveal = frame.final_zones ? undefined : frame.post_game_reveal;
  const gin = isGinPack(pack);
  const mat = !!pack.layout || gin;
  const status = `Replay: move ${step} of ${info.total_steps}`;
  return (
    <div className={mat ? "flex h-full min-h-0 w-full flex-col gap-2 overflow-hidden p-2" : "mx-auto flex w-full max-w-[1400px] flex-col gap-3 p-3"}>
      {!mat && <Banner view={frame.observation.view} pack={pack} status={status} pending={frame.observation.pending} />}
      <ErrorNote message={error} />
      {info.notice && <p role="status" className="text-sm">{info.notice}</p>}
      <section aria-label="Replay controls" className="flex flex-wrap items-center gap-2 rounded-lg border border-line bg-surface px-3 py-2">
        <Button onClick={() => go(0)} disabled={step === 0} aria-label="Go to the start">
          Start
        </Button>
        <Button onClick={() => go(step - 1)} disabled={step === 0} aria-label="Previous move">
          Back
        </Button>
        <Button kind="primary" onClick={() => { setReview(false); setHeldAt(step); setPlaying((p) => !p); }} disabled={step >= info.total_steps}>
          {playing ? "Pause" : "Play"}
        </Button>
        <Button onClick={() => go(step + 1)} disabled={step >= info.total_steps} aria-label="Next move">
          Next
        </Button>
        <Button onClick={() => go(info.total_steps)} disabled={step >= info.total_steps} aria-label="Go to the end">
          End
        </Button>
        {canReveal && <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={revealed} onChange={e => {
            setPlaying(false);
            void replay.getState().setRevealed(e.target.checked);
          }} />
          Reveal both sides
        </label>}
        {step === info.total_steps && (finalPiles || legacyReveal) &&
          <FinalCards piles={finalPiles} reveal={legacyReveal}
            viewer={seat} pack={pack} openOnMount={review} />}
        {canRevealTimeline && step !== info.total_steps &&
          <Button onClick={async () => {
            setPlaying(false);
            setReview(true);
            await replay.getState().goto(info.total_steps);
            if (replay.getState().info === info) await replay.getState().setRevealed(true);
          }}>Review final cards</Button>}
        <input type="range" min={0} max={info.total_steps} value={step} onChange={(e) => go(Number(e.target.value))} aria-label="Move number" className="min-w-40 flex-1" />
        {elapsed !== undefined && <time className="text-sm tabular-nums" title="Time into the original match"
          dateTime={"PT" + elapsed / 1000 + "S"}>{clockText(elapsed)}</time>}
        {!info.sessionOnly && info.onlineSeat === undefined && <label className="flex items-center gap-2 text-sm">
          Seen from
          <select className="rounded-md border border-line bg-surface px-2 py-1" value={seat} onChange={(e) => { setReview(false); setPlaying(false); void replay.getState().setSeat(Number(e.target.value)); }}>
            {Array.from({ length: info.players }, (_, i) => (
              <option key={i} value={i}>
                Player {i + 1}
              </option>
            ))}
          </select>
        </label>}
        <Button
          onClick={async () => {
            await replay.getState().close();
            if (statsReturn) void nav({ to: "/hub", search: { tab: "stats" }, state: { statsReturn } });
            else if (room.getState().lobby?.between) void nav({ to: "/room" });
            else if (info.sessionOnly || info.fromMatch) void nav({ to: "/game" });
            else void nav({ to: "/hub", search: { tab: "replays" } });
          }}
        >
          {statsReturn ? "Back to Stats" : "Close"}
        </Button>
      </section>
      {o && (
        <p className="text-sm text-muted">
          <strong className="replay-label">Replay</strong>
          {o.winner === null ? "Draw" : `Player ${o.winner + 1} wins`} · {o.reason.kind === "conceded" && info.players === 2 && o.winner !== null
            ? `Player ${2 - o.winner} conceded` : o.reason.kind === "score" ? "target score reached" : o.reason.kind.replace("-", " ")}
          {info.downloaded && <> · {new Date(info.downloaded.finished_at).toLocaleDateString()} · Game version {info.downloaded.manifest.pack_version ?? info.downloaded.manifest.rules_version}
            {info.downloaded.manifest.format && <> · {info.downloaded.manifest.format}</>} · Clock {info.downloaded.timer.preset}
            {info.downloaded.timer.preset === "custom" && <> ({info.downloaded.timer.minutes} min)</>}</>}
          {o.seed && <span className="replay-seed">Deal {o.seed}</span>}
        </p>
      )}
      <ReplayBoard key={`${seat}-${revealed}`} />
    </div>
  );
}

// Reset inspection state on a change of seat without moving focus away from the controls.
function ReplayBoard() {
  const seat = useReplay((s) => s.seat);
  const info = useReplay((s) => s.info);
  const frame = useReplay((s) => s.frame);
  const pack = useReplay((s) => s.pack);
  const revealed = useReplay(s => s.revealed);
  const other = useReplay(s => s.otherFrame);
  const [heldPreview, setPreviewed] = usePreviewState();
  const previewed = currentPreview(heldPreview, frame?.observation.view);
  if (!info || !frame || !pack) return null;
  const chat = { messages: frame.messages, chatSeat: info.onlineSeat,
    roomId: info.onlineSeat !== undefined && !info.downloaded ? info.replay_id : undefined, over: true };
  const finalZones = info.outcome && frame.step === info.total_steps && revealed
    ? frame.final_zones : undefined;
  const opponentHand = revealed && other?.step === frame.step
    ? other.observation.view.players.find(p => p.seat === 1 - seat)?.zones
      .find(z => z.name === pack.roles.hand)?.cards?.map(card => card.id)
    : undefined;
  const shared = usesSharedPlaymat(pack, info.players);
  const status = `Replay: move ${frame.step} of ${info.total_steps}`;
  if (isGinPack(pack)) {
    return (
      <div className="min-h-0 flex-1">
        <GinTable view={frame.observation.view} mode="replay" scope={`replay-${info.replay_id}`} status={status}
          outcome={frame.step === info.total_steps ? info.outcome : null} rulesMarkdown={pack.rules_markdown ?? ""}
          side={<LogPanel log={frame.log} {...chat} viewer={seat} pack={pack} collapsible />} />
      </div>
    );
  }
  return (
    <PreviewContext.Provider value={setPreviewed}>
      {pack.layout ? (
        <div className="min-h-0 flex-1">
          <Table
            view={frame.observation.view}
            pack={pack}
            mode="replay" finalZones={finalZones} replayOpponentHand={opponentHand}
            sharedPlaymat={shared} hoveredCard={previewed}
            pending={frame.observation.pending}
            format={info.downloaded?.manifest.format ?? undefined}
            turn={<TurnLine replay over={!!info.outcome && frame.step === info.total_steps} view={frame.observation.view} pack={pack} status={status} pending={frame.observation.pending} />}
            slots={{ log: <LogPanel key="log" log={frame.log} {...chat} viewer={seat} pack={pack} collapsible={!shared} resizable={shared} />, preview: !shared && <PreviewPanel key="preview" card={previewed} pack={pack} stacked /> }}
          />
        </div>
      ) : (
        <div className="grid gap-3 lg:grid-cols-[minmax(0,1fr)_320px]">
          <Table view={frame.observation.view} pack={pack} mode="replay" finalZones={finalZones} replayOpponentHand={opponentHand} pending={frame.observation.pending} format={info.downloaded?.manifest.format ?? undefined} />
          <div className="flex h-96 flex-col">
            <LogPanel log={frame.log} {...chat} viewer={seat} />
          </div>
        </div>
      )}
    </PreviewContext.Provider>
  );
}
