import { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "@tanstack/react-router";
import type {
  HeadToHead, LocalDeck, OnlineOpponent, OpponentRecord, OpponentsPage, PackInfo, PastSession, PersonalScore, PastGame,
} from "@tcggym/engine-client";
import { useAccount, useProfile, useServices } from "../../app/context.tsx";
import { Button } from "../../components/Ui.tsx";
import { DeckViewer } from "../../components/DeckViewer.tsx";
import { LeaderMark } from "../../components/LeaderMark.tsx";
import { loadApps, showsFor, type AppListing } from "../../lib/apps.ts";
import { initials } from "../../stores/account.ts";
import "./opponents.css";

interface ReturnToStats {
  opponent: string;
  session: string;
  pages: string[];
}
declare module "@tanstack/react-router" {
  interface HistoryState { statsReturn?: ReturnToStats }
}

const date = (value: string) => new Date(value).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
const time = (value: string) => new Date(value).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
const count = (n: number, noun: string) => n + " " + noun + (n === 1 ? "" : "s");
const displayName = (o: OnlineOpponent) => o.name || (o.app ? "App" : "Player");
const rate = (s: PersonalScore) => {
  const total = s.wins + s.losses + s.draws;
  return total ? Math.round(100 * s.wins / total) + "%" : "–";
};
const score = (s: PersonalScore) => s.wins + "–" + s.losses;
const other = (s: PersonalScore) => [
  s.draws ? count(s.draws, "draw") : "", s.unrated ? count(s.unrated, "no result") : "",
].filter(Boolean).join(" · ");
const format = (pack: PackInfo, id: string | null) => pack.formats?.find(f => f.id === id)?.name ?? id;
const card = (pack: PackInfo, id: string | null) => pack.cards.find(c => c.id === id);
const cardName = (pack: PackInfo, id: string | null) => card(pack, id)?.name ?? id;

function Avatar({ player }: { player: OnlineOpponent }) {
  return <span className="h2h-avatar" aria-hidden="true">{initials(displayName(player))}</span>;
}

function Badges({ games }: { games: PastGame[] }) {
  return <>
    {games.some(g => g.beta) && <span className="h2h-badge">Beta</span>}
    {games.some(g => g.practice) && <span className="h2h-badge">Practice</span>}
  </>;
}

export function Opponents({ pack }: { pack: PackInfo }) {
  const { client, account, platform } = useServices();
  const status = useAccount(s => s.status);
  const returning = useLocation({ select: l => l.state.statsReturn });
  const [key, select] = useState(returning?.opponent);
  const [query, search] = useState("");
  const [peoplePages, list] = useState<string[]>([]);
  const [sessionPages, visit] = useState<string[]>(returning?.pages ?? []);
  const [attempt, retry] = useState(0);
  const [data, setData] = useState<OpponentsPage | HeadToHead | null>(null);
  const [error, setError] = useState(false);
  // Match the reviewed name used when inviting an app. The directory
  // receives no opponent or game identifiers. Offline, use the room label.
  const [apps, setApps] = useState<AppListing[] | null>(null);
  const hasProgram = data && ("opponents" in data ? data.opponents.some(p => p.program_id) : !!data.opponent?.program_id);
  useEffect(() => {
    if (!hasProgram || apps) return;
    let live = true;
    void loadApps(platform.appsDirectory).then(result => { if (live) setApps(result.apps); });
    return () => { live = false; };
  }, [apps, hasProgram, platform]);
  function named(player: OnlineOpponent) {
    if (!player.app || !player.program_id) return player;
    const app = apps?.find(a => a.program === player.program_id && showsFor(a, pack.game));
    return app ? { ...player, name: app.name } : player;
  }
  const pages = key ? sessionPages : peoplePages;
  const before = pages.at(-1);
  const supported = !!client.opponents && !!client.headToHead;
  useEffect(() => {
    if (!status?.online || !supported) return;
    let live = true;
    const pending = key ? client.headToHead!(pack.pack_id, key, before) : client.opponents!(pack.pack_id, before);
    pending.then(page => { if (live) setData(page); }, () => { if (live) setError(true); });
    return () => { live = false; };
  }, [attempt, before, client, key, pack.pack_id, status?.online, supported]);

  if (status === undefined) return <p role="status">Checking your account…</p>;
  if (!status?.online || !supported) return <div className="stats-panel stats-empty">
    <h3 className="stats-panel-title">Your online opponents</h3>
    <p>{!supported ? "Open the desktop app to see your online games." : status
      ? "Check your online access in Profile to see your games."
      : "Sign in to see your past sessions and replays."}</p>
    {!status && supported && <Button onClick={() => account.setState({ signInOpen: true })}>Sign in</Button>}
  </div>;
  const reset = () => { setData(null); setError(false); };
  const change = (next?: string) => { reset(); select(next); visit([]); };
  const page = (next: string[]) => { reset(); (key ? visit : list)(next); };
  const last = data && ("opponents" in data ? data.opponents : data.sessions).at(-1);
  return <div className="h2h">
    {key && <button className="gym-back" onClick={() => change()}>← All opponents</button>}
    {error ? <div className="stats-panel stats-empty" role="alert">
      <p>Couldn’t load your online games. Check your connection and try again.</p>
      <Button onClick={() => { reset(); retry(n => n + 1); }}>Try again</Button>
    </div> : !data ? <p role="status">{key ? "Loading your sessions…" : "Loading opponents…"}</p>
      : "opponents" in data ? <OpponentList people={data.opponents.map(named)} query={query} search={search} select={change} />
      : data.opponent ? <Detail key={key} pack={pack} player={named(data.opponent)} detail={data} pages={pages}
        initial={returning && key === returning.opponent ? returning.session : undefined} />
      : <p role="status">This opponent is no longer available.</p>}
    {data && (pages.length > 0 || data.more) && <div className="h2h-actions">
      {pages.length > 0 && <Button onClick={() => page(pages.slice(0,-1))}>Newer {key ? "sessions" : "opponents"}</Button>}
      {data.more && last && <Button onClick={() => page([...pages,last.key])}>Older {key ? "sessions" : "opponents"}</Button>}
    </div>}
  </div>;
}

function OpponentList({ people, query, search, select }: {
  people: OnlineOpponent[]; query: string; search: (v: string) => void; select: (key: string) => void;
}) {
  const visible = people.filter(o => displayName(o).toLowerCase().includes(query.toLowerCase().trim()));
  return <section className="stats-panel">
    <div className="h2h-heading">
      <div><h3>Your opponents</h3><p className="stats-muted">Choose someone to see your record and replay your games.</p></div>
      {people.length > 0 && <input type="search" className="hub-field" value={query} onChange={e => search(e.target.value)}
        aria-label="Filter opponents on this page" placeholder="Filter by name" />}
    </div>
    {!people.length ? <div className="stats-empty" role="status"><p className="stats-empty-title">No online games yet</p>
      <p>Finish a game with a friend or an app to see it here.</p></div> :
      !visible.length ? <p className="stats-empty" role="status">No matching opponents on this page.</p> :
      <div className="h2h-list">
        <div className="h2h-person stats-note"><span>Opponent</span><span>Last played</span><span>Sessions</span><span>Games</span><span>Wins–losses</span><span>Win rate</span></div>
        {visible.map(o => <button className="h2h-person" key={o.key} onClick={() => select(o.key)}>
          <span className="h2h-who"><Avatar player={o} /><strong><bdi>{displayName(o)}</bdi></strong>{o.app && <span className="h2h-badge">App</span>}</span>
          <time dateTime={o.latest}>{date(o.latest)}</time><span>{o.sessions}</span><span>{o.games}</span>
          <strong>{score(o)}{other(o) && <small>{other(o)}</small>}</strong><span>{rate(o)}</span>
          <span className="h2h-arrow" aria-hidden="true">›</span>
        </button>)}
      </div>}
  </section>;
}

function Breakdown({ pack, rows, title }: { pack: PackInfo; rows: OpponentRecord[]; title: string }) {
  const saved = useProfile(s => s.decks[pack.game]);
  const [all, expand] = useState(false);
  const [deck, inspect] = useState<LocalDeck>();
  const seen = new Map<string, number>();
  return <section className="stats-panel">
    <h4 className="stats-panel-title">{title}</h4>
    {(all ? rows : rows.slice(0,4)).map((r,i) => {
      const leader = r.dimension === "deck" ? r.label.leader : r.dimension === "opponent" ? r.label : null;
      let label = r.dimension === "format" ? format(pack,r.label)! : cardName(pack,leader) ?? "Custom deck";
      if (r.dimension === "deck") {
        const counts = r.label.cards;
        const match = [...(saved ?? []), ...pack.decks].find(d =>
          d.cards.length === Object.keys(counts).length && d.cards.every(([id,n]) => counts[id] === n));
        label = match?.name || label;
      }
      const n = (seen.get(label) ?? 0) + 1;
      seen.set(label,n);
      const name = n > 1 ? label + " (" + n + ")" : label;
      return <div className="h2h-record" key={i}>
        {leader && <LeaderMark pack={pack} card={card(pack,leader)} />}
        {r.dimension === "deck"
          ? <button aria-haspopup="dialog" className="h2h-deck" onClick={() => inspect({
              id: String(i), name, cards: Object.entries(r.label.cards),
            })}>{name}</button>
          : <span>{name}</span>}
        <strong>{score(r)}{other(r) && <small>{other(r)}</small>}</strong><span className="stats-muted">{rate(r)}</span>
      </div>;
    })}
    {deck && <DeckViewer pack={pack} deck={deck} others={[]} onClose={() => inspect(undefined)} />}
    {rows.length > 4 && <button className="stats-link" onClick={() => expand(!all)}>{all ? "Show less" : "Show all " + rows.length}</button>}
  </section>;
}

function Detail({ pack, player, detail, pages, initial }: {
  pack: PackInfo; player: OnlineOpponent; detail: HeadToHead; pages: string[]; initial?: string;
}) {
  const [open, setOpen] = useState(initial);
  const groups = [
    ["format","By format"], ["deck","Your decks"], ["opponent","Their decks"],
  ] as const;
  return <>
    <section className="stats-panel h2h-summary" aria-label="Head-to-head">
      <div className="h2h-who"><Avatar player={player} /><div>
        <h3>You vs <bdi>{displayName(player)}</bdi></h3>
        <p className="stats-muted">{count(player.games,"game")} · {count(player.sessions,"session")} · All time</p>
      </div></div>
      <div><strong>{score(player)}</strong><p>Wins–losses{other(player) && " · " + other(player)}</p></div>
      <div><strong>{rate(player)}</strong><p>Win rate</p></div>
    </section>
    <div className="h2h-breakdowns">
      {groups.map(([id,title]) => {
        const rows = detail.records.filter(row => row.dimension === id);
        return rows.length > 0 && (id === "format" || !pack.family) && <Breakdown key={id} pack={pack} rows={rows} title={title} />;
      })}
    </div>
    <section className="stats-panel h2h-sessions">
      <div className="h2h-heading"><h3>Past sessions</h3><span className="stats-note">Watch or download for 30 days after each game.</span></div>
      {detail.sessions.map(session => <SessionRow key={session.key} pack={pack} session={session}
        expanded={open === session.key} toggle={() => setOpen(open === session.key ? undefined : session.key)}
        back={{ opponent: player.key, session: session.key, pages }} />)}
    </section>
    <p className="stats-note">Your record includes beta and practice games. They stay out of community stats. Games with no result don’t affect win rate.</p>
  </>;
}

const outcomes = { win: "Win", loss: "Loss", draw: "Draw", none: "No result" };
function clock(g: PastGame) {
  switch (g.timer?.preset) {
    case "off": return "Untimed";
    case "custom": return g.timer.minutes + " min clock";
    case "store": return "Store clock";
    case "championship": return "Championship clock";
  }
}

function SessionRow({ session, expanded, toggle, pack, back }: {
  session: PastSession; expanded: boolean; toggle: () => void; pack: PackInfo; back: ReturnToStats;
}) {
  const { games, first_game } = session;
  const formats = [...new Set(games.map(g => format(pack,g.format)).filter(Boolean))].join(" · ");
  const { client, platform, replay } = useServices();
  const nav = useNavigate();
  const [busy, setBusy] = useState("");
  const [notice, setNotice] = useState("");
  const [error, setError] = useState(false);
  const live = useRef(true);
  const opening = useRef<AbortController | null>(null);
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    live.current = true;
    return () => { live.current = false; opening.current?.abort(); };
  }, []);
  useEffect(() => {
    if (expanded) row.current?.scrollIntoView?.({ block: "nearest" });
    else opening.current?.abort();
  }, [expanded]);
  async function replayGame(game: PastGame, save: boolean) {
    setError(false);
    setNotice("");
    setBusy((save ? "save" : "watch") + game.code + game.beta);
    try {
      if (save) {
        const dest = await platform.pickReplaySavePath("online-" + game.finished_at.slice(0,10) + ".replay.json");
        if (!dest || !live.current) return;
        await client.downloadReplay!(game.code, dest, game.beta);
        setNotice("Replay saved to " + dest);
      } else {
        const controller = new AbortController();
        opening.current = controller;
        const ok = await replay.getState().open({ kind: "history", code: game.code, beta: game.beta }, controller.signal);
        if (controller.signal.aborted) return;
        if (!ok) throw new Error();
        await nav({ to: "/replay", state: { statsReturn: back } });
      }
    } catch {
      setError(true);
      setNotice(save ? "Couldn’t save this replay. Try again or choose another location." :
        "Couldn’t open this replay. Check your connection or refresh your history.");
    } finally {
      opening.current = null;
      if (live.current) setBusy("");
    }
  }
  return <div className="h2h-visit" ref={row}>
    <button className="h2h-session" aria-expanded={expanded} onClick={toggle}>
      <span className="h2h-arrow" aria-hidden="true">›</span>
      <time dateTime={first_game}>{date(first_game)} · {time(first_game)}</time>
      <span>{formats}</span>
      <span className="h2h-flags"><Badges games={games} /></span>
      <span>{count(games.length,"game")}</span>
      <strong>{score(session)}{other(session) && <small>{other(session)}</small>}</strong>
    </button>
    {expanded && <div className="h2h-games" aria-busy={!!busy}>
      {games.map((game, i) => {
        const id = game.code + game.beta;
        const names = [cardName(pack,game.own_leader),cardName(pack,game.opponent_leader)];
        const matchup = names[0] && names[1] ? names.join(" vs ") : names[0] ?? (names[1] && "vs " + names[1]);
        const info = [format(pack,game.format), game.turns != null && count(game.turns,"turn"),
          game.elapsed_ms != null && (game.elapsed_ms < 60000 ? "<1 min" : Math.round(game.elapsed_ms/60000) + " min"),
          game.reason?.replaceAll("-"," "), clock(game), game.rewound > 0 && count(game.rewound, "rewind"), game.version && "v" + game.version].filter(Boolean);
        return <div className="h2h-game" key={id}>
          <div>Game {i+1}<small>{time(game.finished_at)}</small></div>
          <strong className={"h2h-" + game.outcome}>{outcomes[game.outcome]}</strong>
          <div><div className="h2h-flags">{matchup}<Badges games={[game]} /></div><small>{info.join(" · ")}</small></div>
          <div className="h2h-actions">
            {game.replay_available ? <>
              {client.watchHistory && <Button kind="primary" disabled={!!busy} onClick={() => void replayGame(game,false)}>
                {busy === "watch"+id ? "Opening…" : "Watch replay"}
              </Button>}
              {client.downloadReplay && <Button disabled={!!busy} onClick={() => void replayGame(game,true)}>
                {busy === "save"+id ? "Saving…" : "Download"}
              </Button>}
            </> : <span className="stats-muted">Replay expired</span>}
          </div>
        </div>;
      })}
      {notice && <p role={error ? "alert" : "status"}>{notice}</p>}
    </div>}
  </div>;
}
