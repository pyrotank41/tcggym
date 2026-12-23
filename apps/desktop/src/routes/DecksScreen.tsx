import "./deck-studio.css";
import { formatGroups, formatRules, shortFormat, useFormat } from "../lib/formats.ts";
import { localId } from "../lib/localId.ts";
import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { useLocation, useNavigate } from "@tanstack/react-router";
import type { CardInfo, DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { useProfile, useServices } from "../app/context.tsx";
import { CardFace } from "../components/CardFace.tsx";
import { CardTile, DeckRow, type BanMark } from "../components/deck/CardTile.tsx";
import { FilterBar } from "../components/deck/FilterBar.tsx";
import { copyText } from "../lib/clipboard.ts";
import { DeckShowcase } from "../components/DeckShowcase.tsx";
import { DeckTile } from "../components/deck/DeckTile.tsx";
import { ImportDeckSheet } from "../components/deck/ImportDeck.tsx";
import { PreviewPanel } from "../components/Preview.tsx";
import { PackInfoScreen } from "./PackInfoScreen.tsx";
import { Button, ErrorNote, Page } from "../components/Ui.tsx";
import {
  DECK_NAME_MAX, DEFAULT_FILTERS, addBlockReason, deckCards, savedNameProblem, unusedDeckName, deckProgress, deckWarnings, exportDeck, filterCards, isPlayable, parseDeck, setOf, shortDeckName, sortDeckEntries, swapLeader, withFixed,
  type Filters,
} from "../lib/decks.ts";
import { includedDecks } from "../lib/includedDecks.ts";
import { EMPTY_DECKS, field, FormatNotes, useDeckRules, useSelectedPack } from "./GameHub.tsx";

declare module "@tanstack/react-router" {
  /** Open this deck in the builder, or a copy of it if it came with the game. */
  interface HistoryState { editDeck?: { id: string; format?: string } }
}

/** "Standard", as the play screens call it. */
const formatTitle = (pack: PackInfo, id?: string | null) => pack.formats?.find((f) => f.id === id)?.name?.replace(/ Regulation/, "");
const BATCH = 60;
/** The library grid's columns (deck-tile.css). */
const COLUMNS = 4;
const makeId = () => `local-${localId()}`;
const distinct = (values: string[]) => [...new Set(values.filter(Boolean))].sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
const list = (names: string[]) => names.length > 4 ? `${names.slice(0, 4).join(", ")} and ${names.length - 4} more` : names.join(", ");

function Curve({ deck, byId, rules }: { deck: LocalDeck; byId: Map<string, CardInfo>; rules: DeckRulesInfo }) {
  const cost = new Map<number, number>();
  const kinds = new Map<string, number>();
  const fixed = new Set(rules.fixed_cards.map(([id]) => id));
  for (const [id, count] of deck.cards) {
    const card = byId.get(id);
    if (!card) continue;
    kinds.set(card.kind, (kinds.get(card.kind) ?? 0) + count);
    if (card.kind !== rules.leader_kind && !fixed.has(id) && card.stats.cost !== undefined) cost.set(card.stats.cost, (cost.get(card.stats.cost) ?? 0) + count);
  }
  const bins = [...cost.entries()].sort(([a], [b]) => a - b);
  const peak = Math.max(1, ...cost.values());
  return <>
    {bins.length > 0 && <figure aria-label="Cost curve" className="my-3">
      <figcaption className="mb-1 text-sm font-semibold">Cost curve</figcaption>
      <ul className="deck-curve">{bins.map(([x, n]) => <li key={x} aria-label={`Cost ${x}, ${n} cards`}><span>{n}</span><i style={{ height: `${Math.max(6, n / peak * 42)}px` }} /><span>{x}</span></li>)}</ul>
    </figure>}
    <ul aria-label="Counts by kind" className="mb-3 flex flex-wrap gap-2 text-xs">{[...kinds.entries()].sort().map(([kind, n]) => <li key={kind} className="rounded bg-surface2 px-2 py-1 capitalize">{kind} · {n}</li>)}</ul>
  </>;
}

const deckKey = (deck: LocalDeck) => JSON.stringify([deck.id, deck.name.trim(), deck.cards]);

function Editor({ pack, rules, format, initial, back, requestLeave, onDirty }: { pack: PackInfo; rules: DeckRulesInfo; format?: string; initial: LocalDeck; back(): void; requestLeave(): void; onDirty(dirty: boolean): void }) {
  const { client, profile } = useServices();
  const [draft, setDraft] = useState(initial);
  const [saved, setSaved] = useState(false);
  const baseline = useRef(deckKey(initial));
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<"delete" | "clear" | null>(null);
  const [transfer, setTransfer] = useState<"import" | "export" | null>(null);
  const [text, setText] = useState("");
  const [shown, setShown] = useState(BATCH);
  const [drawer, setDrawer] = useState(false);
  const [preview, setPreview] = useState<CardInfo | null>(null);
  const [previewOpen, setPreviewOpen] = useState(false);
  const [choosingLeader, setChoosingLeader] = useState(false);
  const [large, setLarge] = useState(false);
  const [analysis, setAnalysis] = useState(false);
  const [showing, setShowing] = useState(false);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [onlyFormat, setOnlyFormat] = useState(true);
  const [filters, setFilters] = useState<Filters>({ ...DEFAULT_FILTERS, colors: pack.cards.find((c) => c.kind === rules.leader_kind && initial.cards.some(([id]) => id === c.id))?.colors ?? [] });
  const [checked, setChecked] = useState<{ draft: LocalDeck; error: string | null } | null>(null);
  const catalogRef = useRef<HTMLDivElement>(null);
  const deferred = useDeferredValue(filters);
  const byId = useMemo(() => new Map(pack.cards.map((card) => [card.id, card])), [pack]);
  const banMark = (id: string): BanMark | undefined => {
    if (rules.banned.includes(id)) return { label: "Banned", description: "Banned in this format." };
    const reason = rules.block_errors?.[id];
    if (reason) return { label: "Block", description: reason };
    const partners = (rules.banned_pairs ?? []).flatMap(([a, b]) => a === id ? [b] : b === id ? [a] : []);
    if (partners.length === 0) return undefined;
    const names = partners.map((other) => byId.get(other)?.name ?? other);
    return { label: "Banned pair", description: `Cannot be in the same deck as ${names.join(", ")}.` };
  };
  const leader = draft.cards.map(([id]) => byId.get(id)).find((card) => card?.kind === rules.leader_kind && card);
  const leaderPicker = !!rules.leader_kind && (!leader || choosingLeader);
  useEffect(() => {
    if (catalogRef.current) catalogRef.current.scrollTop = 0;
    setFiltersOpen(false);
    setPreview(null);
  }, [leaderPicker]);
  const fixed = useMemo(() => new Set(rules.fixed_cards.map(([id]) => id)), [rules]);
  const savedDecks = useProfile(s => s.decks[pack.game]) ?? EMPTY_DECKS;
  const nameProblem = savedNameProblem(draft.name, savedDecks, draft.id);
  const warnings = useMemo(() => deckWarnings(pack, rules, draft), [pack, rules, draft]);
  const progress = useMemo(() => deckProgress(pack, rules, draft, byId), [pack, rules, draft, byId]);
  const copies = useMemo(() => new Map(draft.cards), [draft]);
  useEffect(() => {
    if (warnings.length || !client.validateDeck) return;
    let live = true;
    const timer = setTimeout(() => {
      void client.validateDeck!(pack.pack_id, nameProblem ? { ...draft, name: "Deck" } : draft, format).then(
        () => { if (live) setChecked({ draft, error: null }); },
        (e: unknown) => { if (live) setChecked({ draft, error: e instanceof Error ? e.message : String(e) }); },
      );
    }, 220);
    return () => { live = false; clearTimeout(timer); };
  }, [client, pack, draft, warnings, nameProblem, format]);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), 6000);
    return () => clearTimeout(timer);
  }, [notice]);
  useEffect(() => { onDirty(deckKey(draft) !== baseline.current); }, [draft, onDirty]);
  useEffect(() => {
    if (!drawer || previewOpen || transfer) return;
    const close = (e: KeyboardEvent) => { if (e.key === "Escape") setDrawer(false); };
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, [drawer, previewOpen, transfer]);
  useEffect(() => {
    if (!previewOpen) return;
    const close = (e: KeyboardEvent) => { if (e.key === "Escape") setPreviewOpen(false); };
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, [previewOpen]);
  const visibleCards = useMemo(() => deckCards(pack.cards).filter((card) => !fixed.has(card.id) && (leaderPicker ? card.kind === rules.leader_kind : card.kind !== rules.leader_kind)), [pack, fixed, leaderPicker, rules]);
  // The engine supplies block errors for this format, including rotation and release status.
  // Pair conflicts, colour and copy limits depend on the draft and do not exclude a card.
  const outside = useMemo(() => new Set([...rules.banned, ...Object.keys(rules.block_errors ?? {})]), [rules]);
  const formatName = pack.formats?.find(f => f.id === (format ?? rules.official_format))?.name || "this format";
  const { results, outsideCount } = useMemo(() => {
    const hide = onlyFormat && !deferred.search.trim();
    const pool = hide ? visibleCards.filter(card => !outside.has(card.id)) : visibleCards;
    const results = filterCards(pool, deferred, rules);
    const outsideCount = hide ? 0 : results.reduce((n, card) => n + Number(outside.has(card.id)), 0);
    return { results, outsideCount };
  }, [visibleCards, deferred, rules, onlyFormat, outside]);
  const metadata = useMemo(() => ({
    colors: distinct(pack.cards.flatMap((card) => card.colors)),
    kinds: distinct(visibleCards.map((card) => card.kind)),
    sets: distinct(pack.cards.map((card) => setOf(card, rules))),
    rarities: distinct(pack.cards.flatMap((card) => card.rarity ? [card.rarity] : [])),
    counters: distinct(pack.cards.map((card) => String(card.stats.counter ?? 0))),
    costs: [...new Set(visibleCards.flatMap((card) => card.stats.cost === undefined ? [] : [card.stats.cost]))],
  }), [pack, rules, visibleCards]);
  useEffect(() => {
    if (catalogRef.current) catalogRef.current.scrollTop = 0;
  }, [deferred, onlyFormat, format]);
  const shownCards = results.slice(0, shown);
  // Continuous scrolling: grow the list as the pane nears its end, and fill a tall pane that is not scrollable yet.
  const more = () => setShown((n) => Math.min(results.length, n + BATCH));
  useEffect(() => {
    const el = catalogRef.current;
    if (shown < results.length && el && el.clientHeight && el.scrollHeight - el.clientHeight < 300) more();
  });
  const change = <K extends keyof Filters>(key: K, value: Filters[K]) => {
    setFilters((prior) => ({ ...prior, [key]: value }));
    setShown(BATCH);
  };
  const resetFilters = () => { setFilters({ ...DEFAULT_FILTERS }); setShown(BATCH); };
  const selectLeader = (card: CardInfo) => {
    setSaved(false);
    const { cards, removed } = swapLeader(draft, card, rules, byId);
    setDraft({ ...draft, cards });
    setChoosingLeader(false);
    setFilters({ ...DEFAULT_FILTERS, colors: card.colors });
    setShown(BATCH);
    setNotice(removed.length
      ? `Leader is now ${card.name}. Removed ${removed.length} ${removed.length === 1 ? "card" : "cards"} outside its colours: ${list(removed)}.`
      : `Leader is now ${card.name}.${card.colors.length ? " The pool shows its colours." : ""}`);
  };
  const add = (card: CardInfo) => {
    setAnalysis(false);
    const reason = addBlockReason(pack, rules, draft, card, byId);
    if (reason) return setNotice(reason);
    if (card.kind === rules.leader_kind) return selectLeader(card);
    setSaved(false);
    const counts = new Map(draft.cards);
    counts.set(card.id, (counts.get(card.id) ?? 0) + 1);
    setNotice(null);
    setDraft({ ...draft, cards: [...counts] });
  };
  const remove = (card: CardInfo) => {
    setSaved(false);
    const counts = new Map(draft.cards);
    const next = (counts.get(card.id) ?? 0) - 1;
    if (next > 0) counts.set(card.id, next);
    else counts.delete(card.id);
    setNotice(null);
    setDraft({ ...draft, cards: [...counts] });
  };
  const clearDeck = () => {
    setDraft({ ...draft, cards: withFixed(leader ? [[leader.id, 1]] : [], rules) });
    setConfirm(null);
    setSaved(false);
    setNotice(leader ? "Deck cleared. The Leader stays." : "Deck cleared.");
  };
  const save = () => {
    if (nameProblem) { setError(nameProblem); return; }
    const next = { ...draft, name: draft.name.trim() };
    profile.getState().putDeck(pack.game, next);
    baseline.current = deckKey(next);
    onDirty(false);
    setError(null);
    setSaved(true);
  };
  const importText = () => {
    try {
      const cards = withFixed(parseDeck(text, pack.cards, rules.fixed_cards), rules);
      if (cards.some(([id]) => !isPlayable(byId.get(id)!))) throw new Error("The list includes cards that need engine support.");
      const picked = cards.map(([id]) => byId.get(id)).find((card) => card?.kind === rules.leader_kind);
      setDraft({ ...draft, cards });
      setFilters({ ...DEFAULT_FILTERS, colors: picked?.colors ?? [] });
      setShown(BATCH);
      setChoosingLeader(false);
      setPreview(null);
      setTransfer(null);
      setAnalysis(false);
      setNotice(null);
      setSaved(false);
      setError(null);
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
  };
  const setPreviewed = (card: CardInfo, open = false) => { setPreview(card); if (open) setPreviewOpen(true); };
  const inspected = preview ?? leader ?? shownCards[0];
  const details = preview && <>
    <PreviewPanel stacked card={{ info: preview }} pack={pack} />
    {!isPlayable(preview) && <p className="mt-2 wrap-anywhere text-sm text-bad">Needs engine support{preview.support.missing.length ? ` · ${preview.support.missing.join(", ")}` : "."}</p>}
  </>;
  const engineWarning = checked?.draft === draft ? checked.error : null;
  const legality = [...warnings, ...(engineWarning ? [engineWarning] : [])];
  const entries = sortDeckEntries(draft.cards.filter(([id]) => !fixed.has(id) && byId.get(id)?.kind !== rules.leader_kind), byId, rules);
  const counter = `${progress.current} / ${progress.target}`;
  return <>
    <div className={`deck-workspace deck-studio ${drawer ? "deck-drawer-open" : ""}`}>
      <aside className="deck-hover-preview">
        {inspected ? <>
          <PreviewPanel key={inspected.id} stacked card={{ info: inspected }} pack={pack} />
          {!isPlayable(inspected) && <p className="text-sm text-bad">Needs engine support</p>}
          <Button onClick={() => setPreviewed(inspected, true)}>Enlarge card</Button>
        </> : <PreviewPanel card={null} pack={pack} />}
      </aside>
      <section className="deck-catalog" data-filters-open={filtersOpen} aria-label="Card pool pane">
        <div className="studio-heading">
          <h2>{leaderPicker ? "Choose a Leader" : "Card pool"}</h2>
          <button type="button" className="deck-filter-toggle" aria-expanded={filtersOpen} onClick={() => setFiltersOpen(!filtersOpen)}>{filtersOpen ? "Hide filters" : `Filters · ${results.length}`}</button>
          {choosingLeader && leader && <Button onClick={() => { setChoosingLeader(false); setFilters({ ...DEFAULT_FILTERS, colors: leader.colors }); setShown(BATCH); }}>Keep Leader</Button>}
          <label className="filter-chip studio-format-filter">
            <input type="checkbox" checked={onlyFormat} onChange={e => { setOnlyFormat(e.target.checked); setShown(BATCH); }} />
            Only cards for this format
          </label>
          <button className="studio-zoom" type="button" aria-pressed={large} onClick={() => setLarge(!large)}>
            <svg width="16" height="16" viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
              <circle cx="8" cy="8" r="6" /><path d="M12 12l6 6M5 8h6" />{!large && <path d="M8 5v6" />}
            </svg>Large cards
          </button>
        </div>
        <FilterBar filters={filters} change={change} reset={resetFilters} meta={metadata} leaderPicker={leaderPicker} count={results.length} outsideCount={outsideCount} />
        <div className="studio-pool" ref={catalogRef} data-large={large}
          onScroll={(e) => { const el = e.currentTarget; if (el.scrollHeight - el.scrollTop - el.clientHeight < 500 && shown < results.length) more(); }}>
        {!results.length && <div className="studio-empty"><p>No cards match these filters.</p><Button onClick={() => { resetFilters(); setOnlyFormat(false); }}>Show all cards</Button></div>}
        <ul className={`card-grid ${leaderPicker ? "deck-leaders" : ""}`} aria-label="Card pool">
          {shownCards.map((card) => <li key={card.id}><CardTile card={card} pack={pack} ban={banMark(card.id)} inDeck={copies.get(card.id)}
            action={isPlayable(card) ? leaderPicker ? "Choose" : "Add" : "Preview"}
            outsideFormat={outside.has(card.id) ? formatName : undefined}
            blocked={addBlockReason(pack, rules, draft, card, byId)}
            onPick={isPlayable(card) ? () => add(card) : undefined} onPreview={setPreviewed} /></li>)}
        </ul>
        {shown < results.length && <p className="my-3 text-center text-sm text-muted">Scroll for more…</p>}
        </div>
        <p className="studio-hint">{leaderPicker ? "Choose a Leader to filter by colour." : "Click to add a copy."} Right-click or hold to inspect.</p>
      </section>
      <aside className="deck-side" aria-label="Your deck pane">
        <div className="studio-build">
          <div className="deck-head">
            <h2>Your deck</h2>
            <p className={`deck-counter ${progress.complete ? "deck-counter-ok" : ""}`} aria-label={`${progress.current} of ${progress.target} cards`}>{counter}</p>
            <span className={`deck-badge ${progress.complete ? "deck-badge-ok" : ""}`}>{progress.complete ? "Complete" : "Incomplete"}</span>
            <button type="button" className="deck-drawer-close" onClick={() => setDrawer(false)}>Close deck</button>
            <button type="button" className="deck-drawer-back" onClick={requestLeave}>Leave builder</button>
          </div>
          <div className="studio-track"><span style={{ width: `${Math.min(100, 100 * progress.current / Math.max(1, progress.target))}%` }} /></div>
          <div className="studio-save">
            <label><span className="sr-only">Deck name</span><input className={field} maxLength={DECK_NAME_MAX} value={draft.name} aria-invalid={nameProblem ? true : undefined} aria-describedby="deck-name-hint"
            onChange={(e) => { setDraft({ ...draft, name: e.target.value.replace(/[\u0000-\u001f\u007f-\u009f]/g, "") }); setSaved(false); }} /></label>
            <Button kind="primary" disabled={!!nameProblem} onClick={save}>Save deck</Button>
          </div>
          <p id="deck-name-hint" className={`text-xs ${nameProblem ? "text-bad" : "text-muted"}`}><span role="status">{nameProblem ?? (saved ? "Deck saved" : deckKey(draft) !== baseline.current ? "Unsaved changes" : "Deck name")}</span> <span>{[...draft.name].length} / {DECK_NAME_MAX}</span></p>
          {confirm === "clear" && <div className="mt-3 flex flex-wrap items-center gap-2"><p>Remove every card{leader ? " except the Leader" : ""}?</p><Button kind="danger" onClick={clearDeck}>Clear deck now</Button><Button onClick={() => setConfirm(null)}>Cancel</Button></div>}

          {rules.leader_kind && <div className="deck-leader" aria-label="Leader">
            {leader ? <>
              <button type="button" className="deck-leader-card" aria-label={`Preview Leader ${leader.name}`} onMouseEnter={() => setPreviewed(leader)} onClick={() => setPreviewed(leader, true)}><CardFace pack={pack} info={leader} size="fill" hideText /></button>
              <div className="deck-leader-text"><small>Leader</small><b>{leader.name}</b><small>{leader.id}{leader.colors.length ? ` · ${leader.colors.join(" / ")}` : ""}</small></div>
              <Button onClick={() => { setChoosingLeader(true); setFilters({ ...DEFAULT_FILTERS }); setShown(BATCH); setDrawer(false); }}>Change Leader</Button>
            </> : <p className="text-sm text-muted">No Leader yet. Choose one from the pool.</p>}
          </div>}
          <div className="studio-tabs">
            <button type="button" aria-pressed={!analysis} onClick={() => setAnalysis(false)}>Cards ({entries.length})</button>
            <button type="button" aria-pressed={analysis} onClick={() => setAnalysis(true)}>Cost curve</button>
            <button type="button" onClick={() => setConfirm("clear")}>Clear deck</button>
          </div>
          <div className="studio-list">
          {analysis ? <>
            <Curve deck={draft} byId={byId} rules={rules} />
            {!entries.length && <p className="studio-empty">Add cards to see the cost curve.</p>}
          </> : <>
          <ul className="deck-rows" aria-label="Deck cards">
            {entries.map(({ card, count }) => <DeckRow key={card.id} card={card} count={count} ban={banMark(card.id)}
              canAdd={addBlockReason(pack, rules, draft, card, byId) === null} onAdd={() => add(card)} onRemove={() => remove(card)} onPreview={setPreviewed} />)}
          </ul>
          {entries.length === 0 && <p className="text-sm text-muted">Click a card in the pool to add it. Click a row here to remove one copy.</p>}
          </>}
          </div>
          <div className="studio-check">
          <p className={legality.length ? "text-sm font-semibold text-bad" : "text-sm font-semibold text-good"} role="status">
            {legality.length ? "Deck warnings" : client.validateDeck && checked?.draft !== draft ? "Checking deck…" : "Legal deck"}
          </p>
          {legality.length > 0 && <ul className="my-2 list-disc pl-4 text-sm text-muted">{legality.map((warning) => <li className="wrap-anywhere" key={warning}>{warning}</li>)}</ul>}
          </div>
          <div className="studio-tools">
            <Button aria-haspopup="dialog" disabled={!leader && !entries.length} onClick={() => setShowing(true)}>Show whole deck</Button>
            <Button onClick={async () => { setNotice(await copyText(exportDeck(draft, rules.fixed_cards, leader?.id)) ? "Deck copied. Paste it into OPTCG Sim or a deck site." : "Couldn't reach the clipboard. Use Export text and copy the list."); }}>Copy deck</Button>
            <Button onClick={() => { setTransfer("import"); setText(""); setError(null); }}>Import text</Button>
            <Button onClick={() => { setTransfer("export"); setText(exportDeck(draft, rules.fixed_cards, leader?.id)); setError(null); }}>Export text</Button>
            <Button onClick={() => { const copy = { ...draft, id: makeId(), name: unusedDeckName([...draft.name].slice(0, 73).join("") + " (copy)", savedDecks) }; profile.getState().putDeck(pack.game, copy); baseline.current = deckKey(copy); setDraft(copy); setSaved(true); }}>Duplicate</Button>
            <Button onClick={() => setConfirm("delete")}>Delete</Button>
          </div>
          {confirm === "delete" && <div className="mt-3 flex flex-wrap items-center gap-2"><p>Delete this deck?</p><Button kind="danger" onClick={() => { profile.getState().removeDeck(pack.game, draft.id); back(); }}>Delete deck</Button><Button autoFocus onClick={() => setConfirm(null)}>Cancel</Button></div>}
          {transfer && <div className="deck-modal"><section className="deck-modal-inner" role="dialog" aria-label={transfer === "import" ? "Import text" : "Export text"} onKeyDown={(event) => { if (event.key === "Escape") { setTransfer(null); setError(null); } }}>
            {transfer === "import" && <p className="mb-2 text-sm text-muted">Use one line per card, for example 4xOP99-001. Lists from OPTCG Sim and deck sites work. Import replaces the current list.</p>}
            <label className="block text-sm">{transfer === "import" ? "Paste deck list" : "Deck list"}<textarea className={field} rows={6} value={text} readOnly={transfer === "export"} autoFocus onFocus={(e) => { if (transfer === "export") e.target.select(); }} onChange={(e) => setText(e.target.value)} /></label>
            <div className="mt-2 flex flex-wrap gap-2">
              {transfer === "import" && <Button kind="primary" onClick={importText}>Import deck</Button>}
              {transfer === "export" && <Button onClick={async () => { try { await navigator.clipboard.writeText(text); setTransfer(null); setError(null); setNotice("Deck list copied."); } catch { setError("Select and copy the deck text."); } }}>Copy list</Button>}
              <Button onClick={() => { setTransfer(null); setError(null); }}>Close</Button>
            </div>
            <ErrorNote message={error} />
          </section></div>}
          {!transfer && <ErrorNote message={error} />}
        </div>
      </aside>
    </div>
    <button type="button" className={`deck-fab ${progress.complete ? "deck-fab-ok" : ""}`} onClick={() => setDrawer(true)}>Deck {counter}</button>
    {notice && <p role="status" className="deck-toast">{notice}</p>}
    {showing && <DeckShowcase pack={pack} deck={draft} rules={rules} formatLabel={formatTitle(pack, format ?? rules.official_format)} others={savedDecks} onClose={() => setShowing(false)} />}
    {previewOpen && details && <div className="deck-modal" onClick={() => setPreviewOpen(false)}>
      <section role="dialog" aria-modal="true" aria-label="Large card preview" className="deck-modal-inner studio-expanded" onKeyDown={(e) => { if (e.key === "Escape") setPreviewOpen(false); }} onClick={(e) => e.stopPropagation()}>
        <div className="mb-2 flex justify-end"><Button autoFocus onClick={() => setPreviewOpen(false)}>Close preview</Button></div>{details}
      </section>
    </div>}
  </>;
}

export function DecksScreen() {
  const pack = useSelectedPack();
  const nav = useNavigate();
  const loaded = useDeckRules(pack);
  const { choices, format, choose } = useFormat(pack);
  const rules = useMemo(() => loaded?.rules && pack
    ? { ...loaded, rules: formatRules(pack, loaded.rules, format ?? loaded.rules.official_format ?? undefined) } : loaded, [loaded, pack, format]);
  const decks = useProfile((s) => pack ? s.decks[pack.game] ?? EMPTY_DECKS : EMPTY_DECKS);
  const formatLabel = pack ? formatTitle(pack, format ?? rules?.rules?.official_format) : undefined;
  const included = useMemo(() => pack && loaded?.rules ? includedDecks(pack, loaded.rules, format) : [], [pack, loaded, format]);
  // The format switch: the usual formats, plus another one if the builder was left in it.
  const groups = formatGroups(pack);
  const formats = [...groups.main, ...groups.all.filter((c) => c.id === format && !groups.main.includes(c))];
  // "(...)" notes on included names are shown once below the list; a "[CODE]" product code is shown on each deck.
  const notes = new Set(included.map(({ name }) => name.slice(shortDeckName(name).length).trim()).filter((note) => note.startsWith("(")));
  const storageError = useProfile((s) => s.storageError);
  const [query, setQuery] = useState("");
  const [editing, setEditing] = useState<LocalDeck | null>(null);
  const [dirty, setDirty] = useState(false);
  const [asking, setAsking] = useState(false);
  const [importing, setImporting] = useState(false);
  const [imported, setImported] = useState<string | null>(null);
  const [browsingCards, setBrowsingCards] = useState(false);
  const [showing, setShowing] = useState<{ deck: LocalDeck; readyMade: boolean } | null>(null);
  const [all, setAll] = useState(false);
  const leave = () => {
    setQuery(""); setEditing(null); setDirty(false); setAsking(false);
  };
  const requestLeave = () => dirty ? setAsking(true) : leave();
  useEffect(() => {
    if (!asking) return;
    const close = (e: KeyboardEvent) => { if (e.key === "Escape") setAsking(false); };
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, [asking]);
  const catalog = useMemo(() => new Map(pack?.cards.map((card) => [card.id, card])), [pack]);
  const captain = (deck: LocalDeck) => deck.cards.map(([id]) => catalog.get(id)).find((card) => card && card.kind === rules?.rules?.leader_kind);
  const matches = (deck: LocalDeck) => {
    const leader = captain(deck);
    const title = [deck.name, leader?.name, leader?.id, ...(leader?.colors ?? [])].join(" ").toLowerCase();
    return query.trim().toLowerCase().split(/\s+/).every((term) => title.includes(term));
  };
  /** Opens the builder on a deck, or on a new copy of one that came with the game. */
  const edit = (deck: LocalDeck, readyMade: boolean, inFormat?: string) => {
    if (inFormat) choose(inFormat);
    setShowing(null);
    setEditing(readyMade ? { id: makeId(), name: unusedDeckName(shortDeckName(deck.name), decks), cards: deck.cards.map(([id, count]) => [id, count]) } : deck);
  };
  // "Edit" in a deck opened elsewhere leads here once.
  const asked = useLocation({ select: (l) => l.state.editDeck });
  const answered = useRef<typeof asked>(undefined);
  useEffect(() => {
    if (!asked || answered.current === asked || !pack || !rules?.rules) return;
    answered.current = asked;
    const own = decks.find((d) => d.id === asked.id);
    const deck = own ?? pack.decks.find((d) => d.id === asked.id);
    if (deck) edit(deck, !own, asked.format);
    void nav({ to: "/hub", search: { tab: "decks" }, replace: true });
  });
  const searching = !!query.trim();
  const own = decks.filter(matches);
  // Own decks are always all there. The included ones fill their last row and one more, until asked for the rest.
  const room = own.length ? COLUMNS + (COLUMNS - own.length % COLUMNS) % COLUMNS : COLUMNS * 2;
  const found = included.filter(matches);
  const shown = all || searching ? found : found.slice(0, room);
  return <Page title={browsingCards ? "Browse cards" : editing ? "Deck builder" : "Decks"}>
    <ErrorNote message={rules?.error ?? (storageError ? "Local storage is unavailable. Changes will last until you close this window." : null)} />
    {editing && <div className="deck-builder-bar">
      {choices.length > 0 && <label className="deck-format-field flex items-center gap-3 text-sm">Format
        <select className={field} value={format} onChange={e => choose(e.target.value)}>
          {choices.map(c => <option key={c.id} value={c.id}>{c.label}</option>)}
        </select>
      </label>}
      {pack && <FormatNotes pack={pack} format={format} />}
      <Button onClick={requestLeave}>Back to decks</Button>
    </div>}
    {asking && <div className="deck-modal deck-confirm" onClick={() => setAsking(false)}>
      <section role="alertdialog" aria-modal="true" aria-label="Unsaved changes" className="deck-modal-inner" onClick={(e) => e.stopPropagation()}>
        <p className="mb-3 font-semibold">This deck has unsaved changes. Leave without saving?</p>
        <div className="flex flex-wrap gap-2"><Button kind="danger" onClick={leave}>Leave without saving</Button><Button autoFocus onClick={() => setAsking(false)}>Keep editing</Button></div>
      </section>
    </div>}
    {!pack ? <p className="text-muted">Choose a game to build a deck.</p> : browsingCards ? <PackInfoScreen compact onBack={() => setBrowsingCards(false)} /> : !rules?.rules ? (rules?.error ? null : <p role="status" className="text-muted">Loading deck rules…</p>) : editing ?
      <Editor format={format} pack={pack} rules={rules.rules} initial={editing} back={leave} requestLeave={requestLeave} onDirty={setDirty} /> : <>
        <div className="library-head">
          <input type="search" className={field} aria-label="Find decks" placeholder="Search decks" value={query} onChange={(e) => setQuery(e.target.value)} />
          {formats.length > 1 && <div role="group" aria-label="Format" className="library-formats">
            {formats.map((c) => <button key={c.id} type="button" aria-pressed={c.id === format} onClick={() => choose(c.id)}>{shortFormat(c.label)}</button>)}
          </div>}
          <div className="library-tools">
            <button type="button" className="library-link" onClick={() => setBrowsingCards(true)}>Browse cards</button>
            <Button onClick={() => { setImported(null); setImporting(true); }}>Import deck</Button>
            <Button kind="primary" onClick={() => setEditing({ id: makeId(), name: unusedDeckName("New deck", decks), cards: [...rules.rules!.fixed_cards] })}>New deck</Button>
          </div>
        </div>
        {imported && <p role="status" className="text-sm text-good">Saved {imported} to your decks.</p>}
        {importing && <ImportDeckSheet pack={pack} rules={rules.rules!} onClose={() => setImporting(false)}
          onSaved={(deck) => { setImporting(false); setQuery(""); setImported(deck.name); }} />}
        {searching && !own.length && !found.length && <div className="studio-empty" role="status"><p>No decks match your search.</p><Button onClick={() => setQuery("")}>Clear search</Button></div>}
        {!decks.length && !searching && <p className="gym-sub">{included.length ? "Pick a deck to see its cards, and edit a copy to make it yours. Or start with New deck or Import deck." : "No decks yet. Start with New deck or Import deck."}</p>}
        {own.length + shown.length > 0 && <ul role="list" aria-label="Decks" className="deck-tiles">
          {own.map((deck) => <DeckTile key={deck.id} deck={deck} pack={pack} rules={rules.rules!} byId={catalog} onOpen={() => setShowing({ deck, readyMade: false })} />)}
          {shown.map((deck) => <DeckTile key={deck.id} deck={deck} pack={pack} rules={rules.rules!} byId={catalog} readyMade onOpen={() => setShowing({ deck, readyMade: true })} />)}
        </ul>}
        {!searching && included.length > room && <button type="button" className="library-more" aria-expanded={all} onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show ${included.length - room} more decks`} <span aria-hidden="true">{all ? "↑" : "↓"}</span>
        </button>}
        {shown.length > 0 && [...notes].map((note) => <p key={note} className="mt-3 text-sm text-muted">{note.replace(/^\(|\)$/g, "")}</p>)}
        {showing && <DeckShowcase pack={pack} deck={showing.deck} readyMade={showing.readyMade} rules={rules.rules} formatLabel={formatLabel} others={decks}
          onClose={() => setShowing(null)} onEdit={() => edit(showing.deck, showing.readyMade)} />}
      </>}
  </Page>;
}
