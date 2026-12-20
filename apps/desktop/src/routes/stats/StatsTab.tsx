import { useEffect, useMemo, useState } from "react";
import { Link, useLocation } from "@tanstack/react-router";
import type { OnlineHistoryEntry, PackInfo } from "@tcggym/engine-client";
import { useAccount, usePackVisible, useProfile, useServices } from "../../app/context.tsx";
import { LeaderMark } from "../../components/LeaderMark.tsx";
import { ComingSoon } from "../../components/ComingSoon.tsx";
import { inferredRules } from "../../lib/decks.ts";
import { formatChoices } from "../../lib/formats.ts";
import {
  applyFilter, countedGames, DEFAULT_FILTER, lastPlayedText, MIN_GAMES, onlineGame, summarize,
  type StatsFilter, type StatsMode, type StatsRange, type StatsSummary,
} from "../../lib/stats.ts";
import "./stats.css";
import { Opponents } from "./Opponents.tsx";

const MODES: { id: StatsMode; label: string; soon?: boolean }[] = [
  { id: "all", label: "All" },
  { id: "bounty", label: "Bounty", soon: true },
  { id: "quick", label: "Quick match", soon: true },
  { id: "friends", label: "Friends" },
  { id: "apps", label: "Apps" },
];
const RANGES: { id: StatsRange; label: string; soon?: boolean }[] = [
  { id: "season", label: "This season", soon: true },
  { id: "30d", label: "Last 30 days" },
  { id: "all", label: "All time" },
];

const pct = (value: number | null) => value === null ? "–" : `${value}%`;

function Chips<T extends string>({ name, items, value, onChange }: {
  name: string; items: { id: T; label: string; soon?: boolean }[]; value: T; onChange: (id: T) => void;
}) {
  return <div className="stats-filter-group" role="group" aria-label={name}>
    <span className="stats-filter-name">{name}</span>
    {items.map(item => item.soon
      ? <span key={item.id} title={`${item.label}: coming soon`}>
          <ComingSoon inline className="stats-chip-soon"><span className="stats-chip">{item.label}</span></ComingSoon>
        </span>
      : <button key={item.id} type="button" className="stats-chip" aria-pressed={value === item.id} onClick={() => onChange(item.id)}>{item.label}</button>)}
  </div>;
}

function filterLine(filter: StatsFilter, formatName: (id: string) => string) {
  const mode = MODES.find(m => m.id === filter.mode)!.label;
  return [filter.mode === "all" ? "All modes" : mode,
    filter.format === "all" ? "All formats" : formatName(filter.format),
    RANGES.find(r => r.id === filter.range)!.label.toLowerCase()].join(" · ");
}

function YourStats({ summary, line, leaders, anyGames }: { summary: StatsSummary; line: string; leaders: boolean; anyGames: boolean }) {
  return <section className="stats-panel" aria-labelledby="stats-yours">
    <h3 id="stats-yours" className="stats-panel-title">Your stats</h3>
    <p className="stats-sub">{line}</p>
    {!anyGames ? <div className="stats-empty" role="status">
      <p className="stats-empty-title">No games yet</p>
      <p>Play someone online or one of your apps, and your results show up here.</p>
      <p className="stats-note">Solo practice and games for two on this computer aren't counted.</p>
      <Link to="/hub" search={{}} className="stats-link">Go to Play</Link>
    </div> : !summary.games ? <div className="stats-empty" role="status">
      <p className="stats-empty-title">No games match these filters</p>
      <p>Try another mode, format or time range.</p>
    </div> : <>
      <dl className="stats-tiles">
        <div className="stats-tile"><dt>games</dt><dd>{summary.games}</dd></div>
        <div className="stats-tile"><dt>win rate</dt><dd>{pct(summary.winRate)}</dd></div>
        <div className="stats-tile"><dt>going first</dt><dd>{pct(summary.first)}</dd></div>
        <div className="stats-tile"><dt>going second</dt><dd>{pct(summary.second)}</dd></div>
      </dl>
      <dl className="stats-rows">
        {leaders && <div><dt>Best deck</dt><dd>{summary.best ? `${summary.best.leader} · ${summary.best.winRate}%` : `Needs ${MIN_GAMES} games with one deck`}</dd></div>}
        {leaders && <div><dt>Hardest matchup</dt><dd>{summary.hardest ? `vs ${summary.hardest.leader} · ${summary.hardest.winRate}%` : `Needs ${MIN_GAMES} games against one deck`}</dd></div>}
        <div><dt>Longest win streak</dt><dd>{summary.longestStreak}</dd></div>
      </dl>
    </>}
  </section>;
}

/** Online bounty doesn't exist yet: the designed panel, greyed, with no numbers. */
function BountyPanel() {
  return <section className="stats-panel stats-bounty" aria-labelledby="stats-bounty">
    <h3 id="stats-bounty" className="stats-panel-title">Bounty</h3>
    <p className="stats-sub">Online only · not affected by the filters</p>
    <ComingSoon className="stats-bounty-soon">
      <div className="stats-bounty-big">–</div>
      <div className="stats-chart-empty" aria-hidden="true" />
      <div className="stats-seasons">{["Current", "Peak", "Floor"].map(s => <div key={s} className="stats-tile"><dd>–</dd><dt>{s}</dt></div>)}</div>
    </ComingSoon>
  </section>;
}

function DecksTable({ summary, pack }: { summary: StatsSummary; pack: PackInfo }) {
  const identityKind = inferredRules(pack).leader_kind;
  return <section className="stats-panel" aria-labelledby="stats-decks">
    <h3 id="stats-decks" className="stats-panel-title">Decks you've played</h3>
    {!summary.leaders.length ? <p className="stats-sub">Decks appear here when a game records your deck.</p> :
      <table className="stats-table">
        <thead><tr><th scope="col">Deck</th><th scope="col">Games</th><th scope="col">Win rate</th><th scope="col">Going first</th><th scope="col">Going second</th><th scope="col">Last played</th></tr></thead>
        <tbody>{summary.leaders.map(row => <tr key={row.leader}>
          <th scope="row"><LeaderMark pack={pack} card={pack.cards.find(card => card.name === row.leader && card.kind === identityKind)} />{row.leader}</th>
          <td>{row.games}</td>
          <td><span className="stats-rate"><span className="stats-meter" aria-hidden="true"><i style={{ width: `${row.winRate}%` }} /></span>{row.winRate}%</span></td>
          <td>{pct(row.first)}</td>
          <td>{pct(row.second)}</td>
          <td className="stats-muted"><time dateTime={new Date(row.lastPlayed).toISOString()}>{lastPlayedText(row.lastPlayed)}</time></td>
        </tr>)}</tbody>
      </table>}
  </section>;
}

export function StatsTab({ pack }: { pack: PackInfo | null }) {
  const account = useAccount(s => s.status?.public_id);
  const returning = useLocation({ select: l => l.state.statsReturn });
  const [people, showPeople] = useState(!!returning);
  if (!pack) return <section className="stats-tab" aria-label="Stats"><p className="text-muted">Choose a game to see its stats.</p></section>;
  // Drop every loaded row immediately on account or game change.
  const scope = JSON.stringify([account, pack.pack_id]);
  return <section className="stats-tab" aria-label="Stats">
    <h2 className="sr-only">Stats</h2>
    <div className="stats-switch" role="group" aria-label="Stats view">
      <button aria-pressed={!people} onClick={() => showPeople(false)}>Overview</button>
      <button aria-pressed={people} onClick={() => showPeople(true)}>Opponents</button>
    </div>
    {people ? <Opponents key={scope} pack={pack} /> : <Overview key={scope} pack={pack} />}
  </section>;
}

function Overview({ pack }: { pack: PackInfo }) {
  const visible = usePackVisible();
  const matches = useProfile(s => s.matches);
  const { client } = useServices();
  const online = useAccount(s => s.status?.online === true);
  const [history, setHistory] = useState<OnlineHistoryEntry[]>([]);
  const [historyError, setHistoryError] = useState(false);
  const [filter, setFilter] = useState<StatsFilter>(DEFAULT_FILTER);
  // Signed in: the latest online games (one page) count too.
  useEffect(() => {
    if (!online || !client.onlineHistory) return;
    let live = true;
    client.onlineHistory().then(rows => { if (live) { setHistory(rows); setHistoryError(false); } }, () => { if (live) setHistoryError(true); });
    return () => { live = false; };
  }, [client, online]);
  const games = useMemo(() => pack ? [
    ...countedGames(matches.filter(m => visible(m.packId)), pack.game),
    ...history.map(row => onlineGame(row, pack.pack_id)).filter(g => g !== null),
  ] : [], [matches, history, pack, visible]);
  const shown = useMemo(() => applyFilter(games, filter), [games, filter]);
  const summary = useMemo(() => summarize(shown), [shown]);
  const names = new Map((pack.formats ?? []).map(f => [f.id, f.name ?? f.id]));
  const formatName = (id: string) => names.get(id) ?? id;
  const formats = [...new Set([...formatChoices(pack).map(f => f.id), ...games.flatMap(g => g.format ? [g.format] : [])])];
  const leaders = !pack.family;
  const set = (patch: Partial<StatsFilter>) => setFilter(f => ({ ...f, ...patch }));

  return <>
    <div className="stats-filters">
      <Chips name="Mode" items={MODES} value={filter.mode} onChange={mode => set({ mode })} />
      {formats.length > 0 && <label className="stats-filter-group">
        <span className="stats-filter-name">Format</span>
        <select className="stats-select" value={filter.format} onChange={e => set({ format: e.target.value })}>
          <option value="all">All formats</option>
          {formats.map(id => <option key={id} value={id}>{formatName(id)}</option>)}
        </select>
      </label>}
      <Chips name="When" items={RANGES} value={filter.range} onChange={range => set({ range })} />
    </div>
    <div className="stats-pair">
      <YourStats summary={summary} line={filterLine(filter, formatName)} leaders={leaders} anyGames={games.length > 0} />
      <BountyPanel />
    </div>
    {leaders && games.length > 0 && <DecksTable summary={summary} pack={pack} />}
    {historyError && <p className="stats-note">Online games couldn't be loaded right now, so only games on this computer are counted.</p>}
    {!pack.family && <p className="stats-note"><Link to="/bounty" className="stats-link">Full match log</Link>, including older Ranked vs computer games.</p>}
  </>;
}
