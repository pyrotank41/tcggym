import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { animate } from "motion";
import type { CardView, Handle, MoveView, PackInfo, PendingObs, View } from "@tcggym/engine-client";
import { useSettings } from "../app/context.tsx";
import { ANIM_MS } from "../stores/settings.ts";
import { blindSlots, ghostFace, ghostGeometry, ghostPose, planGhosts, withLifeOrigins, splitHeld, takenAnchor, takenHold, type Ghost, type Places, type Rect } from "../lib/anim.ts";
import { discardCaption, paceFlight, readingProgress } from "../lib/publicFlight.ts";
import { resourceDeck } from "../lib/cards.ts";
import { CardBack, CardFace } from "./CardFace.tsx";
import { CardEdges, useReducedMotion } from "./CardDepth.tsx";
import { usePreviewSetter } from "./Preview.tsx";

/** A card box on screen, with the quarter turn the card is drawn at (a resting card's own box is the turned outline). */
export const rectOf = (el: Element): Rect => {
  // On hover the hand scales the print inside the button, leaving its hit box unchanged.
  const print = el.closest("[data-hand-index]") && el.hasAttribute("data-card-handle") ? el.querySelector(".card-face") : null;
  const r = (print ?? el).getBoundingClientRect();
  const out: Rect = { x: r.left, y: r.top, w: r.width, h: r.height };
  const fan = el.closest(".shared-hand-fan");
  if (fan && r.height > 0) out.handCrop = Math.max(0, Math.min(1, (fan.getBoundingClientRect().top - r.top) / r.height));
  const turned = /rotate\((-?\d+)deg\)/.exec((el.closest(".z-card") as HTMLElement | null)?.style.transform ?? "");
  if (turned && el.hasAttribute("data-card-handle")) out.turn = Number(turned[1]);
  // A card drawn sideways by the layout (wider than tall, not turned by resting) is a card turned a quarter turn.
  else if (el.hasAttribute("data-card-handle") && r.width > r.height * 1.1) out.turn = 90;
  return out;
};

function slotRect(el: Element): Rect {
  const r = rectOf(el);
  return r.w > r.h * 1.1 ? { ...r, turn: 90 } : r;
}

/** Save actual card positions before the next view can empty a pile or re-space a hand or stack. */
function scan(): Map<string, Rect> {
  const m = new Map<string, Rect>();
  document.querySelectorAll("[data-card-handle]").forEach((el) => m.set(`c${(el as HTMLElement).dataset["cardHandle"]}`, rectOf(el)));
  document.querySelectorAll("[data-attached-under]").forEach((el) => m.set(`a${(el as HTMLElement).dataset["attachedUnder"]}`, rectOf(el)));
  document.querySelectorAll<HTMLElement>("[data-zone-box]").forEach((box) => {
    const zone = box.dataset["zoneBox"];
    const draw = box.dataset["draw"];
    const slots = box.querySelectorAll<HTMLElement>(draw === "pile" || draw === "stack" ? "[data-slot-index]" : "[data-hand-index]");
    slots.forEach((el, i) => {
      const rect = slotRect(el);
      if (rect.handCrop !== undefined) m.set(`fan${zone}#${i}`, rect);
      if (draw === "stack") m.set(`s${zone}#${el.dataset["slotIndex"]}`, rect);
      // A pile only paints its top card. All draws from it share the same origin.
      m.set(draw === "pile" ? `p${zone}` : `d${zone}#${slots.length - i - 1}`, rect);
    });
  });
  return m;
}

const stackBox = (seat: number, zone: string) => document.querySelector<HTMLElement>(`[data-zone-box="${seat}:${zone}"][data-draw="stack"]`);
const slotEls = (seat: number, zone: string, index: number) => document.querySelectorAll(
  `[data-zone-box="${seat}:${zone}"][data-draw="stack"] [data-slot-index="${index}"], [data-zone-box="${seat}:${zone}"] [data-hand-index="${index}"]`,
);

function livePlaces(before: Map<string, Rect>): Places {
  const nowAttached = (host: number) => {
    const all = document.querySelectorAll(`[data-attached-under="${host}"]`);
    return all.length ? rectOf(all[all.length - 1]!) : undefined;
  };
  return {
    before: (h) => before.get(`c${h}`),
    beforeSlot: (seat, zone, depth) => before.get(`p${seat}:${zone}`) ?? before.get(`d${seat}:${zone}#${depth}`),
    beforeAttached: (h) => before.get(`a${h}`),
    after: (h) => {
      const el = document.querySelector(`[data-card-handle="${h}"]`);
      return el ? rectOf(el) : undefined;
    },
    afterAttached: (h) => nowAttached(h) ?? (document.querySelector(`[data-card-handle="${h}"]`) ? rectOf(document.querySelector(`[data-card-handle="${h}"]`)!) : undefined),
    zone: (seat, zone) => {
      const el = document.querySelector(`[data-zone-box="${seat}:${zone}"]`) as HTMLElement | null;
      if (!el) return undefined;
      const pile = el.dataset["draw"] === "pile" && el.querySelector("[data-slot-index]");
      if (pile) {
        const box = rectOf(pile);
        return { box, card: { w: box.w, h: box.h } };
      }
      const w = Number(el.dataset["cardW"]);
      const h = Number(el.dataset["cardH"]);
      return { box: rectOf(el), ...(w > 0 && h > 0 ? { card: { w, h } } : {}) };
    },
    slotCount: (seat, zone) => {
      const z = stackBox(seat, zone);
      if (z) return z.querySelectorAll("[data-slot-index]").length;
      return document.querySelectorAll(`[data-zone-box="${seat}:${zone}"] [data-hand-index]`).length || undefined;
    },
    slot: (seat, zone, index) => {
      const el = slotEls(seat, zone, index)[0];
      return el ? slotRect(el) : undefined;
    },
  };
}

/** Set an attribute for a moment (CSS plays the pulse while it is there). */
function flash(els: Iterable<Element>, attr: string, ms: number) {
  for (const el of els) {
    el.removeAttribute(attr);
    // restart the CSS animation if it is already running
    void (el as HTMLElement).offsetWidth;
    el.setAttribute(attr, "");
    window.setTimeout(() => el.removeAttribute(attr), ms);
  }
}

/** What a landing does to the table: the real card bounces in, the unit it went under glows, a pile it joined pulses. */
function landed(g: Ghost) {
  // A second pulse would move the pile under a following discard.
  if (g.from.handCrop !== undefined || g.to.handCrop !== undefined) return;
  if (g.toSlot !== undefined) flash(slotEls(g.toEnd.seat, g.toEnd.zone, g.toSlot), "data-landed", 420);
  if (g.handle !== null) flash(document.querySelectorAll(`[data-card-handle="${g.handle}"]`), "data-landed", 420);
  if (g.toEnd.host !== undefined) flash(document.querySelectorAll(`[data-card-handle="${g.toEnd.host}"]`), "data-glow", 900);
  else flash(document.querySelectorAll(`[data-zone-box="${g.toEnd.seat}:${g.toEnd.zone}"][data-draw="pile"]`), "data-pulse", 480);
}

/**
 * Cards already in a stack are laid out per card, and a new card changes the spacing (and size) of the others: those cards glide from
 * where they stood to where they stand now instead of jumping. Only the zones the step moved cards into or out of are looked at.
 */
function settleStacks(moves: readonly MoveView[], before: Map<string, Rect>, ms: number, pickedZone: string, picked: number[]) {
  const zones = new Set(moves.flatMap((m) => [`${m.from.seat}:${m.from.zone}`, `${m.to.seat}:${m.to.zone}`]));
  for (const zone of zones) {
    // The hidden fan grows from its last slot. Move only the prints, so
    // positions used to land a simultaneous draw stay final and measurable.
    const hand = document.querySelector(`.shared-opp-hand[data-zone-box="${zone}"] .shared-hand-fan`);
    let original = 0;
    hand?.querySelectorAll<HTMLElement>("[data-hand-index]").forEach(slot => {
      if (zone === pickedZone) while (picked.includes(original)) original++;
      const position = original++;
      const print = slot.querySelector<HTMLElement>(".hand-pop");
      if (!print?.animate || slot.matches("[data-moving]") || slot.querySelector("[data-moving]")) return;
      const handle = slot.querySelector<HTMLElement>("[data-card-handle]")?.dataset.cardHandle;
      const old = before.get(handle ? `c${handle}` : `fan${zone}#${position}`);
      if (!old) return;
      const dx = old.x - slot.getBoundingClientRect().left;
      if (Math.abs(dx) < 0.5) return;
      print.animate([{ transform: `translateX(${dx}px)` }, { transform: "none" }],
        { duration: Math.min(ms * 0.55, 360), easing: "cubic-bezier(0.25, 0.1, 0.25, 1)" });
    });
    const box = document.querySelector(`[data-zone-box="${zone}"][data-draw="stack"]`);
    if (!box) continue;
    box.querySelectorAll<HTMLElement>("[data-slot-index]").forEach((el) => {
      if (el.hasAttribute("data-moving") || el.querySelector("[data-moving]") || typeof el.animate !== "function") return;
      const a = before.get(`s${zone}#${el.dataset["slotIndex"]}`);
      if (!a) return;
      const b = rectOf(el);
      if (Math.abs(a.x - b.x) < 1 && Math.abs(a.y - b.y) < 1 && Math.abs(a.w - b.w) < 1 && Math.abs(a.h - b.h) < 1) return;
      el.animate(
        [{ transformOrigin: "0 0", transform: `translate(${a.x - b.x}px, ${a.y - b.y}px) scale(${b.w > 0 ? a.w / b.w : 1}, ${b.h > 0 ? a.h / b.h : 1})` }, { transformOrigin: "0 0", transform: "none" }],
        { duration: Math.min(ms, 400), easing: "cubic-bezier(0.2, 0.9, 0.3, 1)" },
      );
    });
  }
}

/**
 * The cosmetic layer that makes card moves easy to follow: when an update arrives with `moves`, a ghost card flies from where the
 * card was to where it is now, on a curved path (the real card is already in place, and is only kept invisible until the ghost
 * lands). It never blocks input (ghosts ignore the pointer; the real cards stay clickable) and never changes the view. Cards the
 * viewer cannot see are ghosts of card backs, so no identity leaks. `origins` says, for one step, which identical card the player
 * really used when the engine named another one of them (the flight then starts at the card they used).
 */
export function useCardAnimations({ still = false, moves, view, pack, origins, blindPick, pending: obsPending }: { still?: boolean; blindPick?: { view: View; index: number } | null | undefined; moves: MoveView[] | undefined; view: View; pack: PackInfo; origins?: RefObject<Map<Handle, Handle>>; /** The observation's pending queue: a card taken from a hidden stack that its owner may see is shown face up in place while the question is open. */ pending?: PendingObs[] | undefined }): ReactNode {
  const reducedMotion = useReducedMotion();
  const enabled = useSettings((s) => s.cardAnimations) && !still && !reducedMotion;
  const solid = useSettings(s => s.cardDepth === "3d");
  const speed = useSettings((s) => s.animSpeed);
  const nextFlight = useRef(0);
  const [ghosts, setGhosts] = useState<{ caption: string | undefined; g: Ghost; id: number; next: View; prev: View | null }[]>([]);
  const rects = useRef(new Map<string, Rect>());
  const prevView = useRef<View | null>(null);
  const seen = useRef<MoveView[] | undefined>(moves);
  const hiding = useRef(new Map<number | string, number>());
  /** Cards still flying into each stack zone (`seat:zone`), and the count the zone showed before the first of them was hidden. */
  const pending = useRef(new Map<string, { n: number; shown: string | null }>());
  const serial = useRef(0);
  /** Cards taken from a stack and waiting for their question: their move to the hand (held until answered) and where the face-up copy was shown. */
  const held = useRef(new Map<Handle, MoveView>());
  const waitingLife = useRef(new Map<number, Rect[]>());
  const shownAt = useRef(new Map<Handle, Rect>());
  /** The stack a taken card came out of, from the step that took it (kept also when animations are off, where nothing is held). */
  const tookFrom = useRef(new Map<Handle, string>());
  const hold = takenHold(view, obsPending);
  const [flip, setFlip] = useState<{ handle: Handle; rect: Rect; face: CardView } | null>(null);

  const hideOf = (g: Ghost): { key: number | string; find: () => Iterable<Element> } | null =>
    g.toSlot !== undefined
      ? { key: `${g.toEnd.seat}:${g.toEnd.zone}#${g.toSlot}`, find: () => slotEls(g.toEnd.seat, g.toEnd.zone, g.toSlot!) }
      : g.handle !== null
        ? { key: g.handle, find: () => document.querySelectorAll(`[data-card-handle="${g.handle}"]`) }
        : null;
  const countEl = (g: Ghost) => stackBox(g.toEnd.seat, g.toEnd.zone)?.querySelector<HTMLElement>("[data-testid^='count-']") ?? null;
  const unhide = (g: Ghost | undefined) => {
    if (!g) return;
    const hide = hideOf(g);
    if (hide) {
      const n = (hiding.current.get(hide.key) ?? 1) - 1;
      if (n > 0) hiding.current.set(hide.key, n);
      else {
        hiding.current.delete(hide.key);
        for (const el of hide.find()) el.removeAttribute("data-moving");
      }
    }
    // the stack's count follows the cards that have landed
    const zone = `${g.toEnd.seat}:${g.toEnd.zone}`;
    const p = pending.current.get(zone);
    if (p) {
      p.n -= 1;
      const el = countEl(g);
      if (p.n <= 0) {
        pending.current.delete(zone);
        if (el && p.shown !== null) el.textContent = String(Number(p.shown));
      } else if (el && p.shown !== null) el.textContent = String(Number(p.shown) - p.n);
    }
  };

  useLayoutEffect(() => {
    if (!enabled) {
      nextFlight.current = 0;
      if (ghosts.length) {
        ghosts.forEach(({ g }) => unhide(g));
        setGhosts([]);
      }
    }
    const movesChanged = moves !== seen.current;
    let now: MoveView[] = moves ?? [];
    let used: Map<Handle, Handle> | undefined;
    if (movesChanged) {
      seen.current = moves;
      used = origins?.current ? new Map(origins.current) : undefined;
      origins?.current?.clear();
      // Cards taken from a stack wait for their answer: their flight to the hand starts then, from where the face-up copy stood.
      const split = enabled ? splitHeld(moves, hold.all) : { now, held: [] };
      now = split.now;
      for (const m of moves ?? []) if (m.handle != null && hold.all.includes(m.handle)) tookFrom.current.set(m.handle, m.from.zone);
      for (const m of split.held) held.current.set(m.handle!, m);
    }
    // A question was answered (or the animations were turned off): the card's wait is over. If the answer moves it again, that move
    // starts at the face-up copy; otherwise the held flight (stack to hand) starts there.
    const releases: MoveView[] = [];
    const released: Handle[] = [];
    for (const [h, m] of [...held.current]) {
      if (enabled && hold.all.includes(h)) continue;
      held.current.delete(h);
      released.push(h);
      if (enabled && !now.some((x) => x.handle === h)) releases.push({ ...m, face_from: true, face_to: true });
    }
    if (!enabled || prevView.current?.viewer !== view.viewer || (prevView.current?.result && !view.result)) {
      waitingLife.current.clear();
    }
    if ((movesChanged || releases.length > 0) && enabled && prevView.current) {
      const places = livePlaces(rects.current);
      const base = pack.game === "onepiece" && pack.damage_zone
        ? withLifeOrigins(places, now, view.viewer, pack.damage_zone, waitingLife.current) : places;
      // The engine can identify every DON!! even in its deck. Only the
      // presentation turns those cards face down. Never expose a hidden face.
      const transfers = [...now, ...releases];
      const deck = resourceDeck(pack);
      const prev = prevView.current;
      const hand = pack.roles.hand;
      const other = prev.players.find(p => p.seat !== prev.viewer);
      const count = other?.zones.find(z => z.name === hand)?.count ?? 0;
      const picking = prev.prompt?.purpose === "blind-hand" && prev.decision_maker === prev.viewer;
      const pickedZone = other?.seat + ":" + hand;
      const picked = picking && blindPick?.view === prev && prev.viewer === view.viewer
        ? blindSlots(count, prev.legal_choices, blindPick.index, transfers.filter(m =>
            m.from.seat === other?.seat && m.from.zone === hand).length) : [];
      const visible = pack.game === "onepiece" ? transfers.map(m => ({
        ...m, face_from: m.face_from && m.from.zone !== deck &&
          !(picking && m.from.seat === other?.seat && m.from.zone === hand), face_to: m.face_to && m.to.zone !== deck,
      })) : transfers;
      const plan = planGhosts(visible, { ...base,
        beforeSlot: (seat, zone, depth) => base.beforeSlot?.(seat, zone,
          seat === other?.seat && zone === hand && picked[depth] !== undefined ? count - 1 - picked[depth] : depth),
        before: (h) => shownAt.current.get(h) ?? base.before(h) }, { ms: ANIM_MS[speed], ...(used ? { origins: used } : {}) });
      if (plan.length > 0) {
        const start = performance.now();
        const fresh = plan.map((g) => {
          // Large batches still fly, but never stack labels on top of one another.
          const caption = pack.game === "onepiece" && nextFlight.current <= start + 2 * ANIM_MS[speed]
            ? discardCaption(g, view, pack) : undefined;
          if (pack.game === "onepiece" && g.faceTo && g.toEnd.seat !== view.viewer &&
              (caption || (g.fromZone === hand && g.toEnd.zone === pack.roles.board))) {
            const timing = paceFlight(start, nextFlight.current, ANIM_MS[speed], g.delay, !!caption);
            g.delay = timing.delay;
            nextFlight.current = timing.available;
          }
          return { g, caption, id: ++serial.current, next: view, prev };
        });
        for (const { g } of fresh) {
          const hide = hideOf(g);
          if (hide) {
            hiding.current.set(hide.key, (hiding.current.get(hide.key) ?? 0) + 1);
            for (const el of hide.find()) el.setAttribute("data-moving", "");
          }
          // a stack's count shows only the cards that have landed
          if (stackBox(g.toEnd.seat, g.toEnd.zone) && g.toEnd.host === undefined) {
            const zone = `${g.toEnd.seat}:${g.toEnd.zone}`;
            const el = countEl(g);
            const p = pending.current.get(zone) ?? { n: 0, shown: el?.textContent ?? null };
            p.n += 1;
            pending.current.set(zone, p);
            if (el && p.shown !== null && Number.isFinite(Number(p.shown))) el.textContent = String(Math.max(0, Number(p.shown) - p.n));
            else p.shown = null;
          }
        }
        setGhosts((cur) => [...cur, ...fresh]);
      }
      if (movesChanged && moves) settleStacks(moves, rects.current, ANIM_MS[speed], pickedZone, picked);
    }
    // A released card that no flight carries is simply shown again.
    for (const h of released) {
      shownAt.current.delete(h);
      if (!hiding.current.has(h)) document.querySelectorAll(`[data-card-handle="${h}"]`).forEach((el) => el.removeAttribute("data-moving"));
    }
    // A held card stays invisible in its destination until its question is answered.
    for (const h of held.current.keys()) document.querySelectorAll(`[data-card-handle="${h}"]`).forEach((el) => el.setAttribute("data-moving", ""));
    // The card of the open question is shown face up where it was taken from: the top slot of its stack.
    const cur = hold.current;
    if (!cur) {
      if (flip) setFlip(null);
    } else if (flip?.handle !== cur.handle) {
      const zone = tookFrom.current.get(cur.handle) ?? pack.damage_zone;
      const rect = zone ? takenAnchor(livePlaces(rects.current), cur.seat, zone) : undefined;
      if (rect) {
        shownAt.current.set(cur.handle, rect);
        setFlip({ handle: cur.handle, rect, face: cur.face });
      } else if (flip) setFlip(null);
    }
    rects.current = scan();
    prevView.current = view;
  });

  const done = (id: number) => {
    setGhosts((cur) => {
      const gone = cur.find((x) => x.id === id);
      unhide(gone?.g);
      if (gone) requestAnimationFrame(() => landed(gone.g));
      return cur.filter((x) => x.id !== id);
    });
  };
  // A cards still flying when the table goes away must not leave anything hidden.
  useEffect(
    () => () => {
      document.querySelectorAll("[data-moving]").forEach((el) => el.removeAttribute("data-moving"));
      pending.current.clear();
    },
    [],
  );

  if (ghosts.length === 0 && !flip) return null;
  const ms = ANIM_MS[speed];
  return (
    <div className="ghost-layer" aria-hidden="true" data-testid="ghost-layer">
      {flip && <TakenFlip key={flip.handle} rect={flip.rect} card={flip.face} pack={pack} ms={enabled ? Math.round(ms * 0.6) : 0} />}
      {ghosts.map(({ g, caption, id, next, prev }) => (
        <GhostCard caption={caption} key={id} solid={solid} ghost={g} ms={ms} pack={pack} face={ghostFace(g, next, prev)} onDone={() => done(id)} />
      ))}
    </div>
  );
}

// Apply the same camera to each plane. Some WebKit drawing paths flatten
// nested 3D transforms, so also cull the hidden print explicitly at 90°.
function turnSolid(el: HTMLElement, pitch: number, yaw: number) {
  el.style.setProperty("--pose", `translateZ(-1.5px) rotateX(${pitch.toFixed(2)}deg) rotateY(${yaw.toFixed(2)}deg) translateZ(1.5px)`);
  el.toggleAttribute("data-reverse", yaw >= 90);
}

/**
 * The card of an open "use its effect?" question, turned face up in place over the top of the stack it was taken from, for the
 * player who may see it (the caller only has a card for that player). It stays until the question is answered; the card then flies
 * from here. Under the layer's `aria-hidden`: the question panel already names the card. `ms` 0 = no turning (animations off).
 */
export function TakenFlip({ rect, card, pack, ms }: { rect: Rect; card: CardView; pack: PackInfo; ms: number }) {
  const preview = usePreviewSetter();
  const solid = useSettings(s => s.cardDepth === "3d");
  const turn = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = turn.current;
    if (!solid || !el) return;
    if (!ms) return turnSolid(el, 0, 0);
    turnSolid(el, 0, 180);
    const flip = animate(180, 0, { duration: ms / 1000, ease: [0.32, 0, 0.22, 1], onUpdate: yaw => turnSolid(el, 0, yaw) });
    return () => flip.stop();
  }, [solid, ms]);
  const up = rect.turn !== undefined && Math.abs(rect.turn % 180) === 90 ? { w: rect.h, h: rect.w } : { w: rect.w, h: rect.h };
  const info = pack.cards.find((c) => c.id === card.id);
  const show = (e: React.MouseEvent) => preview({ info, id: card.id, view: card }, e.currentTarget);
  return (
    <div
      className="taken-flip"
      data-testid="taken-flip"
      data-flip-ms={ms}
      style={{ left: rect.x + rect.w / 2 - up.w / 2, top: rect.y + rect.h / 2 - up.h / 2, width: up.w, height: up.h, transform: rect.turn ? `rotate(${rect.turn}deg)` : undefined }}
      onMouseEnter={show}
      onMouseLeave={() => preview(null)}
    >
      <div ref={turn} className="taken-flip-turn" style={!solid && ms > 0 ? { animationDuration: `${ms}ms` } : { animation: "none", transform: "none" }}>
        {solid && <CardEdges />}
        <div className="ghost-side" data-back="" style={solid ? undefined : { transform: "rotateY(180deg)" }}>
          <CardBack size="fill" />
        </div>
        <div className="ghost-side" data-testid="taken-flip-face">
          <CardFace info={info} id={card.id} view={card} pack={pack} size="fill" />
        </div>
      </div>
    </div>
  );
}

function GhostCard({ caption, ghost, ms, pack, face, onDone, solid }: { caption: string | undefined; solid: boolean; ghost: Ghost; ms: number; pack: PackInfo; face: ReturnType<typeof ghostFace>; onDone: () => void }) {
  const label = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const turn = useRef<HTMLDivElement>(null);
  const shadow = useRef<HTMLDivElement>(null);
  const flip = ghost.faceFrom !== ghost.faceTo;
  const geo = ghostGeometry(ghost);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    // A hand can reflow after its first measurement or scroll while the card is flying.
    // Follow the same element through the spring, without chasing it into another zone.
    const target = ghost.tuckTo ? null : ghost.toSlot !== undefined
      ? slotEls(ghost.toEnd.seat, ghost.toEnd.zone, ghost.toSlot)[0]
      : ghost.handle !== null ? document.querySelector(`[data-card-handle="${ghost.handle}"]`) : null;
    let to = ghost.to;
    const place = (t: number) => {
      if (caption && ghost.delay > 0) el.style.visibility = t === 0 ? "hidden" : "";
      if (target?.isConnected) {
        const measured = ghost.toSlot !== undefined ? slotRect(target) : rectOf(target);
        if (measured.w > 0 && measured.h > 0) to = measured;
      }
      const reading = caption ? readingProgress(t) : null;
      const p = ghostPose({ ...ghost, to }, reading?.travel ?? t);
      if (reading) {
        const { c0, up0 } = geo;
        const h = Math.min(164, window.innerHeight * .22);
        const x = window.innerWidth / 2, y = window.innerHeight * .29;
        const k = reading.lift;
        p.x += (x - c0.x - p.x) * k;
        p.y += (y - c0.y - p.y) * k;
        p.sx += (h * 5 / (7 * up0.w) - p.sx) * k;
        p.sy += (h / up0.h - p.sy) * k;
        p.rot *= 1 - k;
        p.crop *= 1 - k;
        p.lift *= 1 - k;
        if (flip) p.flip = Math.min(180, reading.travel * 360);
        if (label.current) label.current.style.opacity = String(Math.max(0, k * 5 - 4));
      }
      el.style.transform = `translate(${p.x.toFixed(2)}px, ${p.y.toFixed(2)}px) rotate(${p.rot.toFixed(2)}deg) scale(${p.sx.toFixed(4)}, ${p.sy.toFixed(4)})`;
      // a soft shadow grows as the card lifts and shrinks as it lands
      const shade = shadow.current ?? el;
      shade.style.boxShadow = `0 ${(2 + 16 * p.lift).toFixed(1)}px ${(4 + 22 * p.lift).toFixed(1)}px rgba(20, 10, 40, ${(0.12 + 0.3 * p.lift).toFixed(3)})`;
      el.style.clipPath = p.crop > 0 ? `inset(${p.crop * 100}% 0 0 0)` : "";
      el.style.opacity = p.fade >= 1 ? "" : p.fade.toFixed(3);
      if (solid && turn.current && shadow.current) {
        // The shadow narrows when only the card's edge faces the table.
        // Both angles settle at the measured pose with no residual lean.
        const yaw = flip ? p.flip : 12 * p.lift;
        const pitch = -14 * p.lift;
        turnSolid(turn.current, pitch, yaw);
        const width = Math.max(0.06, Math.abs(Math.cos(yaw * Math.PI / 180)));
        shadow.current.style.transform = `translateY(${(p.lift * 12).toFixed(1)}px) scaleX(${width.toFixed(3)})`;
      } else if (turn.current) {
        turn.current.style.transform = flip ? `perspective(700px) rotateY(${p.flip.toFixed(1)}deg)` : "";
      }
    };
    place(0);
    let ended = false;
    const end = () => {
      if (!ended) {
        ended = true;
        place(1);
        onDone();
      }
    };
    // Use a bounded glide at the upper edge. A spring would overshoot and
    // move the sleeve past its resting position.
    const timing = { delay: ghost.delay / 1000, onUpdate: place, onComplete: end };
    const run = caption
      ? animate(0, 1, { ...timing, duration: ms * 1.6 / 1000, ease: "linear" })
      : solid
      ? animate(0, 1, { ...timing, duration: ms / 1000, ease: [0.32, 0, 0.22, 1] })
      : ghost.from.handCrop !== undefined || ghost.to.handCrop !== undefined
        ? animate(0, 1, { ...timing, duration: ms * 0.8 / 1000, ease: [0.25, 0.08, 0.25, 1] })
        : animate(0, 1, { ...timing, type: "spring", duration: ms / 1000, bounce: 0.2 });
    // Safety: whatever happens to the animation, the ghost never stays on screen.
    const t = window.setTimeout(end, ghost.delay + ms * 2 + 400);
    return () => {
      // Cancelled by a re-run of the effect (development double-run) or by leaving: that is not "landed", the ghost stays.
      ended = true;
      window.clearTimeout(t);
      run.stop();
    };
    // The ghost is planned once and flies once.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const { c0, up0 } = geo;
  const deck = resourceDeck(pack);
  const sideOf = (shown: boolean, back = false) => (
    <div className="ghost-side" data-back={back || undefined} style={back && !solid ? { transform: "rotateY(180deg)" } : undefined}>
      {shown && face ? <CardFace info={pack.cards.find((c) => c.id === face.id)} id={face.id} view={face} pack={pack} size="fill" /> : <CardBack size="fill" resource={deck !== undefined && (ghost.fromZone === deck || ghost.toEnd.zone === deck)} />}
    </div>
  );
  return (
    <>
    {caption && <div ref={label} className="public-flight-caption">{caption}</div>}
    <div ref={box} className="ghost" data-ghost={ghost.handle ?? "hidden"} data-delay={ghost.delay} style={{ left: c0.x - up0.w / 2, top: c0.y - up0.h / 2, width: up0.w, height: up0.h }}>
      {solid && <div ref={shadow} className="flight-shadow" />}
      <div ref={turn} className="ghost-turn">
        {solid && <CardEdges />}
        {/* The back is drawn whenever the viewer has no face for it; a face only when the move gave this card's handle and a view shows it. */}
        {flip ? (
          <>
            {sideOf(ghost.faceFrom)}
            {sideOf(ghost.faceTo, true)}
          </>
        ) : (
          sideOf(ghost.faceFrom || ghost.faceTo)
        )}
      </div>
    </div>
    </>
  );
}
