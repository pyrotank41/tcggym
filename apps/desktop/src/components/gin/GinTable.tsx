import { useEffect, useMemo, useState, type CSSProperties, type ReactNode } from "react";
import type { CardView, Choice, Outcome, View } from "@tcggym/engine-client";
import { CardBackFace, PlayingCard } from "./PlayingCard.tsx";
import { GinConceded, GinSummary, SeatCards } from "./GinSummary.tsx";
import { GinRules } from "./GinRules.tsx";
import { cardName } from "./cards.ts";
import {
  atHandEnd, counter, dealerSeat, deadwoodAfter, ginChoices, handGroups, handNumber, handZone, seatName, statusLine, tableZone, type GinChoices,
} from "./ginView.ts";
import { useGinSummary } from "./summaryStore.ts";
import "./gin.css";

export interface GinTableProps {
  view: View;
  /** Present while the viewer may act; every click sends one of `view.legal_choices`. */
  onChoose?: (choice: Choice) => void;
  busy?: boolean;
  mode?: "live" | "replay";
  /** Display name per seat (default "Player n"). */
  names?: readonly string[];
  /** Points that end the match, for the score bars (the final tally names its own). */
  target?: number;
  /** Keys the dismissed hand summary (for example the game id). */
  scope?: string;
  /** Extra status (for example a clock or the opponent's name). */
  status?: string;
  /** The right rail below the match score: log, session buttons. */
  side?: ReactNode;
  /** Buttons for the end of the match, shown with the final tally. */
  matchEnd?: ReactNode;
  /** The game screen opens its shared result first. Keep the score available in the rail. */
  deferFinalScore?: boolean;
  /** The final outcome of the game, if it is over. A concession ends the match without a final hand, so only this tells it. */
  outcome?: Outcome | null;
  /** The pack's rules text (Markdown); it enables the "How to play" panel over the table. */
  rulesMarkdown?: string;
}

const KIND_LABEL = { set: "Set", run: "Run", deadwood: "Deadwood", hand: "Hand" } as const;

/** The table of a two-player knock-rummy game (Gin Rummy): opponent's backs, stock and discard pile, the viewer's hand grouped by melds. */
export function GinTable({ view, onChoose, busy = false, mode = "live", names, target = 100, scope = "table", status, side, matchEnd, deferFinalScore, outcome, rulesMarkdown }: GinTableProps) {
  const me = view.viewer;
  const them = view.players.find((p) => p.seat !== me)?.seat ?? 1 - me;
  const canAct = !!onChoose && view.decision_maker === me && !view.result;
  const live = canAct && !busy;
  const choices = useMemo(() => ginChoices(view), [view]);
  const send = (c: Choice | null) => (c && live ? () => onChoose!(c) : undefined);

  const key = `${scope}:${me}`;
  const dismissed = useGinSummary((s) => s.dismissed[key]);
  const dismiss = useGinSummary((s) => s.dismiss);
  const reopen = useGinSummary((s) => s.reopen);
  const round = view.round;
  const finished = round && (round.status === "scored" || round.status === "void");
  const conceded = outcome?.reason.kind === "conceded" ? outcome : null;
  // A replay shows a hand's summary only at the step where that hand ended; the live table shows it until it is closed.
  const [replayView, setReplayView] = useState<{ turn: number; open: boolean } | null>(null);
  const replayOpen = replayView?.turn === view.turn ? replayView.open : atHandEnd(view);
  const [concededClosed, setConcededClosed] = useState(!!deferFinalScore);
  const [scoreRequested, setScoreRequested] = useState(false);
  const [rulesOpen, setRulesOpen] = useState(false);
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(() => setNotice(""), 3500);
    return () => clearTimeout(t);
  }, [notice]);
  const showSummary = !conceded && !!finished && (!deferFinalScore || !view.result || scoreRequested) && (mode === "replay" ? replayOpen : dismissed !== round.hand);
  const showConceded = !!conceded && !concededClosed;
  const closeSummary = () => (mode === "replay" ? setReplayView({ turn: view.turn, open: false }) : dismiss(key, round!.hand));
  const reopenSummary = () => {
    if (view.result) setScoreRequested(true);
    if (mode === "replay") setReplayView({ turn: view.turn, open: true });
    else reopen(key);
  };

  const dealer = dealerSeat(view);
  const hand = handNumber(view);
  const concededBy = conceded && conceded.winner !== null ? seatName(names, 1 - conceded.winner) : null;
  const line = notice || (conceded ? `${concededBy ? `${concededBy} conceded.` : "The match is over."}` : statusLine(view, names, canAct));
  const layingOff = round?.status === "laying-off" && round.knocker !== null ? round : null;

  return (
    <div className="gin" data-mode={mode} data-phase={view.phase}>
      <div className="gin-mat">
        <OpponentSeat view={view} seat={them} name={seatName(names, them)} dealer={dealer === them} />

        <div className={`gin-centre${layingOff ? " is-laying-off" : ""}`}>
          <Piles view={view} choices={choices} send={send} live={live} small={!!layingOff} />
          {layingOff && (
            <section className="gin-reveal" aria-label={`${seatName(names, layingOff.knocker!)}'s melds`}>
              <p className="gin-eyebrow">
                {seatName(names, layingOff.knocker!)} knocked · deadwood {layingOff.seats[layingOff.knocker!]?.deadwood_points ?? 0}
              </p>
              {layingOff.seats[layingOff.knocker!]?.revealed && (
                <SeatCards seat={layingOff.seats[layingOff.knocker!]!} knockCard={layingOff.knock_card} faceDownKnock />
              )}
            </section>
          )}
        </div>

        <ActionBar view={view} choices={choices} send={send} live={live} canAct={canAct} line={line} status={status} notice={!!notice} />

        <MyHand view={view} choices={choices} send={send} live={live} canAct={canAct}
          onLocked={() => setNotice("You can't discard the card you just took.")} />
        <MySeat view={view} name={seatName(names, me)} dealer={dealer === me} choices={choices} canAct={canAct} />
      </div>

      <aside className="gin-rail">
        <ScorePanel view={view} names={names} hand={hand} dealer={dealer} target={view.tally?.target ?? view.deal?.target_score ?? target}
          over={!!conceded || !!view.result}
          onReopen={conceded ? (concededClosed ? () => setConcededClosed(false) : undefined)
            : finished && !showSummary ? reopenSummary : undefined} />
        {rulesMarkdown !== undefined && <button type="button" className="gin-btn gin-howto" aria-haspopup="dialog" onClick={() => setRulesOpen(true)}>How to play</button>}
        {side}
      </aside>

      {showSummary && (
        <GinSummary view={view} names={names} onClose={closeSummary} autoFocus={mode === "live"}
          actions={view.result ? matchEnd : undefined} />
      )}
      {showConceded && <GinConceded view={view} outcome={conceded!} names={names} onClose={() => setConcededClosed(true)} autoFocus={mode === "live"} actions={matchEnd} />}
      {rulesOpen && (
        <div className="gin-scrim">
          <section role="dialog" aria-modal="false" aria-label="How to play" className="gin-summary gin-rules-panel">
            <header className="gin-sum-head"><h2 className="gin-sum-title">How to play</h2></header>
            <div className="gin-sum-body"><GinRules markdown={rulesMarkdown} /></div>
            <footer className="gin-sum-foot">
              <button type="button" className="gin-btn" data-kind="primary" autoFocus onClick={() => setRulesOpen(false)}>Close</button>
            </footer>
          </section>
        </div>
      )}
    </div>
  );
}

type Send = (c: Choice | null) => (() => void) | undefined;

function Backs({ count, className }: { count: number; className: string }) {
  const n = Math.min(count, 11);
  return (
    <div className={className} aria-hidden="true">
      {Array.from({ length: n }, (_, i) => (
        <span key={i} className="gin-back" style={{ "--i": i - (n - 1) / 2 } as CSSProperties}>
          <CardBackFace decorative />
        </span>
      ))}
    </div>
  );
}

function SeatChips({ dealer, deciding }: { dealer: boolean; deciding: boolean }) {
  return (
    <>
      {dealer && <span className="gin-chip" data-chip="dealer" title="Dealer">Dealer</span>}
      {deciding && <span className="gin-chip" data-chip="turn">To play</span>}
    </>
  );
}

function OpponentSeat({ view, seat, name, dealer }: { view: View; seat: number; name: string; dealer: boolean }) {
  const count = handZone(view, seat)?.count ?? 0;
  return (
    <section className="gin-seat gin-seat-them" aria-label={`${name}'s hand`}>
      <div className="gin-seat-bar">
        <strong className="gin-seat-name">{name}</strong>
        <span className="gin-seat-score"><b className="num">{counter(view, seat, "score")}</b> pts</span>
        <span className="gin-seat-meta">{count} {count === 1 ? "card" : "cards"}</span>
        <SeatChips dealer={dealer} deciding={view.decision_maker === seat && !view.result} />
      </div>
      <div role="img" aria-label={`${count} face-down ${count === 1 ? "card" : "cards"}`}>
        <Backs count={count} className="gin-fan-them" />
      </div>
    </section>
  );
}

function Piles({ view, choices, send, live, small }: { view: View; choices: GinChoices; send: Send; live: boolean; small: boolean }) {
  const stock = tableZone(view, "stock");
  const discard = tableZone(view, "discard");
  const pile = discard?.cards ?? [];
  const top = pile.at(-1);
  const under = pile.slice(-3, -1);
  const [showAll, setShowAll] = useState(false);
  const takeUpcard = view.phase === "offer-upcard";
  const drawStock = send(choices.stock);
  const takeTop = send(choices.discardPile);
  const stockCount = stock?.count ?? 0;
  return (
    <div className={`gin-piles${small ? " is-small" : ""}`}>
      <div className="gin-pile">
        {drawStock ? (
          <button type="button" className="gin-pile-slot gin-stock is-legal" onClick={drawStock} aria-label={`Draw from the stock (${stockCount} cards)`}>
            <StockStack count={stockCount} />
            <span className="gin-pile-cue" aria-hidden="true">Draw</span>
          </button>
        ) : (
          <div className="gin-pile-slot gin-stock" role="img" aria-label={`Stock, ${stockCount} cards`}>
            <StockStack count={stockCount} />
          </div>
        )}
        <span className="gin-pile-label">Stock <b className="num">{stockCount}</b></span>
      </div>

      <div className="gin-pile">
        <div className="gin-discard">
          {under.map((c, i) => (
            <span key={c.handle} className="gin-under" style={{ "--u": under.length - i } as CSSProperties}>
              <PlayingCard id={c.id} decorative />
            </span>
          ))}
          {top ? (
            takeTop ? (
              <button type="button" key={top.handle} className="gin-pile-slot gin-top is-legal" onClick={takeTop}
                aria-label={`${takeUpcard ? "Take the upcard" : "Take"}, ${cardName(top.id)}`}>
                <PlayingCard id={top.id} decorative />
                <span className="gin-pile-cue" aria-hidden="true">Take</span>
              </button>
            ) : (
              <span key={top.handle} className="gin-pile-slot gin-top">
                <PlayingCard id={top.id} />
              </span>
            )
          ) : (
            <span className="gin-pile-slot gin-empty" aria-label="Discard pile, empty" role="img" />
          )}
        </div>
        <span className="gin-pile-label">
          Discards <b className="num">{discard?.count ?? 0}</b>
          {pile.length > 1 && (
            <button type="button" className="gin-link" aria-expanded={showAll} onClick={() => setShowAll((v) => !v)}>
              {showAll ? "Hide" : "View all"}
            </button>
          )}
        </span>
        {showAll && pile.length > 1 && (
          <div className="gin-discard-all" role="list" aria-label="Discard pile, oldest first">
            {pile.map((c) => <span key={c.handle} role="listitem" className="gin-mini"><PlayingCard id={c.id} /></span>)}
          </div>
        )}
      </div>
    </div>
  );
}

function StockStack({ count }: { count: number }) {
  if (count === 0) return <span className="gin-empty" />;
  const layers = Math.min(3, count);
  return (
    <span className="gin-stack">
      {Array.from({ length: layers }, (_, i) => (
        <span key={i} className="gin-stack-card" style={{ "--d": layers - 1 - i } as CSSProperties}><CardBackFace decorative /></span>
      ))}
    </span>
  );
}

function ActionBar({ view, choices, send, live, canAct, line, status, notice }: {
  view: View; choices: GinChoices; send: Send; live: boolean; canAct: boolean; line: string; status?: string; notice: boolean;
}) {
  const gin = useMemo(() => {
    if (!choices.knock && view.phase !== "knock-discard") return null;
    const after = deadwoodAfter(view, choices.select.keys());
    const values = [...after.values()];
    return values.length ? Math.min(...values) : null;
  }, [view, choices]);
  const mine = canAct;
  return (
    <div className="gin-bar" data-turn={view.result ? "over" : view.decision_maker === view.viewer ? "me" : "them"} data-live={mine ? "" : undefined}>
      <p className="gin-status" role="status" data-notice={notice ? "" : undefined}>
        <span className="gin-dot" aria-hidden="true" />
        <span>{line}{status && !notice ? <span className="gin-status-extra"> · {status}</span> : null}</span>
      </p>
      <div className="gin-actions">
        {mine && choices.discardPile && view.phase === "offer-upcard" && (
          <button type="button" className="gin-btn" data-kind="primary" disabled={!live} onClick={send(choices.discardPile)}>Take upcard</button>
        )}
        {mine && choices.pass && <button type="button" className="gin-btn" disabled={!live} onClick={send(choices.pass)}>Pass</button>}
        {mine && choices.knock && (
          <button type="button" className="gin-btn gin-knock" data-kind="knock" data-gin={gin === 0 ? "" : undefined} disabled={!live} onClick={send(choices.knock)}>
            {gin === 0 ? "Gin" : "Knock"}
            {gin !== null && gin > 0 && <small>{gin} deadwood</small>}
          </button>
        )}
        {mine && choices.cancel && <button type="button" className="gin-btn" disabled={!live} onClick={send(choices.cancel)}>Cancel knock</button>}
        {mine && choices.done && (
          <button type="button" className="gin-btn" data-kind="primary" disabled={!live} onClick={send(choices.done)}>Done</button>
        )}
      </div>
    </div>
  );
}

function MyHand({ view, choices, send, live, canAct, onLocked }: { view: View; choices: GinChoices; send: Send; live: boolean; canAct: boolean; onLocked: () => void }) {
  const groups = handGroups(view);
  const phase = view.phase;
  const picking = canAct && (phase === "discard" || phase === "knock-discard" || phase === "lay-off");
  const hints = useMemo(() => (canAct && (phase === "discard" || phase === "knock-discard") ? deadwoodAfter(view, choices.select.keys()) : null),
    [view, choices, canAct, phase]);
  const verb = phase === "lay-off" ? "Lay off" : phase === "knock-discard" ? "Knock with" : "Discard";
  const deadwood = view.melds?.deadwood_points;
  return (
    <section className="gin-hand" aria-label="Your hand" data-picking={picking ? "" : undefined}>
      {groups.map((g, gi) => (
        <div key={g.kind + gi} className="gin-group" data-kind={g.kind} style={{ "--n": g.cards.length } as CSSProperties}>
          <span className="gin-group-label">{KIND_LABEL[g.kind]}{g.kind === "deadwood" && deadwood !== undefined ? <b className="num"> {deadwood}</b> : null}</span>
          <div className="gin-group-cards">
            {g.cards.map((c) => (
              <HandCard key={c.handle} card={c} pick={picking ? send(choices.select.get(c.handle) ?? null) : undefined}
                state={!picking ? "idle" : choices.select.has(c.handle) ? "legal" : phase === "discard" ? "locked" : "dim"}
                verb={verb} hint={hints?.get(c.handle)} showHint={phase === "knock-discard"} live={live} onLocked={onLocked} />
            ))}
          </div>
        </div>
      ))}
    </section>
  );
}

function HandCard({ card, pick, state, verb, hint, showHint, live, onLocked }: {
  card: CardView; pick?: () => void; state: "idle" | "legal" | "locked" | "dim"; verb: string; hint?: number; showHint: boolean; live: boolean; onLocked: () => void;
}) {
  const name = cardName(card.id);
  const after = hint === undefined ? "" : `, deadwood after: ${hint}`;
  const inner = (
    <>
      <PlayingCard id={card.id} decorative />
      {state === "locked" && <span className="gin-tag">Just taken</span>}
      {showHint && state === "legal" && hint !== undefined && <span className="gin-tag" data-tag={hint === 0 ? "gin" : "hint"}>{hint === 0 ? "Gin" : hint}</span>}
    </>
  );
  if (pick && state === "legal") {
    return (
      <button type="button" className="gin-card" data-state={state} onClick={pick} disabled={!live}
        aria-label={`${verb} ${name}${after}`} title={hint === undefined ? undefined : `Deadwood after: ${hint}`}>
        {inner}
      </button>
    );
  }
  if (state === "locked") {
    return (
      <button type="button" className="gin-card" data-state={state} aria-disabled="true" onClick={onLocked}
        aria-label={`${name}, just taken from the discard pile: discard another card`}>
        {inner}
      </button>
    );
  }
  return (
    <span className="gin-card" data-state={state} role="img" aria-label={name}>
      {inner}
    </span>
  );
}

function MySeat({ view, name, dealer, choices, canAct }: { view: View; name: string; dealer: boolean; choices: GinChoices; canAct: boolean }) {
  const seat = view.viewer;
  const deadwood = view.melds?.deadwood_points;
  // With eleven cards in hand the count includes the card still to go: say so, and show the best it can be after the discard.
  const discarding = canAct && (view.phase === "discard" || view.phase === "knock-discard");
  const best = useMemo(() => {
    if (!discarding) return null;
    const values = [...deadwoodAfter(view, choices.select.keys()).values()];
    return values.length ? Math.min(...values) : null;
  }, [view, choices, discarding]);
  return (
    <div className="gin-seat-bar gin-seat-me">
      <strong className="gin-seat-name">{name}</strong>
      <span className="gin-seat-score"><b className="num">{counter(view, seat, "score")}</b> pts</span>
      {deadwood !== undefined && (best !== null
        ? <span className="gin-deadwood" data-low={best <= 10 ? "" : undefined}>Deadwood <b className="num">{deadwood}</b> before discard
            <span className="gin-deadwood-after"> · best <b className="num">{best}</b> after</span></span>
        : <span className="gin-deadwood" data-low={deadwood <= 10 ? "" : undefined}>Deadwood <b className="num">{deadwood}</b></span>)}
      <SeatChips dealer={dealer} deciding={view.decision_maker === seat && !view.result} />
    </div>
  );
}

function ScorePanel({ view, names, hand, dealer, target, over, onReopen }: {
  view: View; names?: readonly string[]; hand: number; dealer: number | null; target: number; over: boolean; onReopen?: () => void;
}) {
  const seats = [view.viewer, ...view.players.map((p) => p.seat).filter((s) => s !== view.viewer)];
  return (
    <section className="gin-score" aria-label="Match score">
      <header>
        <h2 className="gin-eyebrow">{over ? "Match over" : `Hand ${hand}`}</h2>
        <span className="gin-score-target">First to {target}</span>
      </header>
      <ol>
        {seats.map((s) => {
          const score = counter(view, s, "score");
          const won = counter(view, s, "hands-won");
          return (
            <li key={s} data-side={s === view.viewer ? "me" : "them"}>
              <div className="gin-score-row">
                <span className="gin-score-name">{seatName(names, s)}{dealer === s && <span className="gin-chip" data-chip="dealer">Dealer</span>}</span>
                <b className="gin-score-num num">{score}</b>
              </div>
              <span className="gin-score-track" aria-hidden="true"><span style={{ width: `${Math.min(100, (score / target) * 100)}%` }} /></span>
              <span className="gin-score-meta">{won} {won === 1 ? "hand" : "hands"} won</span>
            </li>
          );
        })}
      </ol>
      {onReopen && <button type="button" className="gin-link" onClick={onReopen}>{over ? "Show final score" : `Show hand ${view.round?.hand ?? ""} summary`}</button>}
    </section>
  );
}

/** Three sleeves for the pass-and-play handover screen: no card is shown while the device changes hands. */
export function GinHandover() {
  return <Backs count={3} className="gin-handover" />;
}
