import type { OnlineHistoryEntry } from "@tcggym/engine-client";
import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useAccount, useLibrary, usePackVisible, useReplay, useServices } from "../app/context.tsx";
import { includedGames } from "../lib/games.ts";
import { isPrivatePack, privatePackId } from "../stores/library.ts";
import { useSelectedPack } from "./GameHub.tsx";
import { listingDate, listingParts } from "../lib/listing.ts";
import { Button, Card, ErrorNote, Page } from "../components/Ui.tsx";

export function ReplaysScreen() {
  const pack = useSelectedPack();
  const viewer = useAccount(s => s.status?.public_id);
  const { library, replay, platform, profile } = useServices();
  const allReplays = useLibrary((s) => s.replays);
  const packs = useLibrary((s) => s.privatePacks);
  const [query, setQuery] = useState("");
  const packVisible = usePackVisible();
  const matchesGame = (id: string) => packVisible(id) && !!pack && (id === pack.pack_id ||
    includedGames.some(g => g.id === id && g.game === pack.game) ||
    (isPrivatePack(packs, id) && packs.some(p => privatePackId(p) === id && p.game === pack.game)));
  const replays = allReplays.filter((r) => matchesGame(r.pack_id)).map((r) => ({
    id: r.id,
    date: listingDate(r.modified) ?? "—",
    opponent: r.label?.players.filter((p) => p !== "You").join(" vs ") ||
      (!r.label && listingParts({ ...r, modified: null })[0]) || "—",
    result: r.label?.detail || "—",
    length: r.steps.toLocaleString() + (r.steps === 1 ? " step" : " steps"),
  }));
  const filter = query.trim().toLowerCase();
  const visible = replays.filter(({ date, opponent, result }) =>
    [date, opponent, result].some((value) => value.toLowerCase().includes(filter)));
  const error = useReplay((s) => s.error);
  const nav = useNavigate();
  useEffect(() => {
    const state = library.getState();
    // A legacy replay link can be the first page opened on a new installation.
    if (!state.pack && !state.loading && !profile.getState().lastGame) void state.loadIncluded();
    if (pack) void state.refresh();
  }, [library, profile, pack]);
  const watch = async (src: Parameters<ReturnType<typeof replay.getState>["open"]>[0]) => {
    if (await replay.getState().open(src)) void nav({ to: "/replay" });
  };
  return (
    <Page
      title="Replays"
      actions={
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
      }
    >
      <ErrorNote message={error} />
      <Card title={replays.length ? "On this computer" : undefined}>
        {replays.length === 0 ? (
          <div className="replay-empty">
            <h2>Your match history</h2>
            <p className="text-muted">Finish a match in this game to see its replay here, or open a replay file.</p>
            <Button kind="primary" onClick={() => nav({ to: pack ? "/hub" : "/" })}>{pack ? "Set up match" : "Choose a game"}</Button>
          </div>
        ) : (
          <div className="replay-list">
            {(replays.length > 1 || query) && <input type="search" className="hub-field"
              aria-label="Filter replays" placeholder="Filter by opponent, date or result"
              value={query} onChange={(e) => setQuery(e.target.value)} />}
            <table aria-label="Saved replays">
              <thead><tr>
                <th>Date</th><th>Opponent</th><th>Result</th><th>Length</th><th aria-label="Action" />
              </tr></thead>
              <tbody>{visible.map((r) => (
                <tr key={r.id}>
                  <td>{r.date}</td><td>{r.opponent}</td><td>{r.result}</td><td>{r.length}</td>
                  <td><Button onClick={() => watch({ kind: "saved", id: r.id })}>Watch</Button></td>
                </tr>
              ))}</tbody>
            </table>
            {!visible.length && <p role="status" className="text-muted">No replays match this filter.</p>}
          </div>
        )}
      </Card>
      {(import.meta.env.VITE_TCGGYM_ONLINE === "1" || import.meta.env.DEV) && platform.native && <OnlineHistory key={viewer} matchesGame={matchesGame} />}
    </Page>
  );
}

// Opening a file stays local even on a signed-out or disconnected desktop.
function OnlineHistory({ matchesGame }: { matchesGame: (id: string) => boolean }) {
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
      if (row.beta === undefined) await client.downloadReplay!(row.code, dest);
      else await client.downloadReplay!(row.code, dest, row.beta);
      setSaved(dest);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally { setBusy(false); }
  }
  const games = rows?.filter((row) => !row.pack || matchesGame(row.pack));
  return <Card title="Online history">
    <div className="flex flex-wrap items-center gap-3">
      <Button disabled={busy} onClick={() => void load()}>{rows ? "Refresh online history" : "Show online games"}</Button>
      <span className="text-sm text-muted">Sign in to download replays for 30 days after each game.</span>
    </div>
    <ErrorNote message={error} />
    {busy && <p role="status">Loading…</p>}
    {saved && <p role="status">Replay saved to {saved}</p>}
    {games?.length === 0 && <p>No finished online games yet.</p>}
    {games && <ul className="match-library">
      {games.map(row => {
        const reason = typeof row.result.reason === "string" ? row.result.reason : row.result.reason.kind;
        const result = row.result.winner === null ? (row.result.comparison === "No result" ? "No result" : "Draw") : row.result.winner === row.seat ? "Win" : "Loss";
        return <li key={(row.beta ? "beta-" : "main-") + row.code} className="flex flex-wrap items-center gap-3 text-sm">
          <span className="min-w-0 flex-1">
            <strong>{row.beta && "Beta · "}{row.rewind_enabled && "Practice · "}{result} · {row.has_program_seat ? "Program" : "Player"}{row.pack && <> · {includedGames.find(g => g.id === row.pack)?.title ?? row.pack}</>}{!!row.rewound && ` · ${row.rewound} ${row.rewound === 1 ? "take-back" : "take-backs"}`}</strong>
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
