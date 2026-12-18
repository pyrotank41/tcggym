import type { OnlineHistoryEntry } from "@tcggym/engine-client";
import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useLibrary, useReplay, useServices } from "../app/context.tsx";
import { useSelectedPack } from "./GameHub.tsx";
import { listingParts } from "../lib/listing.ts";
import { Button, Card, ErrorNote, Page } from "../components/Ui.tsx";

export function ReplaysScreen({ perGame = false }: { perGame?: boolean }) {
  const pack = useSelectedPack();
  const { library, replay, platform } = useServices();
  const allReplays = useLibrary((s) => s.replays);
  const packs = useLibrary((s) => s.privatePacks);
  const replays = perGame ? allReplays.filter((r) => r.pack_id === pack?.pack_id || (pack?.game === "onepiece" && packs.some((p) => p.name === r.pack_id && p.game === pack.game))) : allReplays;
  const error = useReplay((s) => s.error);
  const nav = useNavigate();
  useEffect(() => {
    void library.getState().refresh();
  }, [library]);
  const watch = async (src: Parameters<ReturnType<typeof replay.getState>["open"]>[0]) => {
    if (await replay.getState().open(src)) void nav({ to: "/replay" });
  };
  return (
    <Page
      title="Replays"
      actions={
        <>
          <Button
            disabled={!platform.native}
            title={platform.native ? "" : "Needs the desktop app"}
            onClick={async () => {
              const p = await platform.pickReplayFile();
              if (p) await watch({ kind: "path", path: p });
            }}
          >
            Open a replay file
          </Button>
          <Button onClick={() => nav({ to: perGame ? "/hub" : "/" })}>{perGame ? "Back to hub" : "All games"}</Button>
        </>
      }
    >
      <ErrorNote message={error} />
      {(import.meta.env.VITE_TCGGYM_ONLINE === "1" || import.meta.env.DEV) && platform.native && <OnlineHistory />}
      <Card>
        {replays.length === 0 ? (
          <div className="replay-empty">
            <h2>Your match history</h2>
            <p className="text-muted">Finish a match to watch it here, one move at a time.</p>
            <Button kind="primary" onClick={() => nav({ to: pack ? "/hub" : "/" })}>{pack ? "Set up match" : "Choose a game"}</Button>
          </div>
        ) : (
          <ul className="match-library">
            {replays.map((r) => (
              <li key={r.id} className="flex flex-wrap items-center gap-3 text-sm">
                <span className="min-w-0 flex-1 wrap-anywhere">
                  <strong>{listingParts(r).slice(0, 2).join(" · ") || "Replay"}</strong>
                  <small>{listingParts(r).slice(2).join(" · ")}</small>
                </span>
                <Button onClick={() => watch({ kind: "saved", id: r.id })}>Watch</Button>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </Page>
  );
}

// Opening a file stays local even on a signed-out or disconnected desktop.
function OnlineHistory() {
  const { client, platform } = useServices();
  const [rows, setRows] = useState<OnlineHistoryEntry[] | null>(null);
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  if (!client.onlineHistory || !client.downloadReplay) return null;
  async function load(before?: string) {
    setBusy(true);
    setError(null);
    try {
      const page = await client.onlineHistory!(before);
      setRows(previous => before ? [...(previous ?? []), ...page] : page);
      setMore(page.length === 50);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally { setBusy(false); }
  }
  async function download(row: OnlineHistoryEntry) {
    setBusy(true);
    setSaved(null);
    setError(null);
    try {
      const dest = await platform.pickReplaySavePath(`online-${row.finished_at.slice(0, 10)}.replay.json`);
      if (!dest) return;
      await client.downloadReplay!(row.code, dest);
      setSaved(dest);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally { setBusy(false); }
  }
  return <Card title="Online history">
    <div className="flex flex-wrap items-center gap-3">
      <Button disabled={busy} onClick={() => void load()}>{rows ? "Refresh online history" : "Show online games"}</Button>
      <span className="text-sm text-muted">Sign in to download replays for 30 days after each game.</span>
    </div>
    <ErrorNote message={error} />
    {busy && <p role="status">Loading…</p>}
    {saved && <p role="status">Replay saved to {saved}</p>}
    {rows?.length === 0 && <p>No finished online games yet.</p>}
    {rows && <ul className="match-library">
      {rows.map(row => {
        const reason = typeof row.result.reason === "string" ? row.result.reason : row.result.reason.kind;
        const result = row.result.winner === null ? "Draw" : row.result.winner === row.seat ? "Win" : "Loss";
        return <li key={row.code} className="flex flex-wrap items-center gap-3 text-sm">
          <span className="min-w-0 flex-1">
            <strong>{result} · {row.has_program_seat ? "Program" : "Player"}{row.pack && <> · {row.pack === "onepiece-ruleset" ? "One Piece" : row.pack}</>}</strong>
            <small>{new Date(row.finished_at).toLocaleString()} · {reason.replaceAll("-", " ")}</small>
          </span>
          {row.replay_available
            ? <Button disabled={busy} onClick={() => void download(row)}>Download replay</Button>
            : <span className="text-muted">Replay expired</span>}
        </li>;
      })}
    </ul>}
    {more && <Button disabled={busy} onClick={() => void load(rows?.at(-1)?.code)}>Older games</Button>}
  </Card>;
}
