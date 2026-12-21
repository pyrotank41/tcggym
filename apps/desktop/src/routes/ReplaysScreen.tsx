import type { OnlineHistoryEntry, ReplaySource } from "@tcggym/engine-client";
import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useAccount, useLibrary, usePackVisible, useReplay, useServices } from "../app/context.tsx";
import { includedGames } from "../lib/games.ts";
import { isPrivatePack, privatePackId } from "../stores/library.ts";
import { useSelectedPack } from "./GameHub.tsx";
import { listingDate, listingParts } from "../lib/listing.ts";
import { Button, Card, ErrorNote, Page } from "../components/Ui.tsx";
import "./replays.css";

const onlineKey = (row: OnlineHistoryEntry) => `${row.beta ? "beta" : "main"}:${row.code}`;

function onlineResult(row: OnlineHistoryEntry) {
  if (row.result.winner !== null) return row.result.winner === row.seat ? "Win" : "Loss";
  return row.result.comparison === "No result" ? "No result" : "Draw";
}

export function ReplaysScreen() {
  const { client, platform } = useServices();
  const account = useAccount(s => s.status?.public_id);
  const online = !!account && platform.native && !!client.onlineHistory &&
    (import.meta.env.VITE_TCGGYM_ONLINE === "1" || import.meta.env.DEV);
  return <ReplayHistory key={account} online={online} />;
}

function ReplayHistory({ online }: { online: boolean }) {
  const pack = useSelectedPack();
  const { client, library, replay, platform, profile } = useServices();
  const allReplays = useLibrary(s => s.replays);
  const packs = useLibrary(s => s.privatePacks);
  const [query, setQuery] = useState("");
  const [history, setHistory] = useState<OnlineHistoryEntry[]>([]);
  const [before, setBefore] = useState<string>();
  const [onlineBusy, setOnlineBusy] = useState(online);
  const [onlineError, setOnlineError] = useState(false);
  const [watching, setWatching] = useState(false);
  const [saved, setSaved] = useState(false);
  const [fileError, setFileError] = useState<string>();
  const [lifetime] = useState(() => ({ current: true, controller: new AbortController() }));
  const packVisible = usePackVisible();
  const matchesGame = (id: string) => packVisible(id) && !!pack && (id === pack.pack_id ||
    includedGames.some(g => g.id === id && g.game === pack.game) ||
    (isPrivatePack(packs, id) && packs.some(p => privatePackId(p) === id && p.game === pack.game)));

  const rows = [
    ...allReplays.filter(r => matchesGame(r.pack_id)).map(r => ({
      key: `offline:${r.id}`, time: (r.modified ?? 0) * 1000, source: "Offline",
      date: listingDate(r.modified) ?? "—",
      opponent: r.label?.players.filter(p => p !== "You").join(" vs ") ||
        (!r.label && listingParts({ ...r, modified: null })[0]) || "—",
      result: r.label?.detail || "—",
      length: r.steps.toLocaleString() + (r.steps === 1 ? " step" : " steps"),
      local: r.id, remote: undefined,
    })),
    ...history.filter(r => !r.pack || matchesGame(r.pack)).map(r => ({
      key: onlineKey(r), time: Date.parse(r.finished_at), source: "Online",
      date: listingDate(Date.parse(r.finished_at) / 1000) ?? "—",
      opponent: r.has_program_seat ? "Program" : "Player",
      result: onlineResult(r), length: "—", local: undefined, remote: r,
    })),
  ].sort((a, b) => b.time - a.time ||
    (a.remote && b.remote ? b.remote.finished_at.localeCompare(a.remote.finished_at) : 0) ||
    a.key.localeCompare(b.key));
  const filter = query.trim().toLowerCase();
  const visible = rows.filter(({ date, opponent, result, source }) =>
    [date, opponent, result, source].some(value => value.toLowerCase().includes(filter)));
  const error = useReplay(s => s.error);
  const nav = useNavigate();

  useEffect(() => {
    const state = library.getState();
    if (!state.pack && !state.loading && !profile.getState().lastGame) {
      if (platform.gameInstallStatus || client.bundledSources?.[0]?.kind === "gin-rummy") void state.load({ kind: "gin-rummy" });
      else void state.loadIncluded();
    }
    if (pack) void state.refresh();
  }, [library, profile, pack, platform, client]);

  useEffect(() => {
    lifetime.current = true;
    lifetime.controller = new AbortController();
    setWatching(false);
    return () => {
      lifetime.current = false;
      lifetime.controller.abort();
    };
  }, [lifetime]);

  const addPage = (page: OnlineHistoryEntry[], append: boolean) => {
    setHistory(previous => [...new Map([...(append ? previous : []), ...page].map(row => [onlineKey(row), row])).values()]);
    const last = page.at(-1);
    setBefore(page.length === 50 && last ? (last.beta === undefined ? last.code : onlineKey(last)) : undefined);
  };

  useEffect(() => {
    if (!online) return;
    let current = true;
    void client.onlineHistory!().then(page => {
      if (current) addPage(page, false);
    }, () => {
      if (current) setOnlineError(true);
    }).finally(() => { if (current) setOnlineBusy(false); });
    return () => { current = false; };
  }, [client, online]);

  const load = async (cursor?: string) => {
    setOnlineBusy(true);
    setOnlineError(false);
    const { signal } = lifetime.controller;
    try {
      const page = await client.onlineHistory!(cursor);
      if (!signal.aborted) addPage(page, !!cursor);
    } catch {
      if (!signal.aborted) setOnlineError(true);
    } finally {
      if (!signal.aborted) setOnlineBusy(false);
    }
  };

  const watch = async (src: ReplaySource | { kind: "history"; code: string; beta: boolean }) => {
    const { signal } = lifetime.controller;
    setWatching(true);
    setFileError(undefined);
    try {
      const opened = await replay.getState().open(src, signal);
      if (signal.aborted) return;
      if (opened) void nav({ to: "/replay" });
      else if (src.kind === "history") setFileError("This online replay couldn’t open.");
    } finally {
      if (!signal.aborted) setWatching(false);
    }
  };

  const download = async (row: OnlineHistoryEntry) => {
    const { signal } = lifetime.controller;
    setWatching(true);
    setSaved(false);
    setFileError(undefined);
    try {
      const dest = await platform.pickReplaySavePath(`online-${row.finished_at.slice(0, 10)}.replay.json`);
      if (!dest || signal.aborted) return;
      await client.downloadReplay!(row.code, dest, row.beta);
      if (!signal.aborted) setSaved(true);
    } catch (e) {
      if (!signal.aborted) setFileError(e instanceof Error ? e.message : String(e));
    } finally {
      if (!signal.aborted) setWatching(false);
    }
  };

  return (
    <Page title="Replays" actions={
      <Button disabled={!platform.native || watching}
        title={platform.native ? "" : "Needs the desktop app"}
        onClick={async () => {
          const { signal } = lifetime.controller;
          const path = await platform.pickReplayFile();
          if (path && !signal.aborted) await watch({ kind: "path", path });
        }}>
        Open a replay file
      </Button>
    }>
      <ErrorNote message={fileError ?? error} />
      {saved && <p role="status">Replay saved.</p>}
      <Card>
        {onlineBusy && <p role="status">Loading online games…</p>}
        {onlineError && <>
          <p role="status">Online history couldn’t load. Replays on this computer are still available.</p>
          <Button onClick={() => void load(before)}>Retry online history</Button>
        </>}
        {rows.length === 0 && !onlineBusy ? (
          <div className="replay-empty">
            <h2>Your match history</h2>
            <p className="text-muted">Finish a match in this game to see its replay here, or open a replay file.</p>
            <Button kind="primary" onClick={() => nav({ to: pack ? "/hub" : "/" })}>{pack ? "Set up match" : "Choose a game"}</Button>
          </div>
        ) : rows.length > 0 && (
          <div className="replay-list">
            {(rows.length > 1 || query) && <input type="search" className="hub-field"
              aria-label="Filter replays" placeholder="Filter by opponent, date or result"
              value={query} onChange={e => setQuery(e.target.value)} />}
            <div className="replay-rows" role="list" aria-label="Match history">
              {visible.map(({ key, date, opponent, result, source, length, local, remote }) => {
                const reason = remote && (typeof remote.result.reason === "string" ? remote.result.reason : remote.result.reason.kind);
                return <article key={key} className="replay-row" role="listitem">
                  <div className="replay-row-main">
                    <div className="replay-row-title"><strong>{opponent}</strong><span className="replay-source">{source}</span></div>
                    <div className="replay-row-meta"><time>{date}</time>{!remote && <span>{length}</span>}
                      {remote?.beta && <span>Beta</span>}{remote?.rewind_enabled && <span>Practice</span>}
                    </div>
                  </div>
                  <div className="replay-row-result"><strong>{result}</strong>{reason && <small>{reason.replaceAll("-", " ")}</small>}</div>
                  <div className="replay-row-actions">{local !== undefined ? <Button disabled={watching} onClick={() => void watch({ kind: "saved", id: local })}>Watch</Button>
                    : remote?.replay_available ? <>
                      {client.watchHistory && <Button disabled={watching} onClick={() => void watch({ kind: "history", code: remote.code, beta: !!remote.beta })}>Watch</Button>}
                      {client.downloadReplay && <Button disabled={watching} onClick={() => void download(remote)}>Download replay</Button>}
                    </> : <span className="text-muted">Replay expired</span>}
                  </div>
                </article>;
              })}
            </div>
            {!visible.length && <p role="status" className="text-muted">No replays match this filter.</p>}
          </div>
        )}
        {before && <Button disabled={onlineBusy} onClick={() => void load(before)}>Older games</Button>}
      </Card>
    </Page>
  );
}
