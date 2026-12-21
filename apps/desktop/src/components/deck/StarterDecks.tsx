import { useEffect, useRef, useState } from "react";
import type { DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { formatRules } from "../../lib/formats.ts";
import type { StarterDeck, StarterFormat } from "../../lib/starters.ts";
import { CardFace } from "../CardFace.tsx";
import { DeckViewer } from "../DeckViewer.tsx";
import { Button } from "../Ui.tsx";

export interface StarterView { format?: string; all: boolean }

/** The game's starter decks as Leader pictures. Picking one shows its cards; nothing is saved from here. */
export function StarterDecks({ pack, rules, formats, view, onView, searching, matches, own, onEditCopy }: {
  pack: PackInfo;
  /** The game's rules before a format is applied. */
  rules: DeckRulesInfo;
  formats: StarterFormat[];
  /** Kept by the page, so it survives a visit to the deck builder. */
  view: StarterView;
  onView(view: StarterView): void;
  searching: boolean;
  matches(deck: LocalDeck): boolean;
  /** The player's decks, to compare against one with the same Leader. */
  own: LocalDeck[];
  onEditCopy(deck: LocalDeck, format: string): void;
}) {
  const [viewing, setViewing] = useState<StarterDeck | null>(null);
  const grid = useRef<HTMLUListElement>(null);
  const current = formats.find((f) => f.id === view.format) ?? formats[0]!;
  const all = searching || view.all;
  const found = (f: StarterFormat) => f.all.filter(({ deck }) => matches(deck));
  const shown = searching ? found(current) : view.all ? current.all : current.featured;
  const elsewhere = searching && !shown.length ? formats.find((f) => f !== current && found(f).length) : undefined;
  useEffect(() => { if (grid.current) grid.current.scrollTop = 0; }, [current.id, view.all]);

  return <section className="starter-decks" aria-labelledby="starter-title">
    <div className="library-head">
      <div>
        <h2 id="starter-title">Starter decks</h2>
        <p className="gym-sub">Ready to play. Pick a deck to see the cards.</p>
      </div>
      {formats.length > 1 && <div role="group" aria-label="Starter deck format" className="starter-switch">
        {formats.map((f) => <button key={f.id} type="button" aria-pressed={f === current}
          onClick={() => onView({ format: f.id, all: false })}>{f.name}</button>)}
      </div>}
    </div>
    {shown.length > 0 ? <ul ref={grid} role="list" aria-label={`${current.name} starter decks`} className="starter-grid" data-all={all || undefined}>
      {shown.map((starter) => <li key={starter.deck.id}>
        <button type="button" className="starter-tile" title={starter.deck.name} aria-haspopup="dialog"
          aria-label={`View ${starter.leader.name}, ${starter.code}`} onClick={() => setViewing(starter)}>
          <span className="starter-art"><CardFace pack={pack} info={starter.leader} size="fill" hideText /></span>
          <strong>{starter.leader.name}</strong>
          <span className="starter-code">{starter.code}<span aria-hidden="true">→</span></span>
        </button>
      </li>)}
    </ul> : <div className="studio-empty" role="status">
      <p>{searching ? `No ${current.name} starter decks match your search.` : `No starter decks are allowed in ${current.name} right now.`}</p>
      {elsewhere && <Button onClick={() => onView({ format: elsewhere.id, all: false })}>See matches in {elsewhere.name}</Button>}
    </div>}
    {!searching && current.all.length > current.featured.length && <button type="button" className="starter-more" aria-expanded={view.all}
      onClick={() => onView({ format: current.id, all: !view.all })}>
      {view.all ? "Show fewer" : `Browse all ${current.all.length} ${current.name} decks`} <span aria-hidden="true">{view.all ? "↑" : "↓"}</span>
    </button>}
    {viewing && <DeckViewer pack={pack} deck={viewing.deck} rules={formatRules(pack, rules, current.id)} formatLabel={current.name}
      others={own} readyMade onClose={() => setViewing(null)}
      onEditCopy={() => { setViewing(null); onEditCopy(viewing.deck, current.id); }} />}
  </section>;
}
