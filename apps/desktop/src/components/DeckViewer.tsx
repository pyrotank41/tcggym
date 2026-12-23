import { useMemo, useState } from "react";
import type { DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { Sheet } from "./Sheet.tsx";
import { Button } from "./Ui.tsx";
import { LeaderMark } from "./LeaderMark.tsx";
import { CardReader } from "./Preview.tsx";
import { CardFace } from "./CardFace.tsx";
import { DeckShowcase } from "./DeckShowcase.tsx";
import { deckWarnings, exportDeck, leaderOf, shortDeckName, unusedDeckName, sortDeckEntries } from "../lib/decks.ts";
import { localId } from "../lib/localId.ts";
import { useServices } from "../app/context.tsx";
import { copyText } from "../lib/clipboard.ts";
import "./deck-viewer.css";

const totals = (deck: LocalDeck) => {
  const m = new Map<string, number>();
  for (const [id, n] of deck.cards) m.set(id, (m.get(id) ?? 0) + n);
  return m;
};

/** Card count changes from `other` to `deck`: positive = this deck has more. Sorted by card id, zero changes omitted. */
export function deckDifference(deck: LocalDeck, other: LocalDeck): { id: string; change: number }[] {
  const a = totals(deck);
  const b = totals(other);
  return [...new Set([...a.keys(), ...b.keys()])].sort()
    .map((id) => ({ id, change: (a.get(id) ?? 0) - (b.get(id) ?? 0) }))
    .filter((d) => d.change !== 0);
}

export function DeckViewer({ pack, deck, rules, formatLabel, others, readyMade, onClose, onUse, onEdit, onEditCopy }: {
  pack: PackInfo;
  deck: LocalDeck;
  /** Format-applied rules (already passed through formatRules); undefined while loading. */
  rules?: DeckRulesInfo;
  /** e.g. "Standard Regulation"; shown in the allowed line. */
  formatLabel?: string;
  /** Other decks the player may see (their own + ready-made) to compare against the same leader. */
  others: LocalDeck[];
  /** True for a ready-made deck: no "Edit in Decks" button; "Copy to your decks" instead. */
  readyMade?: boolean;
  onClose: () => void;
  onUse?: () => void;
  onEdit?: () => void;
  /** Ready-made decks only: open an unsaved copy in the deck builder, replacing "Copy to your decks". */
  onEditCopy?: () => void;
}) {
  const { profile } = useServices();
  const [reading, setReading] = useState<string | null>(null);
  const [showing, setShowing] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [manual, setManual] = useState<string | null>(null);
  const byId = useMemo(() => new Map(pack.cards.map((c) => [c.id, c])), [pack]);
  const leader = rules ? leaderOf(deck, byId, rules) : undefined;
  // Like the deck builder's counter: the Leader and cards the rules add themselves are not part of the total.
  const fixed = new Set(rules?.fixed_cards.map(([id]) => id));
  const count = deck.cards.reduce((sum, [id, n]) => sum + (id === leader?.id || fixed.has(id) ? 0 : n), 0);
  const warnings = useMemo(() => (rules ? deckWarnings(pack, rules, deck) : []), [pack, rules, deck]);
  const tiles = rules
    ? sortDeckEntries(deck.cards, byId, rules).map(({ card, count: n }) => ({ id: card.id, n }))
    : deck.cards.map(([id, n]) => ({ id, n }));
  const unknown = rules ? deck.cards.filter(([id]) => !byId.has(id)).map(([id, n]) => ({ id, n })) : [];
  const shown = [...tiles.filter((t) => byId.has(t.id)), ...(rules ? unknown : tiles.filter((t) => !byId.has(t.id)))];
  const leaderId = leader?.id;
  const other = rules && leaderId ? others.find((o) => o.id !== deck.id && leaderOf(o, byId, rules)?.id === leaderId) : undefined;
  const diff = other ? deckDifference(deck, other) : [];
  const nameOf = (id: string) => byId.get(id)?.name ?? id;
  const diffText = diff.map((d) => `${d.change > 0 ? "+" : "−"}${Math.abs(d.change)} ${nameOf(d.id)}`).join(", ");

  const copyDeck = async () => {
    if (!rules) return;
    const text = exportDeck(deck, rules.fixed_cards, leader?.id);
    if (await copyText(text)) { setManual(null); setStatus("Deck copied. Paste it into OPTCG Sim or a deck site."); }
    else { setManual(text); setStatus("Couldn't reach the clipboard. Select the list below and copy it."); }
  };
  const copyToMine = () => {
    const copy = { id: `local-${localId()}`, name: unusedDeckName(shortDeckName(deck.name), profile.getState().decks[pack.game] ?? []), cards: deck.cards };
    profile.getState().putDeck(pack.game, copy);
    setStatus(`Saved a copy as "${copy.name}" in your decks. Edit it in Decks.`);
  };

  return <Sheet wide className="deck-viewer" title={deck.name} onClose={onClose} actions={<>
    <Button disabled={!rules} onClick={() => void copyDeck()}>Copy deck</Button>
    <Button aria-haspopup="dialog" onClick={() => setShowing(true)}>Show whole deck</Button>
    {readyMade && (onEditCopy ? <Button kind="primary" onClick={onEditCopy}>Edit a copy</Button>
      : <Button onClick={copyToMine}>Copy to your decks</Button>)}
    {onEdit && !readyMade && <Button onClick={onEdit}>Edit in Decks</Button>}
    {onUse && <Button kind="primary" onClick={onUse}>Use this deck</Button>}
    <Button onClick={onClose}>Close</Button>
  </>}>
    {leader && pack.game === "onepiece" ? <button type="button" className="leader-mark" aria-label={`Inspect ${leader.name}`}
      aria-haspopup="dialog" onClick={() => setReading(leader.id)}>
      <CardFace info={leader} pack={pack} size="fill" />
    </button> : <LeaderMark pack={pack} card={leader} />}
    <p className="deck-viewer-top">
      {leader && <strong>Leader · {leader.name}</strong>}
      <span>{count} cards</span>
      {deck.edited ? <span>Edited {new Date(deck.edited).toLocaleDateString()}</span> : null}
    </p>
    {rules && <div data-testid="deck-viewer-legal" className={`deck-viewer-legal ${warnings.length ? "is-bad" : ""}`}>
      {warnings.length === 0 ? `Allowed in ${formatLabel ?? "this format"}` : <>
        Not allowed in {formatLabel ?? "this format"}
        <ul>{warnings.map((w, i) => <li key={i}>{w}</li>)}</ul>
      </>}
    </div>}
    {status && <p role="status" className="deck-viewer-diff">{status}</p>}
    {manual && <textarea aria-label="Deck list" className="hub-field" rows={4} readOnly value={manual} onFocus={(e) => e.target.select()} />}
    {other && <p data-testid="deck-viewer-diff" className="deck-viewer-diff">
      {diff.length === 0 ? `Same cards as ${other.name}` : `Compared with ${other.name}: This one has ${diffText}`}
    </p>}
    <ul className="deck-viewer-grid">
      {shown.filter(({ id }) => id !== leaderId).map(({ id, n }) => {
        const info = byId.get(id);
        return <li key={id} className="deck-viewer-tile"
          title={info ? `${info.name} (${id})\n${info.text ?? ""}` : id} aria-label={`${info?.name ?? id} ×${n}`}>
          <button type="button" disabled={!info} aria-label={`Inspect ${nameOf(id)}`} aria-haspopup="dialog" onClick={() => setReading(id)}>
            <CardFace info={info} id={id} pack={pack} size="fill" hideText />
            <span className="deck-viewer-count" aria-hidden="true">×{n}</span>
          </button>
        </li>;
      })}
    </ul>
    {reading && <CardReader pack={pack} reading={{ id: reading, info: byId.get(reading) }} onClose={() => setReading(null)} />}
    {showing && <DeckShowcase pack={pack} deck={deck} rules={rules} onClose={() => setShowing(false)} />}
  </Sheet>;
}
