import { useEffect, useState } from "react";
import type { PackInfo, PastGame, SessionGame, SessionView } from "@tcggym/engine-client";
import { useGame, useServices } from "../../app/context.tsx";
import { LeaderMark } from "../../components/LeaderMark.tsx";
import { Button } from "../../components/Ui.tsx";
import { format } from "./SessionSetup.tsx";

type Matchup = Pick<PastGame, "own_leader" | "opponent_leader" | "turns">;
const key = (g: { beta: boolean; code: string }) => Number(g.beta) + "/" + g.code;

function ending(game: SessionGame, seat: number, peer: string, turns?: number | null) {
  const won = game.winner === seat;
  if (game.winner === null) return game.reason === "timeout" ? "Time ran out" : "Game ended in a draw";
  if (game.reason === "conceded") return won ? peer + " resigned" : "You resigned";
  if (game.reason === "timeout") return "Decided on time";
  return (won ? "You won" : peer + " won") + (turns ? " on turn " + turns : "");
}

export function SessionHistory({ view, pack, seat, peer, programId, gameId, disabled, watch }: {
  view: SessionView; pack: PackInfo; seat: number; peer: string; programId?: string;
  gameId: number; disabled: boolean; watch(game: SessionGame): void;
}) {
  const { client } = useServices();
  const [matches, setMatches] = useState<Map<string, Matchup>>(new Map());
  const latest = view.games[0]?.code;
  const final = useGame(s => s.snapshot?.game_id === gameId && s.snapshot.status === "over" &&
    s.snapshot.online?.session_id === view.id ? s.snapshot : null);
  const leaderZone = pack.roles.primary_unit ?? pack.roles.leader;
  const leader = (player: number) => leaderZone && final?.observation.view.players.find(p => p.seat === player)
    ?.zones.find(z => z.name === leaderZone)?.cards?.[0]?.id;

  useEffect(() => {
    setMatches(new Map());
    if (!latest || !leaderZone || !client.opponents || !client.headToHead) return;
    let stopped = false;
    // Fetch only on a new result, never on the session heartbeat. A display
    // name can help locate a possible opponent but cannot identify a match.
    const { opponents, headToHead } = client;
    void (async () => {
      const { opponents: people } = await opponents.call(client, pack.pack_id);
      if (stopped) return;
      const person = people.find(p => programId ? p.program_id === programId : !p.app && p.name === peer)
        ?? people.find(p => p.app === !!programId && p.name === peer)
        ?? (people[0]?.app === !!programId ? people[0] : undefined);
      if (!person) return;
      const { sessions } = await headToHead.call(client, pack.pack_id, person.key);
      if (stopped) return;
      const rows = new Map<string, Matchup>();
      for (const session of sessions) for (const g of session.games) {
        rows.set(key(g), { own_leader: g.own_leader, opponent_leader: g.opponent_leader, turns: g.turns });
      }
      setMatches(rows);
    })().catch(() => { /* The score and replay controls also work without Stats. */ });
    return () => { stopped = true; };
  }, [client, pack.pack_id, leaderZone, peer, programId, latest, view.id]);

  const describe = (g: SessionGame) => format(pack, { manifest: g.setup.manifest, beta: g.beta })
    .replace(/ Regulation\b/, "") + (g.setup.rewind ? " · Rewind allowed" : " · Rewind off");
  const common = view.games.length && view.games.every(g => describe(g) === describe(view.games[0]!))
    ? describe(view.games[0]!) : "";
  const count = view.game_count ?? view.games.length;
  return <section className="gym-panel friend-history">
    <h3>Games in this session</h3>
    <p className="gym-sub">{[common, leaderZone && "Your leader is on the left"].filter(Boolean).join(" · ")}</p>
    {count > view.games.length && <p className="gym-sub">Showing the latest {view.games.length}. Find earlier games in Stats.</p>}
    {view.games.map((g, i) => {
      const data = matches.get(key(g));
      const mine = data?.own_leader ?? (i === 0 && leader(seat));
      const theirs = data?.opponent_leader ?? (i === 0 && leader(1 - seat));
      const left = pack.cards.find(c => c.id === mine);
      const right = pack.cards.find(c => c.id === theirs);
      const result = g.winner === null ? "Draw" : g.winner === seat ? "Win" : "Loss";
      return <article className="history-game" key={key(g)}>
        <div className="history-no">Game {count - i}<b data-result={result}>{result}</b></div>
        {leaderZone && <div className="history-leaders">
          <LeaderMark pack={pack} card={left} /><span>VS</span><LeaderMark pack={pack} card={right} />
        </div>}
        <div className="history-label">
          <strong>{left?.name || mine || "You"} <span>vs</span> {right?.name || theirs || peer}</strong>
          <small>{ending(g, seat, peer, data?.turns ?? (i === 0 ? final?.outcome?.turn : undefined))}
            {!common && " · " + describe(g)}</small>
        </div>
        <Button disabled={disabled} onClick={() => watch(g)}>
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16"><path d="M4 2.8v10.4L13 8z" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round"/></svg>
          Watch replay
        </Button>
      </article>;
    })}
  </section>;
}
