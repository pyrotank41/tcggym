import type { DonPayment } from "./DonPayment.tsx";
import { createPortal } from "react-dom";
import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { CardView, FinalZones, Choice, Handle, LayoutPlacement, LayoutSection, MoveView, PackInfo, PendingObs, PlayerView, View, ZoneView } from "@tcggym/engine-client";
import { useSettings } from "../app/context.tsx";
import { cardIndex, choiceKey, describeChoice, effectCostText, sameAttackTarget } from "../lib/choices.ts";
import { privateCardPrompt } from "../lib/cardSelection.ts";
import { cardRules, infoOf, resourceDeck, variantBonuses } from "../lib/cards.ts";
import { PAD, RATIO, behindParts, computeHalf, donSlots, fit1D, pageGeometry, unitParts, visualRect, type Rect, type ZoneGeom } from "../lib/board.ts";
import { SHARED_PLAYMAT, SHARED_HALF_PAD, SHARED_HAND_GAP, SHARED_HAND_LIFT, SHARED_MAT_GAP, sharedDonSlots, sharedPlaymatGeometry, widenDonRow } from "../lib/shared-playmat.ts";
import { counterBonuses, counterOutcome, handResponses } from "../lib/counters.ts";
import { boardRestedGift } from "../lib/reach.ts";
import type { PoolCardState } from "../stores/game.ts";
import { useCoarsePointer } from "../lib/viewport.ts";
import { TouchTapContext, type TouchTap } from "./Touch.tsx";
import { PreviewPanel, CardReader, type Previewed } from "./Preview.tsx";
import { DeckStock, SolidTable, useReducedMotion } from "./CardDepth.tsx";
import { Button } from "./Ui.tsx";
import { CardButton, type CardAction } from "./CardButton.tsx";
import { CardBack, CardFace } from "./CardFace.tsx";
import { FinalCards, TrashCards, type PileSelection } from "./FinalCards.tsx";
import { glassStyle } from "../lib/glass.ts";
import { TableBackdrop, useSolidSurfaces } from "./TableBackdrop.tsx";
import { useCardAnimations } from "./AnimationLayer.tsx";
import { useAttackArrow } from "./AttackArrow.tsx";

interface Props {
  payment?: DonPayment | null;
  view: View;
  pack: PackInfo;
  sharedPlaymat?: boolean;
  hoveredCard?: Previewed | null;
  /** Optional terminal projection, deliberately separate from the observation. */
  finalZones?: FinalZones[];
  opponentReveal?: FinalZones;
  replayOpponentHand?: readonly string[];
  mode?: "rewind" | "live" | "replay" | "finished";
  /** Absent: the table is shown read-only (replays, finished games). */
  onChoose?: ((c: Choice) => void) | undefined;
  onGiveRested?: ((cards: Handle[]) => void) | undefined;
  /** Give several pool cards to one unit in one go (the owner of the game sends the attaches in sequence). Without it the table sends them itself, one per new position. */
  onGiveMany?: ((first: Extract<Choice, { type: "attach" }>, then: PoolCardState[]) => void) | undefined;
  /** A request is running: nothing can be activated. */
  busy?: boolean;
  /** With a board layout: the turn line, shown in the narrow strip between the two halves. */
  turn?: ReactNode;
  /** With a board layout: the parts of the page that are not the board (log, preview, prompt, controls, session), placed where the layout's sidebars say. */
  slots?: Partial<Record<LayoutSection, ReactNode>>;
  /** The cards that changed zone in the step that produced this view (cosmetic: they glide to where they now are). */
  moves?: MoveView[] | undefined;
  blindPick?: { view: View; index: number } | null;
  /** The observation's pending queue: while it holds a battle, an arrow shows who attacks what (cosmetic). */
  pending?: PendingObs[] | undefined;
  /** The id of the format the game is played in, if known: a format with resource variants (the Double DON!!) gives every cost area
   *  its variant spot from the start. Unknown: a spot appears once a seat's variant is in view. */
  format?: string | undefined;
}

/** The page of a layout that lists no sidebars: nothing on the left, the usual parts on the right. */
const DEFAULT_SIDEBARS: { left: LayoutSection[]; right: LayoutSection[] } = { left: [], right: ["session", "preview", "log", "prompt", "controls"] };
/** Width of a face-down card of the opponent's hand in the left bar (px). */
const OPP_CARD_W = 20;
const DEFAULT_HALF = { w: 860, h: 380 };

/** One half of the board: measures itself (the geometry is computed from its size) and draws inside its padding. */
function Half({ label, className, dropProps, fixed, padding = PAD, children }: { label: string; className: string; dropProps?: object; /** `fit: natural`: the half's exact outer size (px). */ fixed?: { w: number; h: number } | undefined; padding?: number; children: (w: number, h: number) => ReactNode }) {
  const ref = useRef<HTMLElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  const isFixed = fixed !== undefined;
  useLayoutEffect(() => {
    if (isFixed) return;
    const el = ref.current;
    if (!el) return;
    const read = () => {
      const w = el.clientWidth;
      const h = el.clientHeight;
      if (w > 0 && h > 0) setSize((p) => (p && p.w === w && p.h === h ? p : { w, h }));
    };
    read();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, [isFixed]);
  // A fixed half includes its 1px border on each side, so it already has a known inner size.
  const inner = fixed ? { w: fixed.w - 2, h: fixed.h - 2 } : size ?? DEFAULT_HALF;
  const w = Math.max(40, inner.w - 2 * padding);
  const h = Math.max(40, inner.h - 2 * padding);
  return (
    <section ref={ref} aria-label={label} className={className} style={fixed ? { flex: "none", width: fixed.w, height: fixed.h } : undefined} {...dropProps}>
      <div className="half-inner" style={{ left: padding, top: padding, width: w, height: h }}>
        {children(w, h)}
      </div>
    </section>
  );
}

/** The width of an element, kept up to date (a fallback until it is measured, and in tests that have no layout). */
function useWidth(fallback: number) {
  const ref = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () => setW((p) => (el.clientWidth > 0 && el.clientWidth !== p ? el.clientWidth : p));
    read();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return { ref, width: w > 0 ? w : fallback };
}

/**
 * A hand as ONE row across its box: cards side by side with a small gap when they fit, overlapped like a cost area (the same
 * arithmetic as every other row: step = (width - card) / (n - 1)) when they do not, never smaller than readable until even the
 * most overlap cannot hold them. With `pop`, the card under the pointer (or with keyboard focus) comes up larger and on top.
 */
function HandRow({ count, cw, ch, pop, render, label, keyOf, anchorOf, openAt, scroll = false, fan, lift = 14, raised }: { count: number; cw: number; ch: number; pop: boolean; render: (i: number) => ReactNode; label: string; /** A stable key per card (its handle); hidden cards use their position. */ keyOf?: (i: number) => string | number; /** `data-anchor` of the un-scaled slot of card `i` (menus are placed from it). */ anchorOf?: (i: number) => string | undefined; /** The card whose menu is open stays popped. */ openAt?: (i: number) => boolean; /** A scrolling hand: cards never shrink below readable; when there are many the row scrolls sideways. */ scroll?: boolean; /** With `scroll`: the cards overlap by default so they fan out (the card steps by this share of its width at most). */ fan?: number; /** With `scroll`: room above the cards (for the title, and for a lifted card). */ lift?: number; /** Cards that stand above their neighbours (the ones a question asks for). */ raised?: (i: number) => boolean }) {
  const { ref, width } = useWidth(360);
  const f = scroll ? scrollFit(width - 2 * HAND_SCROLL_PAD, count, cw, fan) : fit1D(width, count, cw, 0, 0.92);
  const slots = Array.from({ length: count }, (_, i) => (
    // The slot never scales (menus and animations measure it); the card inside it does.
    <div
      key={keyOf ? keyOf(i) : i}
      className={`hand-slot ${pop && openAt?.(i) ? "is-open" : ""}`}
      data-hand-index={i}
      data-anchor={anchorOf?.(i)}
      style={{ left: i * f.pitch, width: cw * f.scale, height: ch * f.scale, zIndex: i + (raised?.(i) ? 1000 : 0), "--ox": `${count > 1 ? (i / (count - 1)) * 100 : 50}%` } as CSSProperties}
    >
      <div className={`hand-pop ${pop ? "can-pop" : ""}`}>{render(i)}</div>
    </div>
  ));
  if (scroll) {
    // A sideways scroller clips vertical overflow too. Extend only its paint
    // area over the mat and leave the pointer targets at their original size.
    const headroom = pop ? Math.ceil(ch * 0.18 + 20) : 0;
    const total = Math.ceil(cw + Math.max(0, count - 1) * f.pitch);
    return (
      <div ref={ref} className="hand-scroll" role="group" aria-label={label} data-hand-row="" data-scroll="" data-pitch={Math.round(f.pitch * 10) / 10} data-scale="1" style={{ height: ch + lift + headroom, marginTop: -headroom, paddingTop: headroom, paddingInline: HAND_SCROLL_PAD }}>
        <div className="hand-row" style={{ width: total, height: ch, margin: `${lift}px auto 0` }}>{slots}</div>
      </div>
    );
  }
  return (
    <div ref={ref} className="hand-row" role="group" aria-label={label} data-hand-row="" data-pitch={Math.round(f.pitch * 10) / 10} data-scale={Math.round(f.scale * 100) / 100} style={{ height: Math.round(ch * f.scale) }}>
      {slots}
    </div>
  );
}

/** Side room inside a scrolling hand, for a lifted card that grows a little past its slot. */
const HAND_SCROLL_PAD = 12;
/** A scrolling hand: cards touch with a small gap when they fit, overlap down to half a card as more come, and then the row scrolls. */
function scrollFit(avail: number, n: number, cw: number, fan?: number): { pitch: number; scale: number } {
  if (n <= 1) return { pitch: cw, scale: 1 };
  const most = fan !== undefined ? cw * fan : cw + 4;
  return { pitch: Math.min(most, Math.max(cw * 0.5, (avail - cw) / (n - 1))), scale: 1 };
}

function counterText(p: PlayerView, pack: PackInfo) {
  // A counter named max_<x> is shown as the limit of <x> ("mana 3/6"), not on its own line.
  const maxes = new Map(p.counters.filter((c) => c.name.startsWith("max_")).map((c) => [c.name.slice(4), c.value]));
  return p.counters
    .filter((c) => !(c.name.startsWith("max_") && p.counters.some((o) => o.name === c.name.slice(4))))
    .map((c) => ({ name: c.name, text: maxes.has(c.name) ? `${c.value}/${maxes.get(c.name)}` : String(c.value), max: pack.counters.find((x) => x.name === c.name)?.max }));
}

function Pile({ label, zone, pack, top, action }: { action?: CardAction | undefined; label: string; zone: ZoneView | undefined; pack: PackInfo; top?: boolean }) {
  const n = zone?.count ?? 0;
  const faceUp = zone?.face_up ?? [];
  const last = top && zone?.cards && zone.cards.length > 0 ? zone.cards[zone.cards.length - 1] : undefined;
  return (
    <div className="flex flex-col items-center gap-0.5" aria-label={`${label}: ${n} card${n === 1 ? "" : "s"}`} role="group">
      {last ? (
        <div className="relative">
          <CardButton info={infoOf(pack, last.id)} view={last} pack={pack} size="xs" action={action ?? null} />
        </div>
      ) : n > 0 && !top ? (
        <div role="img" aria-label={`${label} (face down)`} className="flex h-[56px] w-[40px] items-center justify-center rounded-md border-2 border-dashed border-accent bg-accent-soft text-sm font-bold text-ink">
          {n}
        </div>
      ) : (
        <div className="flex h-[56px] w-[40px] items-center justify-center rounded-md border-2 border-dashed border-line text-[10px] text-muted">empty</div>
      )}
      <span className="max-w-[64px] break-words text-center text-[10px] font-medium leading-tight text-muted">
        {label} <b className="text-ink">{n}</b>
      </span>
      {faceUp.length > 0 && (
        <ul className="flex flex-col items-center gap-1" aria-label={`${label}: face-up cards`}>
          {faceUp.map((f) => (
            <li key={f.card.handle} className="flex flex-col items-center">
              <CardButton info={infoOf(pack, f.card.id)} view={f.card} pack={pack} size="xs" />
              <span className="text-[10px] text-muted">face up, {f.pos === 0 ? "on top" : `${f.pos + 1}th from the top`}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** A small menu next to a card listing only the legal choices that card has (several targets, modes or ways to play). */
function Picker({ anchor, choices, view, pack, onPick, onClose, below }: { anchor: string; choices: Choice[]; view: View; pack: PackInfo; onPick: (c: Choice) => void; onClose: () => void; below?: boolean }) {
  const labels = choices.map((c) => describeChoice(c, view, pack));
  // Fixed next to the card it belongs to, so no scrolling or clipped box can hide it.
  const [at, setAt] = useState<CSSProperties>({ left: 0, top: 0, visibility: "hidden" });
  useLayoutEffect(() => {
    const el = document.querySelector(`[data-anchor="${anchor}"]`);
    const r = el?.getBoundingClientRect();
    if (!r || (r.width === 0 && r.height === 0)) {
      setAt({ left: 8, top: 8 });
      return;
    }
    const w = 208;
    const left = Math.max(4, Math.min(window.innerWidth - w - 4, r.left + r.width / 2 - w / 2));
    setAt(below ? { left, top: r.bottom + 4 } : { left, bottom: window.innerHeight - r.top + 4 });
  }, [anchor, below]);
  // Drawn on the document body: a card that is scaled (a popped hand card) would otherwise be the origin of this fixed box.
  return createPortal(
    <div role="menu" aria-label="Choose how" style={at} className="fixed z-[90] w-52 rounded-lg border-2 border-accent bg-surface p-1 shadow-xl">
      <ul>
        {choices.map((c, i) => {
          const dup = labels.filter((l) => l === labels[i]).length > 1;
          const way = "action" in c && dup ? ` (way ${c.action + 1})` : "";
          return (
            <li key={choiceKey(c)}>
              <button type="button" role="menuitem" onClick={() => onPick(c)} className="w-full rounded px-2 py-1 text-left text-xs hover:bg-accent-soft">
                {labels[i]}
                {way}
              </button>
            </li>
          );
        })}
      </ul>
      <button type="button" onClick={onClose} className="mt-0.5 w-full rounded px-2 py-0.5 text-left text-[11px] text-muted hover:bg-surface2">
        Cancel
      </button>
    </div>,
    document.body,
  );
}

export function Table({ view, payment, pack, finalZones, opponentReveal, replayOpponentHand, sharedPlaymat = false, hoveredCard, mode = "live", onChoose, onGiveRested, onGiveMany, busy, turn, slots, moves, blindPick, pending, format }: Props) {
  const final = mode !== "live" && finalZones?.length === 2 && view.players.length === 2 ? finalZones : undefined;
  const onlineFinal = mode === "finished" && !final && view.players.length === 2 ? opponentReveal : undefined;
  const revealedHand = final?.[1 - view.viewer]?.hand ?? onlineFinal?.hand ?? (mode === "replay" ? replayOpponentHand : undefined);
  const [trashSeat, setTrashSeat] = useState<number | null>(null);
  const [pile, setPile] = useState<PileSelection | null>(null);
  const [selected, setSelected] = useState<Handle | null>(null);
  const [picker, setPicker] = useState<{ anchor: string; choices: Choice[] } | null>(null);
  const [drag, setDrag] = useState<{ handle: Handle; from: "hand" | "field" | "pool" } | null>(null);
  // A card of the attach pool (your active resource, e.g. a DON) chosen to be given to a unit.
  // One or several (shift/cmd-click, or taps on a phone) of them can be chosen, to be given to one unit in one go.
  const [poolSel, setPoolSel] = useState<Handle[]>([]);
  // Touch: the chosen resources are waiting for a target (the card panel's "Give N ... to" was pressed).
  const [poolMode, setPoolMode] = useState(false);
  const pool = poolSel[0] ?? null;
  const setPool = (h: Handle | null) => {
    setPoolSel(h === null ? [] : [h]);
    setPoolMode(false);
  };
  // Resources still to give to `target` after the first one was fired: each waits for the new position, then takes a still-legal attach choice.
  const [batch, setBatch] = useState<{ target: Handle; left: number; order: Handle[] } | null>(null);
  const lastFired = useRef<View | null>(null);
  const [giveN, setGiveN] = useState(1);
  // Touch: the selected card, and the card held down for a large view.
  const coarse = useCoarsePointer();
  const [sel, setSel] = useState<Handle | null>(null);
  const [zoom, setZoom] = useState<Handle | null>(null);
  const [reading, setReading] = useState<Previewed | null>(null);
  const idx = useMemo(() => {
    const cards = cardIndex(view);
    if (sharedPlaymat) {
      for (const player of view.players) {
        if (player.seat === view.viewer) continue;
        const hand = player.zones.find((zone) => zone.name === pack.roles.hand);
        if (!hand) continue;
        for (const { card } of hand.face_up ?? []) cards.set(card.handle, { seat: player.seat, zone: hand.name, card });
      }
    }
    return cards;
  }, [view, pack.roles.hand, sharedPlaymat]);
  // Desktop inspection uses the same read-only dialog as touch. Only resolve a
  // handle from a visible card in this table against the current player's view.
  useEffect(() => {
    if (!pack.layout || coarse) return;
    const inspect = (event: KeyboardEvent | MouseEvent) => {
      if (document.querySelector("dialog[open]")) return;
      const keyboard = event instanceof KeyboardEvent;
      if (keyboard && (event.key.toLowerCase() !== "z" || event.repeat || event.metaKey || event.ctrlKey || event.altKey)) return;
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest("input,textarea,select,[contenteditable]")) return;
      const review = target?.closest<HTMLElement>("[data-review-id]") ??
        (keyboard ? pageEl.current?.querySelector<HTMLElement>("[data-review-id]:hover") : null);
      if (revealedHand && review?.dataset.reviewId && pageEl.current?.contains(review)) {
        event.preventDefault();
        const id = review.dataset.reviewId;
        setReading({ id, info: infoOf(pack, id) });
        return;
      }
      const cardElement = target?.closest("[data-card-handle]") ??
        (keyboard ? pageEl.current?.querySelector("[data-card-handle]:hover") : null);
      if (!cardElement || !pageEl.current?.contains(cardElement)) return;
      const at = idx.get(Number(cardElement.getAttribute("data-card-handle")));
      if (!at) return;
      event.preventDefault();
      if (cardElement.hasAttribute("data-resource")) return;
      setReading({ id: at.card.id, info: infoOf(pack, at.card.id) });
    };
    window.addEventListener("keydown", inspect);
    window.addEventListener("contextmenu", inspect);
    return () => {
      window.removeEventListener("keydown", inspect);
      window.removeEventListener("contextmenu", inspect);
    };
  }, [pack, idx, coarse, revealedHand]);
  const legalKeys = useMemo(() => new Set(view.legal_choices.map(choiceKey)), [view]);
  const live = !!onChoose && !busy;
  const restedGift = onGiveRested && live ? boardRestedGift(view, pack) : null;
  const [restedSelection, setRestedSelection] = useState<{ view: View; cards: Handle[]; confirming?: boolean } | null>(null);
  const restedCards = restedSelection?.view === view ? restedSelection.cards : [];
  const confirmingGift = restedGift && restedSelection?.view === view && restedSelection.confirming;
  const glass = useSettings(s => s.glass);
  const cardDepth = useSettings(s => s.cardDepth);
  const still = mode === "rewind";
  const animateCards = useSettings(s => s.cardAnimations) && !still;
  const reducedMotion = useReducedMotion();
  const physical = sharedPlaymat && cardDepth === "3d";
  const solid = useSolidSurfaces();
  const frosted = sharedPlaymat && glass.enabled && !solid;
  const showPhaseStrip = useSettings((s) => s.showPhaseStrip);
  const upsideDown = useSettings((s) => s.opponentSide) === "upside-down";
  const adjustable = useSettings(s => sharedPlaymat && s.logLayout === "adjustable");
  const logHeight = useSettings(s => adjustable ? s.logHeight : "full");
  const split = useSettings(s => sharedPlaymat && s.logLayout === "split" && !s.splitLogExpanded);
  const logExpanded = useSettings((s) => s.logExpanded);
  // `fit: natural`: the page measures itself and the board, the side columns and the card size follow from its size.
  const pageEl = useRef<HTMLDivElement>(null);
  const [pageDims, setPageDims] = useState<{ w: number; h: number } | null>(null);
  const layout = sharedPlaymat ? SHARED_PLAYMAT : pack.layout;
  const hasLayout = !!layout;
  const touchOn = hasLayout && coarse;
  useLayoutEffect(() => {
    const el = pageEl.current;
    if (!el) return;
    const tolerance = touchOn ? 2 : 0;
    const read = () => {
      const w = el.clientWidth;
      const h = el.clientHeight;
      if (w > 0 && h > 0) setPageDims((size) => !size || Math.abs(size.w - w) > tolerance || Math.abs(size.h - h) > tolerance ? { w, h } : size);
    };
    read();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, [hasLayout, touchOn]);
  const natural = useMemo(() => {
    const { w, h } = pageDims ?? { w: 1280, h: 780 };
    if (sharedPlaymat) return sharedPlaymatGeometry(w, h);
    if (layout?.fit !== "natural") return null;
    const caps: Record<string, number | null> = {};
    for (const z of pack.zones) caps[z.name] = z.capacity;
    return pageGeometry(layout, w, h, caps);
  }, [layout, pack.zones, pageDims, sharedPlaymat]);
  const sectionsHasLog = [...(layout?.sidebars?.left ?? []), ...(layout?.sidebars?.right ?? DEFAULT_SIDEBARS.right)].includes("log");

  // Identical cards are interchangeable and the engine names one of them; remember which one the player really used, so the
  // animation of that step starts at that card.
  const origins = useRef(new Map<Handle, Handle>());
  const animations = useCardAnimations({ still, moves, view, pack, origins, pending, blindPick });
  const attackArrow = useAttackArrow({ still, view, pack, pending });

  // A new position of the game closes any open menu; Escape closes menus and cancels a chosen attacker.
  useEffect(() => setPicker(null), [view]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector("dialog[open]")) {
        setPicker(null);
        setSelected(null);
        setPool(null);
        setRestedSelection(s => s?.confirming ? { ...s, confirming: false } : null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // A selection ends when the moves change (a new position) -- not on every update of the view object -- and when tapping bare board.
  const legalSig = view.legal_choices.map(choiceKey).join("|");
  useEffect(() => setSel(null), [legalSig]);
  useEffect(() => setGiveN(1), [sel]);
  useEffect(() => {
    if (!touchOn) return;
    const down = (e: PointerEvent) => {
      if ((e.target as Element | null)?.closest?.("[data-card-handle], [data-touch-card], .card-reading, [role='menu']")) return;
      setSel(null);
    };
    document.addEventListener("pointerdown", down, true);
    return () => document.removeEventListener("pointerdown", down, true);
  }, [touchOn]);
  useEffect(() => {
    if (zoom === null) return;
    const up = () => setZoom(null);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", up, true);
    return () => {
      window.removeEventListener("pointerup", up, true);
      window.removeEventListener("pointercancel", up, true);
    };
  }, [zoom]);

  // What the legal choice list lets each card do.
  const plays = new Map<Handle, Extract<Choice, { type: "play" }>[]>();
  const select = new Map<Handle, Choice>();
  // Response-window choices that name a card on the table: block with a unit, discard a hand card as a counter.
  const responses = new Map<Handle, Extract<Choice, { type: "redirect" | "counter" | "counter-to" | "trigger" }>[]>();
  const attacks = new Map<Handle, Extract<Choice, { type: "attack" }>[]>();
  // Attach choices by the unit they would go on (one per distinct pool card).
  const attaches = new Map<Handle, Extract<Choice, { type: "attach" }>[]>();
  // Activate abilities by the unit that owns them.
  const activates = new Map<Handle, Extract<Choice, { type: "activate" }>[]>();
  const privateCards = pack.game === "onepiece" && privateCardPrompt(view);
  for (const c of view.legal_choices) {
    if (c.type === "play") plays.set(c.card, [...(plays.get(c.card) ?? []), c]);
    else if (c.type === "select" && !payment && !privateCards) select.set(c.card, c);
    else if (c.type === "redirect" || c.type === "counter" || c.type === "counter-to" || c.type === "trigger") responses.set(c.card, [...(responses.get(c.card) ?? []), c]);
    else if (c.type === "attack") attacks.set(c.attacker, [...(attacks.get(c.attacker) ?? []), c]);
    else if (c.type === "attach") attaches.set(c.target, [...(attaches.get(c.target) ?? []), c]);
    else if (c.type === "activate") activates.set(c.card, [...(activates.get(c.card) ?? []), c]);
  }
  // Pool cards that can be given: a pool card is clickable when the engine offers an attach for it, or for an identical one
  // (identical pool cards are interchangeable and only the first is listed, so a click on any of them uses that choice).
  const attachList = view.legal_choices.filter((c): c is Extract<Choice, { type: "attach" }> => c.type === "attach");
  const poolName = pack.attach?.pool;
  // A format's variant DON!! (its own attach bonus, for example the Double DON!!). It has its own spot in the cost area, is marked
  // where it is given, and the DON!! deck says when it is the next card out. All these zones are open to both players. It is never
  // given by default: a plain DON!! comes first wherever several are given at once, and the Double is always a choice of its own.
  const variants = variantBonuses(pack);
  const isVariant = (id: string) => variants.has(id);
  const poolCards = view.players.find((p) => p.seat === view.viewer)?.zones.find((z) => z.name === poolName)?.cards ?? [];
  const poolRep = new Map<Handle, Handle>();
  for (const pc of poolCards) {
    const direct = attachList.find((c) => c.card === pc.handle);
    const same = direct ?? attachList.find((c) => { const o = poolCards.find((x) => x.handle === c.card); return !!o && o.id === pc.id && o.rested === pc.rested; });
    if (same) poolRep.set(pc.handle, same.card);
  }
  // A chosen pool card that is no longer giveable (the board changed) is dropped.
  const picked = onChoose ? poolSel.filter((h) => poolRep.has(h)) : [];
  const giving = picked[0] ?? null;
  const allIncludeDouble = poolCards.some((pc) => poolRep.has(pc.handle) && isVariant(pc.id));
  const selectAllPool = () => setPoolSel([...picked, ...poolCards.filter(pc => poolRep.has(pc.handle) && !picked.includes(pc.handle)).map(pc => pc.handle)]);
  const giveChoice = (from: Handle | null, target: Handle) => (from === null ? undefined : attachList.find((c) => c.card === poolRep.get(from) && c.target === target));
  // Your turn, nothing open, and every card of the attach pool is already used: say why none can be given.
  const poolSpent =
    live && view.prompt === null && view.active === view.viewer && view.decision_maker === view.viewer && attachList.length === 0 &&
    poolCards.length > 0 && poolCards.every((c) => c.rested) && view.legal_choices.some((c) => c.type === "end-phase");
  // A selection that is no longer an attacker (the board changed) is dropped.
  const attacker = onChoose && selected !== null && attacks.has(selected) ? selected : null;
  const targets = attacker !== null ? attacks.get(attacker)! : [];
  const playerTargetable = (seat: number) => targets.some((c) => c.target.kind === "player" && c.target.seat === seat);
  const unitTargetable = (h: Handle) => targets.some((c) => c.target.kind === "unit" && c.target.card === h);
  // Something is being picked (a target for an attack, or a card for a question): the cards that are not part of it fade back.
  // Picking from your hand (a counter card) leaves the board alone: only fade the board when a board card is what is being picked.
  const onBoard = (h: Handle) => {
    const zone = idx.get(h)?.zone;
    return zone !== undefined && zone !== pack.roles.hand;
  };
  // The pool cards (DON!!) the engine offers for what is being asked right now: the rested ones of a "give rested" question,
  // the ones with an attach choice while one is chosen to be given, or any pool card a pending selection names.
  const poolOffered = (h: Handle) => payment ? payment.cards.includes(h) : (restedGift?.cards.includes(h) ?? false) || (restedGift === null && (poolRep.has(h) || select.has(h) || responses.has(h)));
  const poolPicking = live && (!!payment || restedGift !== null || giving !== null || poolCards.some((c) => select.has(c.handle) || responses.has(c.handle)));
  const picking = live && (!!payment || restedGift !== null || attacker !== null || giving !== null || [...select.keys()].some(onBoard) || [...responses.keys()].some(onBoard));
  const ownMain = !!onChoose && view.prompt === null && view.active === view.viewer && view.phase.toLowerCase() === "main";
  const cannotAttack = (card: CardView, own: boolean) => {
    const zone = idx.get(card.handle)?.zone;
    return own && ownMain && (zone === pack.roles.board || zone === (pack.roles.primary_unit ?? pack.roles.leader)) && !attacks.has(card.handle);
  };

  const fire = (c: Choice | undefined, from?: Handle) => {
    if (!live || !c || !legalKeys.has(choiceKey(c))) return;
    if (c.type === "attach" && from !== undefined && from !== c.card) origins.current.set(c.card, from);
    else if (c.type === "attach" && pool !== null && pool !== c.card) origins.current.set(c.card, pool);
    else origins.current.clear();
    lastFired.current = view;
    setSelected(null);
    setPool(null);
    setDrag(null);
    setPicker(null);
    onChoose!(c);
  };
  /** Several at once through the game's own sequence: `first` is the engine's choice for the first card, the others are named by what they are. */
  const fireMany = (first: Choice, order: Handle[]) => {
    if (first.type !== "attach" || !onGiveMany) return;
    const stateOf = (h: Handle): PoolCardState => {
      const pc = poolCards.find((x) => x.handle === h)!;
      return { id: pc.id, rested: pc.rested };
    };
    const head = poolCards.find((x) => x.handle === first.card);
    // The engine's choice stands for the first picked card (identical ones are interchangeable); when it differs, start with the card that matches it.
    const want = order.map(stateOf);
    const lead = head ? want.findIndex((w) => w.id === head.id && w.rested === head.rested) : 0;
    const sorted = lead > 0 ? [want[lead]!, ...want.filter((_, i) => i !== lead)] : want;
    if (lead < 0) return fire(first, order[0]);
    origins.current.clear();
    lastFired.current = view;
    setSelected(null);
    setPool(null);
    setDrag(null);
    setPicker(null);
    onGiveMany(first, sorted.slice(1));
  };
  /** Give the chosen resources (one or several) to the unit of attach choice `c`: the first now, the rest one after another as the position updates. */
  const giveSelected = (c: Choice | undefined) => {
    if (!c || c.type !== "attach") return;
    const order = picked;
    if (order.length > 1 && onGiveMany && live && legalKeys.has(choiceKey(c))) return fireMany(c, order);
    fire(c, order[0]);
    if (order.length > 1 && live && legalKeys.has(choiceKey(c))) setBatch({ target: c.target, left: order.length - 1, order: order.slice(1) });
  };
  /** From the unit's side: give `n` resources to unit `h`. */
  const giveUnit = (h: Handle, n: number) => {
    const order = poolCards.filter((pc) => poolRep.has(pc.handle) && !isVariant(pc.id)).slice(0, n).map((pc) => pc.handle);
    const first = (attaches.get(h) ?? []).find((c) => order[0] !== undefined && c.card === poolRep.get(order[0])) ?? (attaches.get(h) ?? [])[0];
    if (order.length > 1 && onGiveMany && live && first && legalKeys.has(choiceKey(first))) return fireMany(first, order);
    fire(first, order[0]);
    if (order.length > 1 && live && first && legalKeys.has(choiceKey(first))) setBatch({ target: h, left: order.length - 1, order: order.slice(1) });
  };
  // The next of a batch: only when the new position is here, it is still your move, nothing is asked, and an attach to the same unit is legal now.
  useEffect(() => {
    if (!batch) return;
    const giveUp = setTimeout(() => setBatch(null), 6000);
    if (lastFired.current !== view && live) {
      // The next card of the batch is the same kind of card as the one chosen (never a Double DON!! in place of a plain one).
      const want = poolCards.find((x) => x.handle === batch.order[0]);
      const next = view.legal_choices.find((c): c is Extract<Choice, { type: "attach" }> => {
        if (c.type !== "attach" || c.target !== batch.target) return false;
        const card = poolCards.find((x) => x.handle === c.card);
        return want ? !!card && card.id === want.id && card.rested === want.rested : !card || !isVariant(card.id);
      });
      if (view.prompt || view.decision_maker !== view.viewer || view.active !== view.viewer || !next) setBatch(null);
      else {
        fire(next, batch.order[0]);
        setBatch(batch.left > 1 ? { ...batch, left: batch.left - 1, order: batch.order.slice(1) } : null);
      }
    }
    return () => clearTimeout(giveUp);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [batch, view, live]);
  /** One legal choice fires at once; several open a menu next to the card (`anchor`) with only those. */
  const fireOrAsk = (choices: Choice[], anchor: string) => {
    const ok = choices.filter((c) => legalKeys.has(choiceKey(c)));
    if (ok.length === 1) fire(ok[0]);
    else if (ok.length > 1) setPicker({ anchor, choices: ok });
  };
  const attackAt = (target: { kind: "player"; seat: number } | { kind: "unit"; card: Handle }, who = attacker) => {
    if (who === null) return;
    const anchor = target.kind === "unit" ? `c${target.card}` : `p${target.seat}`;
    fireOrAsk((attacks.get(who) ?? []).filter((c) => sameAttackTarget(c.target, target)), anchor);
  };

  const me = view.players.find((p) => p.seat === view.viewer)!;
  const others = view.players.filter((p) => p.seat !== view.viewer);
  // The engine sends the generic role names (`primary_unit`, `support_zone`); older bridges and saved packs use `leader`/`stage`.
  const zoneName = {
    ...pack.roles,
    resource_deck: resourceDeck(pack),
    leader: pack.roles.primary_unit ?? pack.roles.leader,
    stage: pack.roles.support_zone ?? pack.roles.stage,
  };

  // Only inspect cards present in this viewer's current public trash, even during replay.
  const publicTrash = pack.zones.some(z => z.name === zoneName.trash && z.visibility === "public");
  const trashOf = (seat: number) => publicTrash
    ? view.players.find(p => p.seat === seat)?.zones.find(z => z.name === zoneName.trash)?.cards : null;
  const trashTitle = (seat: number) => `${seat === view.viewer ? "Your" : view.players.length === 2 ? "Opponent’s" : `Player ${seat + 1}’s`} ${zoneName.trash}`;
  const inspectTrash = (seat: number): CardAction | undefined => trashOf(seat)?.length
    ? { label: `View ${trashTitle(seat).toLowerCase()}`, direct: true, onActivate: () => setTrashSeat(seat) } : undefined;
  const trash = trashSeat === null ? null : trashOf(trashSeat);
  useEffect(() => {
    if (trashSeat !== null && !trash?.length) setTrashSeat(null);
  }, [trashSeat, trash?.length]);
  const trashDialog = trashSeat !== null && trash?.length
    ? <TrashCards cards={trash} title={trashTitle(trashSeat)} pack={pack} onDismiss={() => setTrashSeat(null)} /> : null;

  const cardId = (h: Handle) => idx.get(h)?.card.id ?? "";
  /** Attach choices with plain resource cards first (a button labelled by its first choice never names the Double DON!!). */
  const plainFirst = (cs: Extract<Choice, { type: "attach" }>[]) => [...cs].sort((a, b) => Number(isVariant(cardId(a.card))) - Number(isVariant(cardId(b.card))));
  const pickerFor = (anchor: string, below = false) =>
    picker && picker.anchor === anchor ? <Picker anchor={anchor} choices={picker.choices} view={view} pack={pack} below={below} onPick={fire} onClose={() => setPicker(null)} /> : null;

  const cardAction = (handle: Handle, zone: "hand" | "field" | "leader" | "pool", name: string, own: boolean): CardAction | null => {
    if (!live) return null;
    if (payment) {
      if (!own || zone !== "pool" || !payment.cards.includes(handle)) return null;
      return { label: payment.selected.includes(handle) ? `Deselect ${name}` : `Select ${name} for payment`,
        direct: true, onActivate: () => payment.toggle(handle) };
    }
    if (restedGift?.cards.includes(handle)) {
      return {
        label: restedCards.includes(handle) ? `Deselect ${name}` : `Give rested ${name} to ${cardLabel(restedGift.target)}`,
        direct: true,
        onActivate: () => {
          if (restedGift.max === 1) {
            onGiveRested?.([handle]);
            return;
          }
          if (restedCards.length < restedGift.max || restedCards.includes(handle)) {
            const cards = restedCards.includes(handle) ? restedCards.filter((card) => card !== handle) : [...restedCards, handle];
            setRestedSelection({ view, cards });
          }
        },
      };
    }
    if (restedGift?.target === handle && restedCards.length > 0) {
      return { label: `Attach ${restedCards.length} selected DON!!`, direct: true, onActivate: () => {
        // The amount closes this recipient's choice. Keep the first card local until confirmed.
        if (pack.game === "onepiece" && restedGift.max === 2 && restedCards.length === 1) {
          setRestedSelection({ view, cards: restedCards, confirming: true });
        } else {
          onGiveRested?.(restedCards);
        }
      } };
    }
    const selection = select.get(handle);
    const available = [...(selection ? [selection] : []), ...(responses.get(handle) ?? [])];
    const direct = available.length === 1;
    if (available.length > 0) {
      return { label: direct ? describeChoice(available[0]!, view, pack) : `Choose how to use ${name}`, onActivate: () => fireOrAsk(available, `c${handle}`), direct };
    }
    if (zone === "pool") {
      if (!own || !poolRep.has(handle)) return null;
      return {
        label: picked.includes(handle) ? (picked.length > 1 ? `Unselect ${name}` : `Cancel giving ${name}`) : picked.length > 0 ? `Add ${name} to the ${picked.length} selected to give` : `Give ${name} to a unit (then choose the unit)`,
        direct: true,
        onActivate: () => {
          setSelected(null);
          setSel(null);
          // Several at once: every click or tap adds the card to the choice, or takes it out again.
          const next = picked.includes(handle) ? picked.filter((h) => h !== handle) : [...picked, handle];
          setPoolSel(next);
          if (next.length === 0) setPoolMode(false);
        },
        draggable: true,
        onDragStart: (e) => {
          e.dataTransfer.setData("text/plain", String(handle));
          e.dataTransfer.effectAllowed = "move";
          setDrag({ handle, from: "pool" });
          setSelected(null);
          setPool(handle);
        },
        onDragEnd: () => setDrag(null),
      };
    }
    if (giving !== null && (zone === "field" || zone === "leader")) {
      // A pool card is chosen: your units that can take it are the only things to click.
      const give = own ? giveChoice(giving, handle) : undefined;
      return give ? { label: `${describeChoice(give, view, pack)}`, onActivate: () => giveSelected(give), direct: true } : null;
    }
    const p = plays.get(handle);
    const a = attacks.get(handle);
    if (own && (zone === "field" || zone === "leader") && a) {
      return {
        label: selected === handle ? `Cancel attack with ${name}` : `Attack with ${name}`,
        direct: true,
        onActivate: () => {
          setPool(null);
          setSel(null);
          setSelected(selected === handle ? null : handle);
        },
        draggable: true,
        onDragStart: (e) => {
          e.dataTransfer.setData("text/plain", String(handle));
          e.dataTransfer.effectAllowed = "move";
          setDrag({ handle, from: "field" });
          setPool(null);
          setSelected(handle);
        },
        onDragEnd: () => setDrag(null),
      };
    }
    if (p && p.length > 0) {
      return {
        label: p.length === 1 ? describeChoice(p[0]!, view, pack) : `Play ${name} (several ways: choose)`,
        onActivate: () => fireOrAsk(p, `c${handle}`),
        direct: p.length === 1,
        draggable: true,
        onDragStart: (e) => {
          e.dataTransfer.setData("text/plain", String(handle));
          e.dataTransfer.effectAllowed = "move";
          setDrag({ handle, from: "hand" });
        },
        onDragEnd: () => setDrag(null),
      };
    }
    if (pack.layout && own && zone !== "hand") {
      const abilities = activates.get(handle) ?? [];
      if (abilities.length > 0) {
        return { label: abilities.length === 1 ? describeChoice(abilities[0]!, view, pack) : `Choose an ability of ${name}`, onActivate: () => fireOrAsk(abilities, `c${handle}`), direct: abilities.length === 1 };
      }
    }
    return null;
  };

  const dropOnTarget = (target: { kind: "player"; seat: number } | { kind: "unit"; card: Handle }) => ({
    onDragOver: (e: React.DragEvent) => {
      if (drag?.from === "field" && attacks.get(drag.handle)?.some((c) => sameAttackTarget(c.target, target))) e.preventDefault();
    },
    onDrop: (e: React.DragEvent) => {
      if (drag?.from !== "field") return;
      e.preventDefault();
      if (target.kind === "unit") e.stopPropagation();
      attackAt(target, drag.handle);
    },
  });

  /** Your unit as a drop target for a dragged pool card. */
  const dropOnOwnUnit = (unit: Handle) => ({
    onDragOver: (e: React.DragEvent) => {
      if (drag?.from === "pool" && giveChoice(drag.handle, unit)) e.preventDefault();
    },
    onDrop: (e: React.DragEvent) => {
      if (drag?.from !== "pool") return;
      e.preventDefault();
      e.stopPropagation();
      fire(giveChoice(drag.handle, unit));
    },
  });

  const cardLabel = (h: Handle) => {
    const l = idx.get(h);
    return l ? (infoOf(pack, l.card.id)?.name ?? l.card.id) : "a resource";
  };

  /** A unit (a creature on the board or the leader): the card, its attack/target role, and its give and activate buttons. */
  const renderUnit = (c: CardView, own: boolean, zone: "field" | "leader") => {
    const info = infoOf(pack, c.id);
    const act = cardAction(c.handle, zone, info?.name ?? c.id, own);
    const tgt = !own && live && unitTargetable(c.handle);
    const dropProps = !own ? dropOnTarget({ kind: "unit", card: c.handle }) : {};
    const response = live && (select.has(c.handle) || responses.has(c.handle));
    const isTarget = (attacker !== null && (own ? selected === c.handle : tgt)) || response;
    const dimmed = !isTarget && (picking || cannotAttack(c, own));
    const give = attaches.get(c.handle) ?? [];
    const attachName = give[0] ? cardLabel(give[0].card) : "";
    return (
      <div key={c.handle} {...dropProps} data-anchor={`c${c.handle}`} className="relative flex flex-col items-center gap-0.5">
        <CardButton
          info={info}
          id={c.id}
          view={c}
          pack={pack}
          size="sm"
          action={act ?? (tgt ? { label: `Attack ${info?.name ?? c.id}`, onActivate: () => attackAt({ kind: "unit", card: c.handle }), direct: true } : null)}
          selected={selected === c.handle}
          targetable={tgt || response}
          dimmed={dimmed}
        />
        {pickerFor(`c${c.handle}`, !own)}
        {own && live && (give.length > 0 || (activates.get(c.handle) ?? []).length > 0) && (
          <div className="flex w-[84px] flex-col gap-0.5">
            {give.length > 0 && (
              <button
                type="button"
                onClick={() => fireOrAsk(give, `c${c.handle}`)}
                className="w-full truncate rounded border border-accent bg-surface px-1 py-0.5 text-[11px] font-semibold hover:bg-accent-soft"
                aria-label={give.length === 1 ? describeChoice(give[0]!, view, pack) : `Give a resource to ${info?.name ?? c.id} (choose which)`}
                title={describeChoice(give[0]!, view, pack)}
              >
                +1 {attachName}
              </button>
            )}
            {(activates.get(c.handle) ?? []).map((a) => {
              const effect = info?.effects?.[a.effect];
              return (
                <button
                  key={choiceKey(a)}
                  type="button"
                  onClick={() => fire(a)}
                  className="w-full rounded border border-ink bg-accent-soft px-1 py-0.5 text-[10px] font-semibold leading-tight hover:bg-accent"
                  aria-label={describeChoice(a, view, pack)}
                  title={`${cardRules(info) ?? ""}${effect ? ` (${effectCostText(effect)})` : ""}`}
                >
                  {`Activate${effect ? ` (${effectCostText(effect)})` : ""}`}
                </button>
              );
            })}
          </div>
        )}
        {selected === c.handle && own && <span className="rounded bg-accent px-1 text-[10px] font-semibold text-accent-ink">choose a target</span>}
      </div>
    );
  };

  const slotBox = "flex min-h-[136px] shrink-0 flex-col items-center justify-center gap-1 rounded-lg p-1.5";

  const renderField = (p: PlayerView) => {
    const z = p.zones.find((x) => x.name === zoneName.board);
    const cap = pack.zones.find((x) => x.name === zoneName.board)?.capacity ?? null;
    const cards = z?.cards ?? [];
    const slots = Math.max(cap ?? 0, cards.length);
    return (
      <div className="flex min-h-[136px] min-w-0 flex-1 flex-wrap content-center items-center justify-center gap-2 rounded-lg border border-dashed border-line p-1.5" aria-label={`${p.seat === view.viewer ? "Your" : "Opponent's"} ${zoneName.board}`} role="group">
        {cards.map((c) => renderUnit(c, p.seat === view.viewer, "field"))}
        {Array.from({ length: Math.max(0, slots - cards.length) }, (_, i) => (
          <div key={`empty${i}`} className="h-[118px] w-[84px] rounded-lg border border-dashed border-line opacity-40" aria-hidden="true" />
        ))}
      </div>
    );
  };

  /** The leader area: the special units of a player (every card of the leader zone), in a zone of its own. */
  const renderLeader = (p: PlayerView) => {
    if (!zoneName.leader) return null;
    const z = p.zones.find((x) => x.name === zoneName.leader);
    const cards = z?.cards ?? [];
    const own = p.seat === view.viewer;
    return (
      <div className={`${slotBox} w-[104px] border border-accent bg-accent-soft`} aria-label={`${own ? "Your" : "Opponent's"} ${zoneName.leader} (leader)`} role="group">
        <span className="text-[10px] font-semibold uppercase tracking-wide text-muted">Leader</span>
        {cards.length > 0 ? cards.map((c) => <div key={c.handle}>{renderUnit(c, own, "leader")}</div>) : <span className="text-xs text-muted">{z && z.count > 0 ? `${z.count} hidden` : "empty"}</span>}
      </div>
    );
  };

  /** The stage area: a second play zone whose card (a unit) can have abilities but never attacks. */
  const renderStage = (p: PlayerView) => {
    if (!zoneName.stage) return null;
    const z = p.zones.find((x) => x.name === zoneName.stage);
    const cards = z?.cards ?? [];
    const own = p.seat === view.viewer;
    return (
      <div className={`${slotBox} w-[104px] border border-dashed border-line`} aria-label={`${own ? "Your" : "Opponent's"} ${zoneName.stage} (stage)`} role="group">
        <span className="text-[10px] font-semibold uppercase tracking-wide text-muted">Stage</span>
        {cards.length > 0 ? cards.map((c) => <div key={c.handle}>{renderUnit(c, own, "field")}</div>) : <span className="text-xs text-muted">empty</span>}
      </div>
    );
  };

  const renderMat = (p: PlayerView) => {
    const own = p.seat === view.viewer;
    const hand = p.zones.find((z) => z.name === zoneName.hand);
    const title = own ? "You" : view.players.length === 2 ? "Opponent" : `Seat ${p.seat}`;
    const canHitPlayer = live && playerTargetable(p.seat);
    const dropProps = !own ? dropOnTarget({ kind: "player", seat: p.seat }) : {};
    const extra = p.zones.filter((z) => ![zoneName.board, zoneName.hand, zoneName.library, zoneName.trash, zoneName.leader ?? "", zoneName.stage ?? ""].includes(z.name));
    return (
      <section
        key={p.seat}
        aria-label={own ? "Your side" : `${title}'s side`}
        className={`rounded-xl border border-line p-2 ${own ? "bg-mat-me" : "bg-mat"} ${canHitPlayer ? "ring-4 ring-bad" : ""}`}
        {...dropProps}
      >
        <div className="relative mb-1 flex flex-wrap items-center gap-2" data-anchor={`p${p.seat}`}>
          <h2 className="text-sm font-semibold">
            {title}
            {!p.alive && <span className="ml-2 text-sm font-normal text-bad">out of the game</span>}
          </h2>
          <ul className="flex flex-wrap gap-1.5" aria-label={`${title} counters`}>
            {counterText(p, pack).map((c) => (
              <li key={c.name} className="rounded-full border border-line bg-surface px-2 py-0 text-xs">
                <span className="text-muted">{c.name.replace(/_/g, " ")}</span> <b>{c.text}</b>
              </li>
            ))}
          </ul>
          {!own && revealedHand && <div className="flex flex-wrap gap-1" role="group" aria-label="Opponent hand">
            {revealedHand.map((id, i) => <CardButton key={i} info={infoOf(pack, id)} id={id} pack={pack} size="sm" focusable />)}
          </div>}
          {!own && !revealedHand && hand && (
            <div className="flex items-center gap-1" aria-label={`Opponent hand: ${hand.count} cards, face down`} role="group">
              {Array.from({ length: Math.min(hand.count, 8) }, (_, i) => (
                <div key={i} className="-ml-5 first:ml-0">
                  <CardBack size="xs" label="Face-down card in hand" />
                </div>
              ))}
              <span className="ml-2 text-xs text-muted">hand {hand.count}</span>
            </div>
          )}
          {canHitPlayer && (
            <button type="button" onClick={() => attackAt({ kind: "player", seat: p.seat })} className="ml-auto rounded-md bg-bad px-3 py-1 text-sm font-semibold text-accent-ink">
              Attack {own ? "yourself" : view.players.length === 2 ? "the opponent" : title.toLowerCase()}
            </button>
          )}
          {pickerFor(`p${p.seat}`, true)}
        </div>
        <div className="flex items-stretch gap-2">
          {renderLeader(p)}
          {renderField(p)}
          {renderStage(p)}
          <div className="flex shrink-0 flex-nowrap items-center justify-center gap-x-1.5">
            <Pile label={zoneName.library} zone={p.zones.find((z) => z.name === zoneName.library)} pack={pack} />
            <Pile label={zoneName.trash} zone={p.zones.find((z) => z.name === zoneName.trash)} pack={pack} top action={inspectTrash(p.seat)} />
            <div className="contents" aria-label={`${title} other zones`} role="group">
            {extra.map((z) => (
              <div key={z.name} data-zone={z.name}>
                <Pile label={z.name === pack.damage_zone ? `${z.name} (damage)` : z.name === pack.attach?.pool ? `${z.name} (attach pool)` : z.name} zone={z} pack={pack} top={!!z.cards} />
                {z.name === pack.attach?.pool && z.cards && (
                  <span className="block text-center text-[11px] text-muted" aria-label={`${z.name}: ${z.cards.filter((c) => !c.rested).length} ready, ${z.cards.filter((c) => c.rested).length} rested`}>
                    {z.cards.filter((c) => !c.rested).length} ready, {z.cards.filter((c) => c.rested).length} rested
                  </span>
                )}
              </div>
            ))}
            </div>
          </div>
        </div>
      </section>
    );
  };

  const myHand = me.zones.find((z) => z.name === zoneName.hand);
  const handCards = myHand?.cards ?? [];
  const overlap = handCards.length > 7 ? Math.min(60, (handCards.length - 7) * 10) : 0;
  const fieldDrop = {
    onDragOver: (e: React.DragEvent) => {
      if (drag?.from === "hand" && plays.has(drag.handle)) e.preventDefault();
    },
    onDrop: (e: React.DragEvent) => {
      e.preventDefault();
      if (drag?.from === "hand") {
        const ps = plays.get(drag.handle) ?? [];
        fireOrAsk(ps, `c${drag.handle}`);
      }
    },
  };


  // ----- the page and the board drawn from the pack's layout (ruleset/layout.json) -----

  /** What a card of a zone is: a card the viewer may see, or a face-down back. */
  /** `double`: the Double DON!! spot of a cost area (a format's variant DON!!; no `card`: the spot is empty). */
  type Item = { key: string; card?: CardView; rested: boolean; backLabel?: string; double?: boolean };

  // The game's format decides (every seat has the spot from the start); without a known format, a seat's variant in view does.
  const playedFormat = format === undefined ? undefined : pack.formats?.find((f) => f.id === format);
  const hasVariant = (p: PlayerView) => pack.game === "onepiece" && (playedFormat
    ? (playedFormat.resource_variants?.length ?? 0) > 0
    : variants.size > 0 && p.zones.some((z) => z.cards?.some((c) => isVariant(c.id) || c.attached?.some((a) => isVariant(a.id)))));

  const itemsFor = (p: PlayerView, pl: LayoutPlacement): Item[] => {
    const z = p.zones.find((x) => x.name === pl.zone);
    const count = z?.count ?? 0;
    const who = p.seat === view.viewer ? "Your" : view.players.length === 2 ? "Opponent's" : `Seat ${p.seat}'s`;
    const visible = z?.cards ?? null;
    if (pl.draw === "pile") {
      const top = visible && visible.length > 0 ? visible[visible.length - 1]! : z?.face_up?.find((f) => f.pos === 0)?.card;
      if (count === 0 && !top) return [];
      return top ? [{ key: `p${top.handle}`, card: top, rested: top.rested }] : [{ key: "pile", rested: false, backLabel: `${who} ${pl.zone} (face down)` }];
    }
    if (visible) {
      // The rules provisionally rest a subset. Keep eligible cards upright until the payment is confirmed.
      const items = visible.map((c) => {
        const card = c.rested && payment?.cards.includes(c.handle) ? { ...c, rested: false } : c;
        return { key: String(c.handle), card, rested: card.rested };
      });
      if (pl.zone !== poolName || pl.draw !== "row" || !hasVariant(p)) return items;
      // The Double DON!! spot comes first in the row, empty (an outline) while the Double is elsewhere.
      const doubles = items.filter((it) => isVariant(it.card.id)).map((it) => ({ ...it, double: true }));
      return [...(doubles.length ? doubles : [{ key: "double-spot", rested: false, double: true }]), ...items.filter((it) => !isVariant(it.card.id))];
    }
    // Hidden contents: a face-down card for each, with face-up cards of the zone where they lie.
    const ups = new Map((z?.face_up ?? []).map((f) => [f.pos, f.card]));
    return Array.from({ length: Math.min(count, 40) }, (_, i) => {
      // Position zero is the top Life card. The last painted slot is on top.
      const up = ups.get(pl.zone === pack.damage_zone && pl.draw === "stack" ? count - 1 - i : i);
      return up ? { key: String(up.handle), card: up, rested: up.rested } : { key: `b${i}`, rested: false, backLabel: `${who} ${pl.zone} (face down)` };
    });
  };

  const unitZoneKind = (zone: string): "field" | "leader" | null => (zone === zoneName.leader ? "leader" : zone === zoneName.board || zone === zoneName.stage ? "field" : null);

  /** A card drawn in a slot, filling the box it is given (CardButton `fill`). Units get their attack, give and activate behaviour. */
  const cardNode = (c: CardView, own: boolean, zone: string, g: ZoneGeom, inspect?: CardAction): ReactNode => {
    const info = infoOf(pack, c.id);
    const kind = unitZoneKind(zone);
    if (!kind) {
      if (own && zone === zoneName.hand) return renderHandCard(c, true);
      const isPool = zone === poolName;
      return (
        <CardButton
          info={info}
          id={c.id}
          view={c}
          pack={pack}
          size="fill"
          compactResource={pack.game !== "onepiece" ? undefined : isPool ? "pool" : zone === zoneName.resource_deck ? "deck" : undefined}
          action={cardAction(c.handle, isPool ? "pool" : "hand", info?.name ?? c.id, own) ?? inspect ?? null}
          selected={payment?.selected.includes(c.handle) || restedCards.includes(c.handle) || isPool && picked.includes(c.handle)}
          targetable={live && (payment?.cards.includes(c.handle) || restedGift?.cards.includes(c.handle) || select.has(c.handle) || responses.has(c.handle))}
          checked={payment?.selected.includes(c.handle) || restedCards.includes(c.handle) || isPool && picked.includes(c.handle)}
          dimmed={isPool && own && poolPicking && !poolOffered(c.handle)}
          muted={isPool && own && poolPicking && !poolOffered(c.handle)}
          offered={isPool && own && poolPicking && poolOffered(c.handle)}
        />
      );
    }
    const act = cardAction(c.handle, kind, info?.name ?? c.id, own);
    const tgt = !own && live && unitTargetable(c.handle);
    const takesGift = restedGift?.target === c.handle || own && giving !== null && !!giveChoice(giving, c.handle);
    const response = live && (select.has(c.handle) || responses.has(c.handle));
    const isTarget = (attacker !== null && (own ? selected === c.handle : tgt)) || takesGift || response;
    const dimmed = !isTarget && (picking || cannotAttack(c, own));
    return (
      <CardButton
        info={info}
        id={c.id}
        view={c}
        pack={pack}
        size="fill"
        hideAttached={g.spec.behind}
        action={act ?? (tgt ? { label: `Attack ${info?.name ?? c.id}`, onActivate: () => attackAt({ kind: "unit", card: c.handle }), direct: true } : null)}
        selected={selected === c.handle}
        targetable={tgt || takesGift || response}
        dimmed={dimmed}
      />
    );
  };

  /** The small buttons under one of your units: give a resource, use an ability. Never over the card's face. */
  const unitButtons = (c: CardView, rect: Rect, behind = false) => {
    const info = infoOf(pack, c.id);
    const give = behind ? [] : plainFirst(attaches.get(c.handle) ?? []);
    const acts = activates.get(c.handle) ?? [];
    // `behind`: giving a resource is click-the-resource-then-the-unit (or drag); only abilities get a button, and the pill is only as wide as it needs.
    if (!live || (give.length === 0 && acts.length === 0 && (behind || selected !== c.handle))) return null;
    const attachName = give[0] ? cardLabel(give[0].card) : "";
    // A card slot is only about one card wide: with both a give button and an ability button the give label was cut to
    // "+ DO...". Then the row is made wider than the slot (still centred on it) so both labels show whole.
    const w = give.length > 0 && acts.length > 0 ? Math.max(rect.w, 128) : rect.w;
    return (
      <div className={`unit-buttons ${behind ? "is-behind" : ""}`} data-unit-buttons={c.handle} style={{ left: rect.x - (w - rect.w) / 2, top: rect.y, width: w, height: rect.h }}>
        {!behind && selected === c.handle && <span className="rounded bg-accent px-1 text-[11px] font-semibold leading-[14px] text-accent-ink">choose a target</span>}
        {!behind && selected !== c.handle && give.length > 0 && (
          <button
            type="button"
            onClick={() => fireOrAsk(give, `c${c.handle}`)}
            className="min-w-0 truncate rounded border border-accent bg-surface px-1.5 text-[11px] font-bold leading-[14px] hover:bg-accent-soft"
            aria-label={give.length === 1 ? describeChoice(give[0]!, view, pack) : `Give a resource to ${info?.name ?? c.id} (choose which)`}
            title={describeChoice(give[0]!, view, pack)}
          >
            + {attachName}
          </button>
        )}
        {(behind || selected !== c.handle) &&
          acts.map((a) => {
            const effect = info?.effects?.[a.effect];
            return (
              <button
                key={choiceKey(a)}
                type="button"
                onClick={() => fire(a)}
                className="shrink-0 rounded border border-ink bg-accent-soft px-1.5 text-[11px] font-bold leading-[14px] hover:bg-accent"
                aria-label={describeChoice(a, view, pack)}
                title={`${cardRules(info) ?? ""}${effect ? ` (${effectCostText(effect)})` : ""}`}
              >
                Use
              </button>
            );
          })}
      </div>
    );
  };

  const place = (r: Rect): CSSProperties => ({ left: r.x, top: r.y, width: r.w, height: r.h });

  /** One zone of one seat: its cards at the slots the geometry computed. */
  const renderPlaced = (p: PlayerView, pl: LayoutPlacement, g: ZoneGeom, items: Item[]) => {
    const own = p.seat === view.viewer;
    const s = g.spec;
    const z = p.zones.find((x) => x.name === pl.zone);
    const count = z?.count ?? 0;
    const cap = pack.zones.find((x) => x.name === pl.zone)?.capacity ?? null;
    const who = own ? "Your" : view.players.length === 2 ? "Opponent's" : `Seat ${p.seat}'s`;
    const isUnit = !!unitZoneKind(pl.zone) && s.attached;
    const deg = g.flip ? -90 : 90;
    const raised = picker !== null && items.some((it) => it.card && picker.anchor === `c${it.card.handle}`);
    const caption = !s.captioned ? null : (
      <span className="z-caption" style={g.captionTop ? { top: 1 } : { bottom: 1 }}>
        {pl.zone.replace(/-/g, " ")} {cap === 1 ? null : <b>{s.draw === "row" && pl.slots ? `${Math.min(count, s.slots)}/${s.slots}` : count}</b>}
      </span>
    );
    const nodes: ReactNode[] = [];
    const donRow = pack.game === "onepiece" && pl.zone === poolName && s.draw === "row";
    const rowSlots = !donRow ? g.slots : sharedPlaymat ? sharedDonSlots(g, items) : donSlots(g, items);
    rowSlots.forEach((slot, j) => {
      const it = items[j];
      if (it?.double && !it.card) {
        const spot = slot.box;
        nodes.push(
          <div key="double-frame" className="don-double-spot is-empty" data-double-spot="empty"
            aria-hidden="true" title="Double DON!! spot (empty)"
            style={{ ...place({ x: spot.x - 3, y: spot.y - 3, w: spot.w + 6, h: spot.h + 6 }), zIndex: 1 }}>
            <span className="don-double-label">Double DON!!</span>
          </div>,
        );
        return;
      }
      if (!it) {
        // An empty slot of a row shows nothing, ever (no outlines, no highlight while dragging, giving a DON or attacking);
        // an empty pile shows only its name.
        if (s.draw === "pile" && !s.captioned)
          nodes.push(
            <div key={`empty${j}`} className="z-label" data-zone-label="" aria-hidden="true" style={place(slot.box)}>
              <span>{sharedPlaymat && pl.zone === zoneName.resource_deck ? "DON!! deck · 0" : pl.zone.replace(/-/g, " ")}</span>
            </div>,
          );
        return;
      }
      const rested = it.rested && s.rotates;
      const vr = visualRect(slot, rested, s.rotates);
      // Slots already describe the turned footprint. Draw the entire portrait
      // inside that footprint so the print and its frame turn together.
      const printW = s.sideways ? slot.box.h : slot.box.w;
      const printH = s.sideways ? slot.box.w : slot.box.h;
      const angle = (s.sideways ? 90 : 0) + (rested ? deg : 0);
      const k = it.card?.attached?.length ?? 0;
      const parts = isUnit && !s.behind ? unitParts(slot, rested, s.rotates, k, g.flip) : null;
      const bp = isUnit && s.behind && k > 0 ? behindParts(slot, g.flip) : null;
      // Behind a unit, show the Double DON!! when it is one of the attached cards (the count still counts it as one card).
      const first = it.card?.attached?.find((a) => isVariant(a.id)) ?? it.card?.attached?.[0];
      const doubleBonus = it.card?.attached?.filter((a) => isVariant(a.id)).map((a) => variants.get(a.id)!) ?? [];
      const behindNodes = bp && first ? (
        <>
          <div className="z-behind" data-attached-under={it.card?.handle} aria-hidden="true" style={{ ...place(bp.card), zIndex: 1 }}>
            <CardFace info={infoOf(pack, first.id)} id={first.id} view={first} pack={pack} size="fill" />
          </div>
          <span className="z-badge" aria-label={`${k} attached`} style={{ ...place(bp.badge), zIndex: 4, fontSize: Math.round(bp.badge.h * 0.62) }}>{k}</span>
          {doubleBonus.length > 0 && <span className="z-double-bonus" data-double-attached={it.card?.handle} aria-label={`Double DON!! attached (+${doubleBonus.join(", +")})`}
            style={{ left: bp.badge.x + bp.badge.w / 2, top: bp.badge.y + bp.badge.h, zIndex: 4 }}>+{doubleBonus.join(" +")}</span>}
        </>
      ) : null;
      const strips = parts
        ? parts.strips.map((r, i) => {
            const a = it.card?.attached?.[i];
            const bonus = a && variants.get(a.id);
            return bonus !== undefined
              ? <div key={`${it.key}-a${i}`} className="z-attached z-attached-double" data-attached-under={it.card?.handle} data-double-attached={it.card?.handle}
                  style={{ ...place(r), zIndex: 1 }} title={`Double DON!! (+${bonus})`}><span className="z-double-bonus">+{bonus}</span></div>
              : <div key={`${it.key}-a${i}`} className="z-attached" data-attached-under={it.card?.handle} style={{ ...place(r), zIndex: 1, filter: `brightness(${1 - i * 0.12})` }} title="Attached card" />;
          })
        : null;
      const card = it.card;
      const inspect = s.draw === "pile" && pl.zone === zoneName.trash ? inspectTrash(p.seat) : undefined;
      let body: ReactNode;
      const zone = pl.zone === pack.damage_zone ? "life" : pl.zone === zoneName.library ? "deck" : null;
      // The last Life slot is painted on top. The engine stores the top at index zero.
      const reviewIndex = zone === "life" && s.draw === "stack" ? count - 1 - j : j;
      const reviewedId = zone && (final?.[p.seat]?.[zone][reviewIndex] ??
        (!own && zone === "life" ? onlineFinal?.life[reviewIndex] : undefined));
      if (zone && reviewedId) {
        body = <div className="review-pile" data-review-id={reviewedId}>
          <div>
            <CardButton info={infoOf(pack, reviewedId)} id={reviewedId} pack={pack} size="fill"
              action={{ label: zone === "life" ? "Review Life" : "Review deck",
                onActivate: () => setPile({ seat: p.seat, zone, index: reviewIndex }) }} />
          </div>
          {s.draw === "pile" && <span className="z-count">{count}</span>}
        </div>;
      } else if (card) {
        body = cardNode(card, own, pl.zone, g, inspect);
      } else {
        body = (
          <div className="relative h-full w-full">
            <CardBack size="fill" resource={pack.game === "onepiece" && pl.zone === zoneName.resource_deck} label={it.backLabel ?? "Face-down card"} />
            {s.draw === "pile" && count > 0 && <span className="z-count">{count}</span>}
          </div>
        );
      }
      if (!reviewedId && card && s.draw === "pile" && !s.captioned && count > 1) {
        body = <div className="relative h-full w-full">{body}
          {inspect ? <button type="button" className="z-count cursor-pointer" aria-label={inspect.label}
            onClick={() => inspect.onActivate()}>{count}</button> : <span className="z-count">{count}</span>}
        </div>;
      }
      const anchor = card ? `c${card.handle}` : undefined;
      const dropProps = card && (own
        ? isUnit ? dropOnOwnUnit(card.handle) : undefined
        : unitZoneKind(pl.zone) ? dropOnTarget({ kind: "unit", card: card.handle }) : undefined);
      nodes.push(
        <div key={it.key}>
          {strips}
          {behindNodes}
          <div className="z-item" data-slot-index={j} data-rested={rested || undefined} data-anchor={anchor} style={{ ...place(vr), zIndex: 2 }} {...dropProps}>
            {physical && s.draw === "pile" && (pl.zone === zoneName.library || pl.zone === zoneName.resource_deck) &&
              <DeckStock count={count} resource={pl.zone === zoneName.resource_deck} />}
            <div className="z-card" data-turn={(angle + (!own && upsideDown ? 180 : 0) + 360) % 360} style={{ left: (vr.w - printW) / 2, top: (vr.h - printH) / 2, width: printW, height: printH, transform: angle ? `rotate(${angle}deg)` : undefined }}>
              <div className="z-spin">{body}</div>
            </div>
            {card && pickerFor(`c${card.handle}`, g.flip)}
          </div>
          {parts && own && card && unitButtons(card, parts.buttons)}
          {isUnit && s.behind && own && card && !(sharedPlaymat && pl.zone === zoneName.leader) && unitButtons(card, behindParts(slot, g.flip).button, true)}
        </div>,
      );
    });
    // A stack with no caption of its own (the Life pile) gets a small tag: its name and a round count, on its top card.
    const tagSlot = s.draw === "stack" && !s.captioned ? g.slots[g.slots.length - 1] : undefined;
    const tag =
      s.draw === "stack" && !s.captioned ? (
        <span
          className="z-life-tag"
          data-zone-tag=""
          aria-hidden="true"
          style={tagSlot ? { left: tagSlot.box.x, top: tagSlot.box.y, width: tagSlot.box.w, height: tagSlot.box.h } : { left: 0, top: 0, width: "100%", height: "100%" }}
        >
          <span className="z-life-name">{pl.zone.replace(/-/g, " ")}</span>
          <span className="z-life-count" data-testid={`count-${pl.zone}`}>{count}</span>
        </span>
      ) : null;
    // The frame hugs a pile's or stack's content (wider while a card has an attached card behind it, or a pile's card rests); rows keep the whole cell.
    const fr = items.some((it) => it.rested) && s.rotates ? g.frameRested : items.some((it) => (it.card?.attached?.length ?? 0) > 0) ? g.frameAttached : g.frame;
    const frameVars = { "--fx": `${fr.x}px`, "--fw": `${fr.w}px` } as CSSProperties;
    return (
      <div
        key={pl.zone}
        role="group"
        aria-label={`${who} ${pl.zone}${s.draw === "pile" ? `: ${count} card${count === 1 ? "" : "s"}` : ""}`}
        data-zone={pl.zone}
        data-don-row={donRow ? (own ? "own" : "opponent") : undefined}
        data-zone-box={`${p.seat}:${pl.zone}`}
        data-draw={s.draw}
        data-card-w={Math.round(g.card.w * 10) / 10}
        data-card-h={Math.round(g.card.h * 10) / 10}
        className={`zone z-${s.draw} ${raised ? "z-raised" : ""} ${s.draw === "stack" && count === 0 ? "z-vacant" : ""}`}
        style={{ ...place(g.rect), ...frameVars }}
      >
        {caption}
        {pack.game === "onepiece" && !count && pl.zone === pack.roles.board && <span className="empty-row" aria-hidden="true">Characters</span>}
        {nodes}
        {tag}
        {/* The online reveal contains the original list, never the next draw. */}
        {!own && onlineFinal && pl.zone === zoneName.library && (
          <button type="button" className="review-deck-list" aria-label="View opponent’s deck list"
            onClick={() => setPile({ seat: p.seat, zone: "deck", index: 0 })}>
            <span>Deck list</span>
          </button>
        )}
        {pack.game === "onepiece" && pl.zone === zoneName.resource_deck && z?.cards?.some((c) => isVariant(c.id) && infoOf(pack, c.id)?.resource_first) && (
          <span className="don-double-next" data-double-next="">Double next</span>
        )}
        {pack.game === "onepiece" && pl.zone === poolName && z?.cards?.length === count && (
          <span className="don-count" aria-live="polite">
            {payment && own ? <b className="don-selected">{payment.selected.length} of {payment.total} selected</b> : <>
            {/* The Double DON!! has its own spot: the plain DON!! counts leave it out. */}
            {z.cards.filter(card => !isVariant(card.id)).length} DON!! · {z.cards.filter(card => !card.rested && !isVariant(card.id)).length} active
            {z.cards.filter((card) => isVariant(card.id)).map((card) => <Fragment key={card.handle}> · Double {card.rested ? "rested" : "active"}</Fragment>)}
            {own && ((restedGift !== null && restedGift.max > 1) || picked.length > 0) && (
              <b className="don-selected"> · {restedGift !== null ? `${restedCards.length} of ${restedGift.max} selected` : `${picked.length} selected`}</b>
            )}
            </>}
          </span>
        )}
      </div>
    );
  };

  const phaseStrip = (p: PlayerView, rect: Rect | null) => {
    if (mode === "finished" || !showPhaseStrip || !rect) return null;
    const mine = view.active === p.seat;
    return (
      <ol className="phase-strip" aria-label={`${p.seat === view.viewer ? "Your" : "Opponent's"} phases`} style={place(rect)}>
        {pack.phases.map((ph) => (
          <li key={ph} aria-current={mine && ph === view.phase ? "step" : undefined} className={mine && ph === view.phase ? "on" : ""}>
            {ph}
          </li>
        ))}
      </ol>
    );
  };

  const renderHalf = (p: PlayerView) => {
    const L = layout!;
    const own = p.seat === view.viewer;
    const canHitPlayer = live && playerTargetable(p.seat);
    const dropProps = !own ? dropOnTarget({ kind: "player", seat: p.seat }) : fieldDrop;
    return (
      <Half
        key={p.seat}
        label={own ? "Your side" : view.players.length === 2 ? "Opponent's side" : `Seat ${p.seat}'s side`}
        className={`mat-half ${own ? "bg-mat-me" : "bg-mat"} ${canHitPlayer ? "ring-4 ring-bad" : ""} ${!own && upsideDown ? "side-upside" : ""}`}
        dropProps={dropProps}
        padding={sharedPlaymat ? SHARED_HALF_PAD : PAD}
        fixed={natural ? { w: natural.halfW, h: natural.halfH } : undefined}
      >
        {(w, h) => {
          const placed = L.zones.map((pl) => ({ pl, items: itemsFor(p, pl) }));
          const counts: Record<string, number> = {};
          for (const { pl, items } of placed) counts[pl.zone] = items.length;
          const caps: Record<string, number | null> = {};
          for (const z of pack.zones) caps[z.name] = z.capacity;
          const geom = computeHalf(L, w, h, !own, counts, caps, zoneName.leader ?? zoneName.board);
          if (L === SHARED_PLAYMAT) widenDonRow(geom.zones);
          return (
            <>
              {phaseStrip(p, geom.phaseRect)}
              {placed.map(({ pl, items }) => renderPlaced(p, pl, geom.zones.get(pl.zone)!, items))}
            </>
          );
        }}
      </Half>
    );
  };

  const stripChips = view.players.map((p) => {
    const own = p.seat === view.viewer;
    const title = own ? "You" : view.players.length === 2 ? "Opponent" : `Seat ${p.seat}`;
    const chips = counterText(p, pack);
    const canHit = live && playerTargetable(p.seat);
    return (
      <div key={p.seat} className="strip-plate flex items-center gap-1.5 text-xs" aria-label={`${title} status`} data-anchor={`p${p.seat}`}>
        {(chips.length > 0 || !p.alive) && (
          <ul className="flex gap-1" aria-label={`${title} counters`}>
            {chips.map((c) => (
              <li key={c.name} className="rounded-full border border-line bg-surface px-2">
                <span className="text-muted">{title} {c.name.replace(/_/g, " ")}</span> <b>{c.text}</b>
              </li>
            ))}
            {!p.alive && !final && <li className="text-bad">{own ? "You are" : title + " is"} out of the game</li>}
          </ul>
        )}
        {canHit && (
          <button type="button" onClick={() => attackAt({ kind: "player", seat: p.seat })} className="rounded-md bg-bad px-2.5 py-1 text-xs font-semibold text-accent-ink">
            Attack {own ? "yourself" : view.players.length === 2 ? "the opponent" : title.toLowerCase()}
          </button>
        )}
        {pickerFor(`p${p.seat}`, true)}
      </div>
    );
  });

  /** `fit: natural`: sizes from the measured page (set by renderPage before the parts are drawn). */
  const rowHand = layout?.hand_style === "row";
  const handCh = natural?.ch ?? 98;
  const myCh = touchOn && !sharedPlaymat ? Math.round(Math.max(44, Math.min(64, handCh * 1.15))) : handCh;
  const myCw = myCh / RATIO;
  const oppCh = touchOn && !sharedPlaymat ? Math.round(myCh * 0.5) : handCh;
  const oppCw = oppCh / RATIO;
  const respondable = live ? handResponses(view, pack) : new Set<Handle>();
  const bonuses = live ? counterBonuses(view) : new Map<Handle, number>();
  const renderHandCard = (card: CardView, fill: boolean) => {
    const info = infoOf(pack, card.id);
    const offered = respondable.has(card.handle);
    const bonus = bonuses.get(card.handle);
    return (
      <div className={`hand-card-in ${offered ? "is-respond" : ""}`} data-respond={offered || undefined}>
        <CardButton info={info} view={card} pack={pack} size={fill ? "fill" : "md"} focusable
          action={cardAction(card.handle, "hand", info?.name ?? card.id, true)} dimmed={respondable.size > 0 && !offered} />
        {bonus !== undefined && <span className="hand-badge" data-counter-badge="" data-short={bonus % 1000 === 0 ? `+${bonus / 1000}k` : undefined}>+{bonus}</span>}
      </div>
    );
  };

  const sideTurn = pack.game === "onepiece" && (sharedPlaymat || (layout?.sidebars?.right ?? DEFAULT_SIDEBARS.right).length > 0);
  const leaderActions = sharedPlaymat && live && giving === null
    ? me.zones.find((z) => z.name === zoneName.leader)?.cards?.flatMap((card) =>
        (activates.get(card.handle) ?? []).map((action) => (
          <button key={choiceKey(action)} type="button" className="leader-action"
            title={cardRules(infoOf(pack, card.id))} onClick={() => fire(action)}>
            {describeChoice(action, view, pack)}
          </button>
        )))
    : undefined;
  // Keep target prompts, DON!! instructions and player choices beside the controls.
  const tableChoices = (
    <>
        {attacker !== null && (
          <span role="status" title={`Choose a target for ${cardLabel(attacker)} (Esc to cancel)`} className="rounded-full border border-accent bg-accent px-2.5 text-xs font-semibold text-accent-ink">
            Choose a target for {cardLabel(attacker)} (Esc to cancel)
          </span>
        )}
        {giving !== null && sharedPlaymat && !touchOn ? (
          <div className="don-choice">
            <span role="status">{picked.length} DON!! selected</span>
            <p>Choose a Leader or Character.</p>
            <div>
              {poolRep.size > 1 && <button type="button" disabled={picked.length === poolRep.size}
                onClick={selectAllPool}>
                {allIncludeDouble ? "Select all (with Double DON!!)" : "Select all"}
              </button>}
              <button type="button" onClick={() => setPool(null)}>Clear</button>
            </div>
          </div>
        ) : giving !== null && (
          <span role="status" title={`Choose a unit to give this ${cardLabel(giving)} to (Esc to cancel)`} className="rounded-full border border-accent bg-accent px-2.5 text-xs font-semibold text-accent-ink">
            {picked.length > 1
              ? `${picked.length} ${cardLabel(giving)} selected: choose a unit to give them to (Esc to cancel)`
              : `Choose a unit to give this ${cardLabel(giving)} to (Esc to cancel)`}
          </span>
        )}
        {giving !== null && !sharedPlaymat && !touchOn && poolRep.size > 1 && (
          <button type="button" className="rounded-full border border-accent bg-surface px-2.5 text-xs font-semibold hover:bg-accent-soft" onClick={selectAllPool}>
            Select all ({poolRep.size}{allIncludeDouble ? ", with Double DON!!" : ""})
          </button>
        )}
        {poolSpent && giving === null && (
          <span role="status" data-testid="pool-spent" title={`All your ${poolName?.replace(/-/g, " ")} cards are used this turn`} className="rounded-full border border-border bg-surface px-2.5 text-xs font-semibold">
            All your {poolName?.replace(/-/g, " ")} cards are used this turn
          </span>
        )}
        {(!sideTurn || sharedPlaymat) && stripChips}
    </>
  );
  const tableStatus = (
      <div className={sideTurn ? "turn-summary" : "mat-strip"} style={natural && !sideTurn ? { height: natural.strip, minHeight: 0, flexWrap: "nowrap" } : undefined}>
        {sharedPlaymat && slots?.session}
        {turn}
        {!sharedPlaymat && tableChoices}
      </div>
  );
  const renderBoard = () => (
    <div className="board" data-layout="true" style={natural ? { width: natural.matW, height: natural.matH, margin: "0 auto", flex: "none" } : undefined}>
      {others.map(renderHalf)}
      {!sharedPlaymat && (sideTurn ? <div className="mat-strip" style={natural ? { height: natural.strip, minHeight: 0 } : undefined}>{stripChips}</div> : tableStatus)}
      {renderHalf(me)}
    </div>
  );

  /** Keep the normal hidden view until a result includes a final card list. */
  const renderOpponentHand = () => {
    const opp = others[0];
    const hand = opp?.zones.find((z) => z.name === zoneName.hand);
    const n = hand?.count ?? 0;
    // Mode indices are positions in the original hand. After the first
    // choice the engine omits that slot but keeps both cards in the hand.
    const blind = view.prompt?.purpose === "blind-hand" && view.decision_maker === view.viewer;
    const picks = new Map<number, Choice>();
    if (blind) for (const choice of view.legal_choices) {
      if (choice.type === "mode") picks.set(choice.index, choice);
    }
    const back = (i: number) => {
      const hidden = <CardBack size="fill" label="Face-down card in hand" />;
      if (!blind || mode !== "live" || !onChoose || !picks.size) return hidden;
      const choice = picks.get(i);
      return <button type="button" className="blind-back" disabled={!live || !choice}
        aria-label={choice ? describeChoice(choice, view, pack) : "Face-down card " + (i + 1) + " selected"}
        aria-pressed={!choice} onClick={() => fire(choice)}>
        {hidden}<span aria-hidden="true">{choice ? i + 1 : "✓"}</span>
      </button>;
    };
    if (revealedHand) {
      const count = revealedHand.length;
      const height = sharedPlaymat ? handCh : Math.min(oppCh, 116);
      return <section key="opponent_hand" aria-label="Opponent hand" data-count={count}
        className={`review-hand bar-box ${sharedPlaymat ? "shared-hand shared-opp-hand" : ""}`}>
        {sharedPlaymat ? <span className="shared-hand-count">Hand {count}</span> : <h2 className="bar-title">Opponent hand · {count}</h2>}
        {count ? <HandRow scroll lift={0} count={count} cw={height / RATIO} ch={height} pop={false}
          label={`Opponent hand: ${count} cards, revealed`} render={i => {
            const id = revealedHand[i]!;
            const info = infoOf(pack, id);
            return <div className="review-print" data-review-id={id}>
              <CardButton pack={pack} id={id} info={info} size="fill"
                action={{ label: "Read card", onActivate: () => setReading({ id, info }) }} />
            </div>;
          }} /> : <p className="text-center text-sm text-muted" style={{ lineHeight: `${height}px` }}>No cards in hand</p>}
      </section>;
    }
    if (sharedPlaymat) {
      const visible = new Map(blind ? [] : hand?.face_up?.map(({ pos, card }) => [pos, card]));
      return (
        <section aria-label="Opponent hand" className="shared-hand shared-opp-hand" data-count={n} data-zone-box={`${opp?.seat ?? 1}:${zoneName.hand}`} data-card-w={oppCw} data-card-h={oppCh}>
          <span className="shared-hand-count" aria-label={`Opponent hand: ${n} cards`}>Hand {n}</span>
          <div className="shared-hand-fan" style={{ height: oppCh }}>
            {n > 0 && <HandRow scroll lift={0} count={n} cw={oppCw} ch={oppCh} pop={false} label={`Opponent hand: ${n} cards`}
              anchorOf={(i) => {
                const card = visible.get(i);
                return card ? `c${card.handle}` : undefined;
              }}
              render={(i) => {
                const card = visible.get(i);
                return card
                  ? <CardButton info={infoOf(pack, card.id)} id={card.id} view={card} pack={pack} size="fill" focusable />
                  : back(i);
              }} />}
          </div>
        </section>
      );
    }
    if (rowHand) {
      const label = `Opponent hand: ${n} card${n === 1 ? "" : "s"}, face down`;
      return (
        <section key="opponent_hand" aria-label="Opponent hand" className="bar-box" data-count={n} data-zone-box={`${opp?.seat ?? 1}:${zoneName.hand}`} data-card-w={Math.round(oppCw)} data-card-h={Math.round(oppCh)}>
          <h2 className="bar-title">Opponent hand · {n}</h2>
          {n === 0 ? <p className="text-[11px] text-muted" style={{ height: oppCh }}>No cards.</p> : <HandRow scroll={touchOn} fan={0.6} lift={0} count={n} cw={oppCw} ch={oppCh} pop={false} label={label} keyOf={(i) => `back${i}`} render={back} />}
        </section>
      );
    }
    const rows = n > 8 ? 2 : 1;
    const per = Math.ceil(n / rows);
    const lines = Array.from({ length: rows }, (_, r) => Math.max(0, Math.min(per, n - r * per)));
    return (
      <section key="opponent_hand" aria-label="Opponent hand" className="bar-box" data-count={n} data-zone-box={`${opp?.seat ?? 1}:${zoneName.hand}`} data-card-w={OPP_CARD_W} data-card-h={Math.round(OPP_CARD_W * 1.4)}>
        <h2 className="bar-title">Opponent hand · {n}</h2>
        <div className="flex flex-col gap-0.5" role="group" aria-label={`Opponent hand: ${n} card${n === 1 ? "" : "s"}, face down`}>
          {lines.map((m, r) => (
            <div key={r} className="opp-row" style={{ "--m": `min(2px, calc((100cqw - ${m * OPP_CARD_W}px) / ${Math.max(m - 1, 1)}))` } as CSSProperties}>
              {Array.from({ length: m }, (_, i) => (
                <div key={i} className="opp-card">
                  {back(r * per + i)}
                </div>
              ))}
            </div>
          ))}
          {n === 0 && <p className="text-[11px] text-muted">No cards.</p>}
        </div>
      </section>
    );
  };

  /** Your hand: readable cards in two columns; click one to play it. Scrolls inside the bar when it holds many. */
  const renderYourHand = () =>
    rowHand ? (
      <section key="hand" aria-label="Your hand" className={`hand-box bar-box ${sharedPlaymat ? "shared-hand shared-own-hand" : ""}`} data-zone-box={`${view.viewer}:${zoneName.hand}`} data-card-w={myCw} data-card-h={myCh}>
        {sharedPlaymat ? <span className="shared-hand-count" aria-label={`Your hand: ${handCards.length} cards`}>Hand {handCards.length}</span> : <h2 className="bar-title">
          Your {zoneName.hand} · {handCards.length}
          {live && plays.size > 0 && !touchOn && <span className="ml-1 font-normal normal-case tracking-normal">click a card to play it</span>}
        </h2>}
        {handCards.length === 0 ? (
          <p className="text-xs text-muted" style={{ height: myCh + (sharedPlaymat ? SHARED_HAND_LIFT : 0) }}><span className="empty-hand-label">No cards in hand.</span></p>
        ) : (
          <HandRow
            scroll={touchOn || sharedPlaymat}
            lift={sharedPlaymat ? SHARED_HAND_LIFT : 14}
            raised={(i) => respondable.has(handCards[i]!.handle)}
            count={handCards.length}
            cw={myCw}
            ch={myCh}
            pop
            label={`Your ${zoneName.hand}: ${handCards.length} cards`}
            keyOf={(i) => handCards[i]!.handle}
            anchorOf={(i) => `c${handCards[i]!.handle}`}
            openAt={(i) => picker?.anchor === `c${handCards[i]!.handle}`}
            render={(i) => {
              const c = handCards[i]!;
              return <>{renderHandCard(c, true)}{pickerFor(`c${c.handle}`)}</>;
            }}
          />
        )}
      </section>
    ) : (
    <section key="hand" aria-label="Your hand" className={`hand-box ${logExpanded && sectionsHasLog ? "" : "grow"}`} data-zone-box={`${view.viewer}:${zoneName.hand}`}>
      <h2 className="bar-title">
        Your {zoneName.hand} · {handCards.length}
        {live && plays.size > 0 && <span className="ml-1 font-normal normal-case tracking-normal">click a card to play it</span>}
      </h2>
      <div className="hand-grid">
        {handCards.length === 0 && <p className="col-span-2 text-xs text-muted">No cards in hand.</p>}
        {handCards.map((c) => (
          <div key={c.handle} className="hand-card" data-anchor={`c${c.handle}`}>
            {renderHandCard(c, true)}
            {pickerFor(`c${c.handle}`)}
          </div>
        ))}
      </div>
    </section>
    );

  // Touch gestures open the card controls in the shared sidebar.
  const touchTap = useMemo<TouchTap | null>(
    () => touchOn ? {
      tapped: sel,
      select: (h) => {
        if (attacker !== null || giving !== null) return;
        if (poolSel.length > 0) setPool(null);
        setSel(h);
      },
      zoom: (h) => {
        if (!sharedPlaymat) {
          setZoom(h);
          return;
        }
        const card = idx.get(h)?.card;
        if (card) setReading({ info: infoOf(pack, card.id), id: card.id });
      },
    } : null,
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [touchOn, sel, attacker, giving, poolSel.length, sharedPlaymat, idx, pack],
  );
  const touchControls = (): ReactNode => {
    if (!touchOn) return null;
    const act = (key: string, label: string, run: () => void, primary = false) => (
      <button key={key} type="button" onClick={run} className={`touch-card-action ${primary ? "is-primary" : ""}`}>
        {label}
      </button>
    );
    const cancel = () => {
      setSelected(null);
      setPool(null);
    };
    if (attacker !== null || (giving !== null && poolMode)) {
      const list = attacker !== null ? targets : attachList.filter((c) => c.card === poolRep.get(giving!));
      const many = attacker === null && picked.length > 1;
      return (
        <div className="touch-card" data-touch-card="" data-target-panel="">
          <p className="touch-card-hint" role="status">
            Tap a highlighted target{attacker !== null ? ` for ${cardLabel(attacker)}` : many ? ` for these ${picked.length} ${cardLabel(giving!)}` : ` for this ${cardLabel(giving!)}`}.
          </p>
          <div className="touch-card-actions">
            {act("cancel", "Cancel", cancel)}
            {list.map((c) => act(choiceKey(c), `${describeChoice(c, view, pack)}${many ? ` ×${picked.length}` : ""}`, () => (attacker !== null ? fire(c) : giveSelected(c)), true))}
          </div>
        </div>
      );
    }
    const stepper = (key: string, n: number, min: number, max: number, set: (n: number) => void, text: string) => (
      <div key={key} className="touch-card-stepper" data-stepper="">
        <button type="button" aria-label="Fewer" disabled={n <= min} onClick={() => set(n - 1)} className="touch-card-action">−</button>
        <b aria-live="polite">{text}</b>
        <button type="button" aria-label="More" disabled={n >= max} onClick={() => set(n + 1)} className="touch-card-action">+</button>
      </div>
    );
    if (picked.length > 0) {
      const all = poolCards.filter((pc) => poolRep.has(pc.handle)).map((pc) => pc.handle);
      const n = picked.length;
      const name = cardLabel(picked[0]!);
      // The stepper adds more of the same card (a plain DON!! never brings the Double along); "Select all" says when it does.
      const firstId = cardId(picked[0]!);
      const same = all.filter((h) => cardId(h) === firstId || picked.includes(h));
      return (
        <div className="touch-card" data-touch-card="" data-pool-panel="">
          <div className="touch-card-actions">
            {stepper("n", n, 1, same.length, (k) => setPoolSel(k > n ? [...picked, ...same.filter((h) => !picked.includes(h)).slice(0, k - n)] : picked.slice(0, k)), `${n} × ${name}`)}
            {act("all", `Select all (${all.length}${allIncludeDouble ? ", with Double DON!!" : ""})`, selectAllPool)}
            {act("cancel", "Cancel", () => setPool(null))}
            {act("go", `Give ${n} ${name} to…`, () => setPoolMode(true), true)}
          </div>
          <p className="touch-card-hint">Tap a unit to attach, or tap more {name} to add them.</p>
        </div>
      );
    }
    const at = sel !== null ? idx.get(sel) : undefined;
    if (!at) return null;
    const own = at.seat === view.viewer;
    const buttons: ReactNode[] = [];
    if (live) {
      for (const c of plays.get(sel!) ?? []) buttons.push(act(choiceKey(c), describeChoice(c, view, pack), () => fire(c), true));
      if (own && attacks.has(sel!)) buttons.push(act("attack", "Attack", () => { setPool(null); setSelected(sel); setSel(null); }, true));
      const give = attaches.get(sel!) ?? [];
      if (own && give.length > 0) {
        const room = pack.attach && pack.attach.max_per_unit > 0 ? pack.attach.max_per_unit - (at.card.attached?.length ?? 0) : Infinity;
        // Plain DON!! by count; a format's variant (the Double DON!!) only by a button of its own.
        const plain = give.filter((c) => !isVariant(cardId(c.card)));
        const plainCount = poolCards.filter((pc) => poolRep.has(pc.handle) && !isVariant(pc.id)).length;
        if (plain.length > 0) {
          const most = Math.max(1, Math.min(plainCount, room));
          const n = Math.min(Math.max(1, giveN), most);
          const name = cardLabel(plain[0]!.card);
          const bonus = pack.attach?.bonus ? ` (+${pack.attach.bonus * n})` : "";
          if (most > 1) buttons.push(stepper("gn", n, 1, most, setGiveN, `${n} × ${name}`));
          buttons.push(act("give", `Give ${n > 1 ? `${n} ` : ""}${name}${bonus}`, () => giveUnit(sel!, n), true));
        }
        for (const c of give.filter((c) => isVariant(cardId(c.card)))) {
          buttons.push(act(choiceKey(c), `Give ${cardLabel(c.card)} (+${variants.get(cardId(c.card))})`, () => fire(c), true));
        }
      }
      for (const c of activates.get(sel!) ?? []) buttons.push(act(choiceKey(c), describeChoice(c, view, pack), () => fire(c), true));
      const selection = select.get(sel!);
      for (const response of [...(selection ? [selection] : []), ...(responses.get(sel!) ?? [])]) {
        buttons.push(act(choiceKey(response), describeChoice(response, view, pack), () => fire(response), true));
      }
    }
    const out = counterOutcome(view, pack, pending ?? [], sel!);
    const printed = { info: infoOf(pack, at.card.id), id: at.card.id };
    return (
      <div className="touch-card" data-touch-card="" data-card-panel="">
        {buttons.length > 0 && <div className="touch-card-actions">{buttons}</div>}
        {out && (
          <p className="touch-card-counter" data-counter-outcome="">
            Counter +{out.bonus}.{out.before !== null && out.after !== null ? ` Defence ${out.before} would become ${out.after}.` : ""}
          </p>
        )}
        {sharedPlaymat && <button type="button" className="touch-card-action" onClick={() => setReading(printed)}>Enlarge</button>}
        <PreviewPanel card={sharedPlaymat ? printed : { ...printed, view: at.card }} pack={pack} compact />
      </div>
    );
  };
  const zoomed = zoom !== null ? idx.get(zoom) : undefined;

  // Only public counts and the leader already visible on this player's table.
  const seatSummary = (player: PlayerView) => {
    const own = player.seat === view.viewer;
    const zone = (name?: string | null) => player.zones.find((z) => z.name === name);
    const leader = zone(pack.roles.primary_unit ?? pack.roles.leader)?.cards?.[0];
    const life = zone(pack.damage_zone);
    const hand = zone(pack.roles.hand);
    return <div className="seat-summary" data-replay={mode === "replay" || undefined} data-own={own} data-active={mode !== "finished" && view.active === player.seat}>
      <span>{mode === "replay" ? `Player ${player.seat + 1}` : own ? "You" : "Opponent"}</span>
      <strong>{leader && infoOf(pack, leader.id)?.name.replace(/"([^"]+)"/g, " “$1” ")}</strong>
      <div>{life && <span>Life <b>{life.count}</b></span>}{hand && <span>Hand <b>{hand.count}</b></span>}</div>
    </div>;
  };

  const renderPage = () => {
    const L = layout!;
    const sb = L.sidebars ?? DEFAULT_SIDEBARS;
    const selection = touchControls();
    const left = sb.left ?? [];
    const right = sb.right ?? [];
    const inPreview = left.includes("preview") || right.includes("preview");
    // A selection may outlive its card. Resolve it only from this seat's current visible cards.
    const focus = split ? attacker ?? giving ?? sel : null;
    const card = focus !== null ? idx.get(focus)?.card : undefined;
    const printed = hoveredCard ? { info: hoveredCard.info, id: hoveredCard.id } :
      card ? { info: infoOf(pack, card.id), id: card.id } : null;
    const giftConfirmation = confirmingGift && (
      <section className="prompt-box gift-guard" aria-label="Confirm DON!! attachment">
        <span className="gift-target">{cardLabel(restedGift.target)} · 1 of 2</span>
        <h2 role="status">Attach only 1 DON!!?</h2>
        <p>You can still give this {idx.get(restedGift.target)?.zone === (pack.roles.primary_unit ?? pack.roles.leader) ? "Leader" : "Character"} one more.</p>
        <Button kind="primary" autoFocus onClick={() => {
          setRestedSelection({ view, cards: restedCards });
          const next = restedGift.cards.find(h => !restedCards.includes(h));
          pageEl.current?.querySelector<HTMLButtonElement>(`button[data-card-handle="${next}"]`)?.focus();
        }}>Choose another</Button>
        <Button onClick={() => {
          setRestedSelection(null);
          onGiveRested?.(restedCards);
        }}>Attach only 1</Button>
      </section>
    );
    const fallback = giftConfirmation && !left.includes("prompt") && !right.includes("prompt")
      ? giftConfirmation : inPreview ? null : selection;
    const showRight = right.length > 0 || !!fallback;
    const part = (name: LayoutSection): ReactNode => (
      giftConfirmation && name === "prompt" ? giftConfirmation :
      giftConfirmation && name === "controls" ? null :
      sharedPlaymat && name === "preview" ? <PreviewPanel key={name} card={printed} pack={pack} stacked
        emptyHint={touchOn ? "Tap a card to preview it." : "Hover over a card to preview it."} enlargeHint={!touchOn} /> :
      sharedPlaymat && name === "log" ? <div className="shared-log" key={name}>{slots?.log}</div> :
      name === "opponent_hand" ? renderOpponentHand() : name === "hand" ? renderYourHand() :
        <Fragment key={name}>{(!sharedPlaymat && name === "preview" && selection) || slots?.[name] || null}</Fragment>
    );
    const cols = natural
      ? [left.length > 0 ? `${natural.left}px` : null, `${natural.matW}px`, showRight ? `${natural.right}px` : null].filter(Boolean).join(" ")
      : [left.length > 0 ? "var(--bar-left)" : null, "minmax(0, 1fr)", showRight ? "var(--bar-right)" : null].filter(Boolean).join(" ");
    const pageStyle: CSSProperties = natural ? { gridTemplateColumns: cols, columnGap: natural.gap, justifyContent: "center", "--mat-gap": `${natural.gap}px`, "--cw": `${natural.cw}px`, "--ch": `${natural.ch}px` } as CSSProperties : { gridTemplateColumns: cols };
    return (
      <div ref={pageEl} className={`page ${natural ? "page-natural" : ""} ${sharedPlaymat ? "page-shared" : ""}`} style={frosted ? { ...pageStyle, ...glassStyle(glass) } : pageStyle} data-glass={frosted || undefined} data-card-depth={cardDepth} data-page="true" data-touch-table={touchOn || undefined}>
        <TableBackdrop glass={frosted} />
        {left.length > 0 && <aside className="bar bar-left" aria-label="Left bar" data-adjustable={adjustable || undefined} data-log={split ? "split" : logHeight === "full" ? undefined : logHeight}>
          {sharedPlaymat && others[0] && seatSummary(others[0])}
          {left.map(part)}
          {sharedPlaymat && seatSummary(me)}
        </aside>}
        <div className={`min-h-0 min-w-0 ${natural ? "board-cell" : ""}`}>
          {sharedPlaymat ? (
            <div className="shared-board" style={{ gap: SHARED_HAND_GAP, "--shared-mat-gap": `${SHARED_MAT_GAP}px` } as CSSProperties}>
              <SolidTable.Provider value={physical && animateCards && !reducedMotion}>
                {renderOpponentHand()}
                {renderBoard()}
                {renderYourHand()}
              </SolidTable.Provider>
            </div>
          ) : renderBoard()}
        </div>
        {showRight && <aside className="bar bar-right" aria-label="Right bar" data-turn-panel={sideTurn || undefined}>
          {sideTurn && !sharedPlaymat && tableStatus}
          {sharedPlaymat ? <>
            <div className="shared-turn">
              <div className="match-turn-heading">{tableStatus}</div>
              <div className="turn-choices">{tableChoices}</div>
              {selection}
              {part("prompt")}
              {!!leaderActions?.length && <div className="leader-actions">{leaderActions}</div>}
              {part("controls")}
            </div>
          </> : <>{right.map(part)}{fallback}</>}
        </aside>}
        {animations}
        {attackArrow}
        {trashDialog}
        {pile && (final || (onlineFinal && pile.seat !== view.viewer)) && <FinalCards piles={final} reveal={onlineFinal} viewer={view.viewer} pack={pack} selection={pile} onDismiss={() => setPile(null)} />}
        {reading && <CardReader reading={reading} pack={pack} onClose={() => setReading(null)} />}
        {zoomed && (
          <div className="card-zoom" role="img" aria-label={`${infoOf(pack, zoomed.card.id)?.name ?? zoomed.card.id}, large`}>
            <div className="card-zoom-card">
              <CardFace info={infoOf(pack, zoomed.card.id)} id={zoomed.card.id} view={zoomed.card} pack={pack} size="fill" />
            </div>
          </div>
        )}
      </div>
    );
  };
  if (layout) return <TouchTapContext.Provider value={touchTap}>{renderPage()}</TouchTapContext.Provider>;


  return (
    <div className="flex h-full min-h-0 flex-col gap-2">
      {attackArrow}
      {trashDialog}
      <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto pr-0.5">
        {others.map(renderMat)}
        <div {...fieldDrop} className="flex flex-col gap-2">
          {renderMat(me)}
        </div>
      </div>
      <section aria-label="Your hand" className="shrink-0 rounded-xl border border-line bg-surface px-2 pb-1 pt-1">
        <h2 className="text-xs font-semibold">
          Your {zoneName.hand} <span className="font-normal text-muted">({myHand?.count ?? 0})</span>
          {live && plays.size > 0 && <span className="ml-2 font-normal text-muted">click a card to play it</span>}
        </h2>
        <div className="flex min-h-[160px] items-end justify-center pt-1">
          {handCards.length === 0 && <p className="text-sm text-muted">No cards in hand.</p>}
          {handCards.map((c, i) => (
            <div key={c.handle} data-anchor={`c${c.handle}`} className="relative shrink-0 hover:z-10" style={{ marginLeft: i === 0 ? 0 : overlap ? -overlap : 8 }}>
              {renderHandCard(c, false)}
              {pickerFor(`c${c.handle}`)}
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
