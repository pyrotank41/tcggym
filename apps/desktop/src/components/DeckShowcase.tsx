import { useCallback, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { CardInfo, DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { useServices, useSettings } from "../app/context.tsx";
import { cardRules } from "../lib/cards.ts";
import { inferredRules, shortDeckName } from "../lib/decks.ts";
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
 * The whole deck on one screen, for talking through it or recording it: one big card beside every stack. Nothing here
 * changes the deck.
 */
export function DeckShowcase({ pack, deck, rules: given, onClose }: {
  pack: PackInfo;
  deck: LocalDeck;
  /** Undefined while loading: the pack's own kinds say which card leads. */
  rules?: DeckRulesInfo;
  onClose: () => void;
}) {
  const { settings } = useServices();
  const camera = useSettings((s) => s.cameraSpace);
  const rules = useMemo(() => given ?? inferredRules(pack), [given, pack]);
  const cards = useMemo(() => showcaseCards(deck, new Map(pack.cards.map((c): [string, CardInfo] => [c.id, c])), rules), [deck, pack, rules]);
  const total = cards.reduce((n, c) => n + (c.leader ? 0 : c.count), 0);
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
    // Focus the first stack rather than a button, so the arrow keys work at once.
    stage.current?.querySelector<HTMLElement>("button[tabindex='0']")?.focus();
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

  const keys = (e: KeyboardEvent) => {
    // Escape closes this view only, not a page or popup underneath.
    if (e.key === "Escape") { e.nativeEvent.stopPropagation(); return; }
    if (!KEYS.includes(e.key) || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    const next = stepStack(places, at, e.key);
    setPicked(cards[next]?.id ?? null);
    stage.current?.querySelectorAll<HTMLElement>("button")[next]?.focus();
  };

  return <dialog ref={dialog} className="showcase" aria-labelledby={titleId} onKeyDown={keys} onClose={onClose}
    onPointerMove={(e) => {
      // A pointer that rests where a stack happens to appear hasn't chosen it.
      const spot = `${e.clientX},${e.clientY}`;
      const moved = pointer.current !== null && pointer.current !== spot;
      pointer.current = spot;
      const id = moved && (e.target as Element).closest<HTMLElement>("[data-card]")?.dataset.card;
      if (id) setPicked(id);
    }}>
    <div className="showcase-big">
      {cards.map((c, i) => <section key={c.id} hidden={i !== at} aria-label={`Big card: ${c.card?.name ?? c.id}`}>
        <CardFace info={c.card} id={c.id} pack={pack} size="fill" />
        {c.card?.text && <p className="sr-only">{cardRules(c.card)}</p>}
      </section>)}
    </div>
    <div className="showcase-deck">
      <header className="showcase-head">
        <h2 id={titleId}>{shortDeckName(deck.name)}</h2>
        <p>{total} cards</p>
        <div className="showcase-controls">
          <button type="button" aria-pressed={camera} title="Keep the lower right corner free for a camera picture"
            onClick={() => settings.getState().set({ cameraSpace: !camera })}>Camera space</button>
          <button type="button" onClick={() => dialog.current?.close()}>Close</button>
        </div>
      </header>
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
    {camera && <div className="showcase-camera" aria-hidden="true">Your camera goes here</div>}
  </dialog>;
}
