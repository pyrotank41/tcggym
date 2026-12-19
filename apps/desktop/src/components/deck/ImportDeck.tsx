import { useMemo, useState } from "react";
import type { DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { useServices } from "../../app/context.tsx";
import { DECK_NAME_MAX, deckNameProblem, deckProgress, deckTextProblems, deckWarnings, isPlayable, leaderOf, readDeckText, sortDeckEntries, withFixed } from "../../lib/decks.ts";
import { formatChoices, formatRules } from "../../lib/formats.ts";
import { localId } from "../../lib/localId.ts";
import { Sheet } from "../Sheet.tsx";
import { Button } from "../Ui.tsx";
import "../deck-viewer.css";
import "./import-deck.css";

const short = (label: string) => label.replace(/ · Current$/, "");

/** Where a deck is allowed: every format the game offers, or the game's own rules when it has none. */
export function deckLegality(pack: PackInfo, rules: DeckRulesInfo, deck: LocalDeck) {
  const formats = formatChoices(pack);
  return formats.length
    ? formats.map((f) => ({ id: f.id, label: short(f.label), problems: deckWarnings(pack, formatRules(pack, rules, f.id), deck) }))
    : [{ id: "", label: "this game", problems: deckWarnings(pack, rules, deck) }];
}

/**
 * Import deck: paste a list in the community text format (OPTCG Sim, deck sites), see what was read, name it and save
 * it to your decks. Unknown cards and unreadable lines stop the import; a deck that isn't allowed in a format still
 * saves, and is greyed out there.
 */
export function ImportDeckSheet({ pack, rules, onClose, onSaved }: {
  pack: PackInfo;
  rules: DeckRulesInfo;
  onClose: () => void;
  onSaved: (deck: LocalDeck) => void;
}) {
  const { profile } = useServices();
  const [text, setText] = useState("");
  const [name, setName] = useState<string | null>(null);
  const byId = useMemo(() => new Map(pack.cards.map((card) => [card.id, card])), [pack]);
  const read = useMemo(() => text.trim() ? readDeckText(text, pack.cards, rules.fixed_cards) : null, [text, pack, rules]);
  const problems = read ? deckTextProblems(read) : [];
  const unplayable = read ? read.cards.map(([id]) => byId.get(id)!).filter((card) => !isPlayable(card)) : [];
  for (const card of unplayable) problems.push(`${card.name} (${card.id}) can't be played in TCGgym yet.`);
  const deck: LocalDeck | null = read && !problems.length ? { id: "import", name: "", cards: withFixed(read.cards, rules) } : null;
  const leader = deck ? leaderOf(deck, byId, rules) : undefined;
  const chosenName = name ?? read?.name ?? leader?.name ?? "Imported deck";
  const nameProblem = deckNameProblem(chosenName);
  const legality = deck ? deckLegality(pack, rules, deck) : [];
  const allowed = legality.filter((f) => !f.problems.length);
  const blocked = legality.filter((f) => f.problems.length);
  const progress = deck ? deckProgress(pack, rules, deck, byId) : null;
  const fixed = new Set(rules.fixed_cards.map(([id]) => id));
  const entries = deck ? sortDeckEntries(deck.cards.filter(([id]) => !fixed.has(id)), byId, rules) : [];
  const save = () => {
    if (!deck || nameProblem) return;
    const saved: LocalDeck = { id: `local-${localId()}`, name: chosenName.trim(), cards: deck.cards };
    profile.getState().putDeck(pack.game, saved);
    onSaved(saved);
  };

  return <Sheet title="Import deck" onClose={onClose} className="import-deck" actions={<>
    <Button onClick={onClose}>Cancel</Button>
    <Button kind="primary" disabled={!deck || !!nameProblem} onClick={save}>Save deck</Button>
  </>}>
    <p className="import-hint">Paste a deck list with one card per line, like <code>4xOP99-001</code>. Lists copied from OPTCG Sim and deck sites work.</p>
    <label className="import-field">Deck list
      <textarea className="hub-field" rows={8} value={text} spellCheck={false} placeholder={"1xOP99-001\n4xOP99-002\n…"}
        onChange={(e) => setText(e.target.value)} />
    </label>
    {problems.length > 0 && <div role="alert" className="import-problems">
      <strong>{problems.length === 1 ? "This list can't be imported yet:" : `This list can't be imported yet (${problems.length} problems):`}</strong>
      <ul>{problems.slice(0, 12).map((p) => <li key={p}>{p}</li>)}</ul>
      {problems.length > 12 && <p>…and {problems.length - 12} more.</p>}
    </div>}
    {deck && <section aria-label="Preview" className="import-preview">
      <p className="import-summary">
        <strong>{leader ? leader.name : "No Leader"}</strong>
        {progress && <span>{progress.current} / {progress.target} cards</span>}
      </p>
      <div data-testid="import-legal" className={`deck-viewer-legal ${allowed.length ? "" : "is-bad"}`}>
        {allowed.length > 0 && <p>Allowed in {allowed.map((f) => f.label).join(", ")}.</p>}
        {blocked.length > 0 && <ul>{blocked.map((f) => <li key={f.id}>Not allowed in {f.label}: {f.problems[0]}{f.problems.length > 1 ? ` (and ${f.problems.length - 1} more)` : ""}</li>)}</ul>}
        {blocked.length > 0 && <p className="import-note">You can still save it. It's greyed out where it isn't allowed.</p>}
      </div>
      {read!.renamed.length > 0 && <p className="import-note">Alternate art read as the regular card: {read!.renamed.map((r) => `${r.from} → ${r.to}`).join(", ")}.</p>}
      <ul aria-label="Cards read" className="import-cards">
        {entries.map(({ card, count }) => <li key={card.id}><b>{count}×</b> {card.name} <small>{card.id}</small></li>)}
      </ul>
      <label className="import-field">Deck name
        <input className="hub-field" maxLength={DECK_NAME_MAX} value={chosenName} aria-invalid={nameProblem ? true : undefined}
          onChange={(e) => setName(e.target.value.replace(/[\u0000-\u001f\u007f-\u009f]/g, ""))} />
      </label>
      {nameProblem && <p className="text-sm text-bad">{nameProblem}</p>}
    </section>}
  </Sheet>;
}

/** Copy text to the clipboard; false when the clipboard isn't available. */
export async function copyText(text: string) {
  try { await navigator.clipboard.writeText(text); return true; } catch { return false; }
}
