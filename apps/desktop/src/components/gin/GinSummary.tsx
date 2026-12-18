import { useId, type ReactNode } from "react";
import type { CardView, Outcome, RoundSeatView, View } from "@tcggym/engine-client";
import { CardBackFace, PlayingCard } from "./PlayingCard.tsx";
import { cardName, parseCard } from "./cards.ts";
import { counter, seatName } from "./ginView.ts";

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

function Mini({ card, laidOff = false }: { card: CardView; laidOff?: boolean }) {
  return (
    <span className={`gin-mini${laidOff ? " is-laid-off" : ""}`} role="img" aria-label={cardName(card.id) + (laidOff ? ", laid off" : "")}>
      <PlayingCard id={card.id} decorative />
    </span>
  );
}

/** A meld's cards as they lie on the table: a run in rank order, with cards laid off below its low end shown there. */
export function meldOrder(kind: string, cards: readonly CardView[], laidOff: readonly CardView[]): { card: CardView; laidOff: boolean }[] {
  const all = [...cards.map((card) => ({ card, laidOff: false })), ...laidOff.map((card) => ({ card, laidOff: true }))];
  if (kind !== "run") return all;
  const rank = (c: CardView) => parseCard(c.id)?.rank ?? 0;
  return all.sort((a, b) => rank(a.card) - rank(b.card));
}

/** One seat's cards in a hand summary: melds (with the cards laid off on them) and deadwood. */
export function SeatCards({ seat, knockCard, faceDownKnock = false }: { seat: RoundSeatView; knockCard?: CardView | null; faceDownKnock?: boolean }) {
  return (
    <div className="gin-sum-cards">
      {seat.melds.map((m, i) => (
        <div key={i} className="gin-sum-group" data-kind={m.kind}>
          <span className="gin-sum-label">{m.kind === "set" ? "Set" : "Run"}{m.laid_off?.length ? ` · ${m.laid_off.length} laid off` : ""}</span>
          <div className="gin-sum-row">
            {meldOrder(m.kind, m.cards, m.laid_off ?? []).map(({ card, laidOff }) => <Mini key={card.handle} card={card} laidOff={laidOff} />)}
          </div>
        </div>
      ))}
      <div className="gin-sum-group" data-kind="deadwood">
        <span className="gin-sum-label">Deadwood · {seat.deadwood_points}</span>
        <div className="gin-sum-row">
          {seat.deadwood.length ? seat.deadwood.map((c) => <Mini key={c.handle} card={c} />) : <span className="gin-sum-none">None</span>}
        </div>
      </div>
      {knockCard ? (
        <div className="gin-sum-group" data-kind="knock">
          <span className="gin-sum-label">Knock discard</span>
          <div className="gin-sum-row"><Mini card={knockCard} /></div>
        </div>
      ) : faceDownKnock && (
        <div className="gin-sum-group" data-kind="knock">
          <span className="gin-sum-label">Knock discard · face down</span>
          <div className="gin-sum-row">
            <span className="gin-mini"><CardBackFace label="Knock discard (face down)" /></span>
          </div>
        </div>
      )}
    </div>
  );
}

export interface GinSummaryProps {
  view: View;
  names?: readonly string[];
  onClose: () => void;
  /** Shown at the end of the match (rematch, replay, leave). */
  actions?: ReactNode;
  autoFocus?: boolean;
}

/** The last hand from `View.round` (scored or void), and at match end the final tally. Reads nothing else. */
export function GinSummary({ view, names, onClose, actions, autoFocus = false }: GinSummaryProps) {
  const titleId = useId();
  const r = view.round;
  if (!r || (r.status !== "scored" && r.status !== "void")) return null;
  const tally = view.tally ?? null;
  const name = (seat: number) => seatName(names, seat);
  const verb = (seat: number, word: string) => name(seat) === "You" ? word : word + "s";
  const undercut = r.status === "scored" && r.knocker !== null && r.winner !== null && r.winner !== r.knocker;
  const kind = r.status === "void" ? "void" : r.gin ? "gin" : undercut ? "undercut" : "knock";
  const title = r.status === "void" || r.winner === null ? "Void hand"
    : kind === "gin" ? `${name(r.winner)} ${name(r.winner) === "You" ? "go" : "goes"} gin`
    : kind === "undercut" ? `${name(r.winner)} ${verb(r.winner, "undercut")}`
    : `${name(r.winner)} ${verb(r.winner, "win")} the hand`;
  const knockerDw = r.knocker !== null ? r.seats[r.knocker] : undefined;
  const winnerDw = r.winner !== null ? r.seats[r.winner] : undefined;
  const tie = undercut && !!knockerDw?.revealed && !!winnerDw?.revealed && knockerDw.deadwood_points === winnerDw.deadwood_points;
  const order = r.knocker === null ? r.seats.map((s) => s.seat) : [r.knocker, ...r.seats.map((s) => s.seat).filter((s) => s !== r.knocker)];
  const over = !!view.result;
  const winnerOfMatch = view.result?.winner ?? null;
  return (
    <div className="gin-scrim">
      <section role="dialog" aria-modal="false" aria-labelledby={titleId} className="gin-summary" data-kind={kind}
        data-winner={r.winner === null ? undefined : r.winner === view.viewer ? "me" : "them"}>
        <div className="gin-sum-body">
        <header className="gin-sum-head">
          <div>
            <p className="gin-eyebrow">Hand {r.hand}{over ? " · final hand" : ""}</p>
            <h2 id={titleId} className="gin-sum-title">{title}</h2>
            {kind === "void" && <p className="gin-sum-note">The stock ran down without a knock. No points; the same dealer deals again.</p>}
          </div>
          {r.status === "scored" && r.winner !== null && (
            <p className="gin-sum-points" aria-label={`${r.points} points to ${name(r.winner)}`}>
              <span>+{r.points}</span><small>points</small>
            </p>
          )}
        </header>

        <div className="gin-sum-seats">
          {order.map((s) => {
            const seat = r.seats[s];
            if (!seat) return null;
            const badges = [
              r.knocker === s && (r.gin ? "Gin" : "Knocked"),
              undercut && r.winner === s && "Undercut",
              r.status === "scored" && r.winner === s && "Scores",
            ].filter((b): b is string => !!b);
            return (
              <div key={s} className="gin-sum-seat" data-seat-side={s === view.viewer ? "me" : "them"}>
                <div className="gin-sum-seat-head">
                  <strong className="gin-seat-name">{name(s)}</strong>
                  {badges.map((b) => <span key={b} className="gin-badge" data-badge={b.toLowerCase()}>{b}</span>)}
                  {r.knocker === s && r.knock_card && seat.revealed && (
                    <div className="gin-sum-group gin-sum-knock" data-kind="knock">
                      <span className="gin-sum-label">Knock discard</span>
                      <div className="gin-sum-row"><Mini card={r.knock_card} /></div>
                    </div>
                  )}
                </div>
                {seat.revealed ? <SeatCards seat={seat} />
                  : <p className="gin-sum-none">Cards not shown.</p>}
              </div>
            );
          })}
        </div>

        {r.lines.length > 0 && (
          <table className="gin-sum-lines">
            <caption className="sr-only">Score for this hand</caption>
            <tbody>
              {r.lines.map((l, i) => (
                <tr key={i}><th scope="row">{capital(l.label)}</th><td>{name(l.seat)}</td><td className="num">+{l.points}</td></tr>
              ))}
            </tbody>
          </table>
        )}

        {tie && <p className="gin-sum-note gin-sum-tie">Equal deadwood: ties go to the defender.</p>}

        {!tally && r.scores.length > 0 && (
          <p className="gin-sum-running">
            <span>Match</span>
            {r.scores.map((sc, s) => <span key={s}><b>{name(s)}</b> <span className="num">{sc}</span></span>)}
          </p>
        )}

        {tally && (
          <section className="gin-tally" aria-label="Final score">
            <h3>{winnerOfMatch === null ? "Final score" : `${name(winnerOfMatch)} ${verb(winnerOfMatch, "win")} the match`}
              {tally.shutout && <span className="gin-badge" data-badge="shutout">Shutout</span>}</h3>
            <table>
              <thead>
                <tr><th scope="col"><span className="sr-only">Player</span></th><th scope="col">Points</th><th scope="col">Hands won</th>
                  <th scope="col">Line bonus</th><th scope="col">Game bonus</th><th scope="col">Total</th></tr>
              </thead>
              <tbody>
                {tally.seats.map((t) => (
                  <tr key={t.seat} className={t.seat === winnerOfMatch ? "is-winner" : undefined}>
                    <th scope="row">{name(t.seat)}</th>
                    <td className="num">{t.points}</td><td className="num">{t.hands_won}</td>
                    <td className="num">{t.line_bonus}</td><td className="num">{t.game_bonus}</td>
                    <td className="num total">{t.total}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="gin-sum-note">First to {tally.target} points ends the match.{tally.shutout ? " The loser scored no points: the game bonus is doubled." : ""}</p>
          </section>
        )}

        </div>
        <footer className="gin-sum-foot">
          {actions}
          <button type="button" className="gin-btn" data-kind={over ? "plain" : "primary"} onClick={onClose} autoFocus={autoFocus}>
            {over ? "Close" : "Continue"}
          </button>
        </footer>
      </section>
    </div>
  );
}

export interface GinConcededProps {
  view: View;
  outcome: Outcome;
  names?: readonly string[];
  onClose: () => void;
  /** Rematch, watch replay and the like. */
  actions?: ReactNode;
  autoFocus?: boolean;
}

/** The end of a match that one player left by conceding: the winner, who conceded and the score at that point. */
export function GinConceded({ view, outcome, names, onClose, actions, autoFocus = false }: GinConcededProps) {
  const titleId = useId();
  const name = (seat: number) => seatName(names, seat);
  const winner = outcome.winner;
  const conceder = winner === null ? null : view.players.find((p) => p.seat !== winner)?.seat ?? null;
  const verb = (seat: number, word: string) => name(seat) === "You" ? word : word + "s";
  const seats = [view.viewer, ...view.players.map((p) => p.seat).filter((s) => s !== view.viewer)];
  return (
    <div className="gin-scrim">
      <section role="dialog" aria-modal="false" aria-labelledby={titleId} className="gin-summary gin-conceded" data-kind="conceded"
        data-winner={winner === null ? undefined : winner === view.viewer ? "me" : "them"}>
        <div className="gin-sum-body">
          <header className="gin-sum-head">
            <div>
              <p className="gin-eyebrow">Match over</p>
              <h2 id={titleId} className="gin-sum-title">{winner === null ? "No winner" : `${name(winner)} ${verb(winner, "win")} the match`}</h2>
              {conceder !== null && <p className="gin-sum-note">{name(conceder)} conceded.</p>}
            </div>
          </header>
          <section className="gin-tally" aria-label="Final score">
            <table>
              <thead>
                <tr><th scope="col"><span className="sr-only">Player</span></th><th scope="col">Points</th><th scope="col">Hands won</th></tr>
              </thead>
              <tbody>
                {seats.map((s) => (
                  <tr key={s} className={s === winner ? "is-winner" : undefined}>
                    <th scope="row">{name(s)}</th>
                    <td className="num total">{counter(view, s, "score")}</td>
                    <td className="num">{counter(view, s, "hands-won")}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="gin-sum-note">Scores as they stood when the match ended.</p>
          </section>
        </div>
        <footer className="gin-sum-foot">
          {actions}
          <button type="button" className="gin-btn" data-kind="plain" onClick={onClose} autoFocus={autoFocus}>Close</button>
        </footer>
      </section>
    </div>
  );
}
