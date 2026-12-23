import { useCallback, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { CardInfo, DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { useServices, useSettings } from "../app/context.tsx";
import { cardRules } from "../lib/cards.ts";
import { copyText } from "../lib/clipboard.ts";
import { deckDifference, deckProgress, deckWarnings, exportDeck, inferredRules, leaderOf, shortDeckName } from "../lib/decks.ts";
import { fitStacks, MAX_LAYERS, PEEK, showcaseCards, stepStack, type ShowcaseCard } from "../lib/showcase.ts";
import { CardFace, useCardArt } from "./CardFace.tsx";
import "./deck-showcase.css";

const copies = (n: number) => `${n} ${n === 1 ? "copy" : "copies"}`;
const KEYS = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"];
/** The part of the window kept free for a camera picture. */
const CAMERA = { width: 0.28, height: 0.38 };

/** Copies of one card, each peeking out above and to the right of the one in front. */
function Copies({ pack, item }: { pack: PackInfo; item: ShowcaseCard }) {
  const art = useCardArt(pack, item.id);
  const layers = Math.min(MAX_LAYERS, item.count);
  return <>
    {Array.from({ length: layers }, (_, i) => layers - 1 - i).map((back) =>
      <span key={back} className="showcase-copy" data-front={back === 0 || undefined} aria-hidden="true" style={{ translate: `calc(var(--peek) * ${back}) calc(var(--peek) * ${-back})` }}>
        <CardFace info={item.card} id={item.id} pack={pack} size="fill" hideText art={art} />
      </span>)}
    {item.count > MAX_LAYERS && <span className="showcase-count" aria-hidden="true">×{item.count}</span>}
  </>;
}

/**
 * The app's one deck view: the whole deck on one screen, for reading it, talking through it or recording it. One big
 * card stands beside every stack. The buttons and notes leave after a moment and come back at the top of the window,
 * except on an unfinished deck. Nothing here changes the deck.
 */
export function DeckShowcase({ pack, deck, rules: given, formatLabel, others = [], readyMade, onClose, onUse, onEdit }: {
  pack: PackInfo;
  deck: LocalDeck;
  /** Format-applied rules (already passed through formatRules). Undefined while loading: the pack's own kinds say which card leads. */
  rules?: DeckRulesInfo;
  /** e.g. "Standard Regulation"; shown in the allowed line. */
  formatLabel?: string;
  /** The player's decks, to compare against one with the same Leader. */
  others?: LocalDeck[];
  /** A deck that came with the game: editing makes a copy. */
  readyMade?: boolean;
  onClose: () => void;
  onUse?: () => void;
  onEdit?: () => void;
}) {
  const { settings } = useServices();
  const camera = useSettings((s) => s.cameraSpace);
  const rules = useMemo(() => given ?? inferredRules(pack), [given, pack]);
  const byId = useMemo(() => new Map(pack.cards.map((c): [string, CardInfo] => [c.id, c])), [pack]);
  const cards = useMemo(() => showcaseCards(deck, byId, rules), [deck, byId, rules]);
  const progress = given && deckProgress(pack, given, deck, byId);
  const unfinished = !!progress && !progress.complete;
  const warnings = useMemo(() => given ? deckWarnings(pack, given, deck) : [], [pack, given, deck]);
  const total = cards.reduce((n, c) => n + (c.leader ? 0 : c.count), 0);
  const leader = cards.find((c) => c.leader);
  const other = given && leader && others.find((o) => o.id !== deck.id && leaderOf(o, byId, given)?.id === leader.id);
  const changes = other ? deckDifference(deck, other).map((d) => ({ ...d, name: byId.get(d.id)?.name ?? d.id })) : [];
  // Two different cards can share a name: then the number tells them apart.
  const difference = changes.map((d) => `${d.change > 0 ? "+" : "−"}${Math.abs(d.change)} ${d.name}${changes.some((c) => c !== d && c.name === d.name) ? ` (${d.id})` : ""}`);
  const [status, setStatus] = useState<string | null>(null);
  const [manual, setManual] = useState<string | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const at = Math.max(0, cards.findIndex((c) => c.id === picked));
  const dialog = useRef<HTMLDialogElement>(null);
  const stage = useRef<HTMLUListElement>(null);
  const pointer = useRef<string | null>(null);
  const titleId = useId();
  const [size, setSize] = useState({ width: 0, height: 0, window: { width: 0, height: 0 }, right: 0, bottom: 0 });

  const measure = useCallback(() => {
    const [view, area] = [dialog.current?.getBoundingClientRect(), stage.current?.getBoundingClientRect()];
    if (view && area) setSize({ width: area.width, height: area.height, window: { width: view.width, height: view.height },
      right: view.right - area.right, bottom: view.bottom - area.bottom });
  }, []);
  useLayoutEffect(() => {
    const el = dialog.current!;
    if (!el.open) el.showModal();
    measure();
    // Focus the first stack rather than a button, so the arrow keys work at once. An empty deck offers its main button.
    (stage.current?.querySelector<HTMLElement>("button[tabindex='0']") ?? el.querySelector<HTMLElement>("[data-main]"))?.focus();
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(measure);
    watch.observe(stage.current!);
    return () => watch.disconnect();
  }, [measure]);

  const corner = useMemo(() => camera ? {
    width: size.window.width * CAMERA.width - size.right, height: size.window.height * CAMERA.height - size.bottom,
  } : undefined, [camera, size]);
  const layers = Math.max(1, ...cards.map((c) => c.count));
  const { card, places } = useMemo(() => fitStacks({
    width: size.width, height: size.height, count: cards.length, layers, corner, max: size.window.height * 0.3,
  }), [size, cards.length, layers, corner]);

  const copyDeck = async () => {
    const text = exportDeck(deck, rules.fixed_cards, leader?.id);
    if (await copyText(text)) { setManual(null); setStatus("Deck copied. Paste it into OPTCG Sim or a deck site."); }
    else { setManual(text); setStatus("Couldn't reach the clipboard. Select the list below and copy it."); }
  };
  const keys = (e: KeyboardEvent) => {
    // Escape closes this view only, not a page or popup underneath.
    if (e.key === "Escape") { e.nativeEvent.stopPropagation(); return; }
    if (!cards.length || !KEYS.includes(e.key) || e.altKey || e.ctrlKey || e.metaKey || e.target instanceof HTMLTextAreaElement) return;
    e.preventDefault();
    const next = stepStack(places, at, e.key);
    setPicked(cards[next]?.id ?? null);
    stage.current?.querySelectorAll<HTMLElement>("button")[next]?.focus();
  };
  const where = formatLabel ? ` in ${formatLabel}` : "";

  return <dialog ref={dialog} className="showcase" aria-labelledby={titleId} data-stay={unfinished || !!manual || undefined} onKeyDown={keys} onClose={onClose}
    onPointerMove={(e) => {
      // A pointer that rests where a stack happens to appear hasn't chosen it.
      const spot = `${e.clientX},${e.clientY}`;
      const moved = pointer.current !== null && pointer.current !== spot;
      pointer.current = spot;
      const id = moved && (e.target as Element).closest<HTMLElement>("[data-card]")?.dataset.card;
      if (id) setPicked(id);
    }}>
    <div className="showcase-side">
      <div className="showcase-big">
        {cards.map((c, i) => <section key={c.id} hidden={i !== at} aria-label={`Big card: ${c.card?.name ?? c.id}`}>
          <CardFace info={c.card} id={c.id} pack={pack} size="fill" />
          {c.card?.text && <p className="sr-only">{cardRules(c.card)}</p>}
        </section>)}
      </div>
      <div className="showcase-notes showcase-leaves">
        {status && <p role="status">{status}</p>}
        {manual && <textarea aria-label="Deck list" className="hub-field" rows={3} readOnly value={manual} onFocus={(e) => e.target.select()} />}
        {given && (warnings.length ? <div data-testid="deck-legal" className="showcase-bad">Not allowed{where}
          <ul>{warnings.map((w) => <li key={w}>{w}</li>)}</ul>
        </div> : <p data-testid="deck-legal">Allowed{where}</p>)}
        {other && <p data-testid="deck-difference">
          {difference.length ? `Compared with ${other.name}: ${difference.join(", ")}` : `Same cards as ${other.name}`}
        </p>}
      </div>
    </div>
    <div className="showcase-deck">
      <header className="showcase-head">
        <h2 id={titleId}>{readyMade ? shortDeckName(deck.name) : deck.name}</h2>
        <p>{progress && (progress.current < progress.minimum || progress.current > progress.target) ? `${progress.current} / ${progress.target}` : total} cards</p>
        <div className="showcase-controls showcase-leaves">
          <button type="button" aria-pressed={camera} title="Keep the lower right corner free for a camera picture"
            onClick={() => settings.getState().set({ cameraSpace: !camera })}>Camera space</button>
          <button type="button" disabled={!cards.length} onClick={() => void copyDeck()}>Copy deck</button>
          {onEdit && <button type="button" data-main={!onUse || undefined} onClick={onEdit}>{readyMade ? "Edit a copy" : "Edit"}</button>}
          {onUse && <button type="button" data-main onClick={onUse}>Use this deck</button>}
          <button type="button" onClick={() => dialog.current?.close()}>Close</button>
        </div>
      </header>
      {!cards.length && <p className="showcase-empty">This deck has no cards yet.</p>}
      <ul ref={stage} className="showcase-stage" aria-label="Cards in this deck"
        style={{ "--card": `${card}px`, "--peek": `${card * PEEK}px`, "--rise": Math.min(MAX_LAYERS, layers) - 1 } as React.CSSProperties}>
        {cards.map((c, i) => <li key={c.id} style={{ left: places[i]?.x, top: places[i]?.y }}>
          <button type="button" data-card={c.id} tabIndex={i === at ? 0 : -1} aria-current={i === at}
            aria-label={`${c.card?.name ?? c.id}, ${c.leader ? "Leader" : copies(c.count)}`} onClick={() => setPicked(c.id)}>
            <Copies pack={pack} item={c} />
          </button>
        </li>)}
      </ul>
    </div>
    {camera && <div className="showcase-camera showcase-leaves" aria-hidden="true">Your camera goes here</div>}
  </dialog>;
}
