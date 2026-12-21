import type { CardView, Handle, MoveView, PendingObs, View } from "@tcggym/engine-client";

/**
 * Card-move animation planning: pure arithmetic from the step's `moves` list (made by the app layer, already cut down to what the
 * viewer may know) and the places of the cards on screen. Nothing here knows a game. A card the viewer cannot see has no handle in
 * the list and is planned as a back; a card is drawn with its face only when the list gives its handle (`face_from` / `face_to`).
 */

/** Most moves flown for one update; when a step moves more cards, the first ones fly (quickly, one after another) and the rest snap. */
export const MAX_ANIMATED = 12;
/** Pause between the launches of the cards of one step (ms), the most the whole stagger may take as a share of one flight, and the quick step used above the cap. */
export const STAGGER_MS = 80;
export const STAGGER_SHARE = 0.25;
export const STAGGER_QUICK_MS = 25;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
  /** Quarter turns of the card drawn in this box, in degrees (a resting card or a sideways one); the box itself is the turned card's outline. */
  turn?: number;
  /** Upper hand only. Zero means the entire sleeve fits inside the board. */
  handCrop?: number;
}

/** Where things are on screen. Every lookup may say "not there" (undefined). */
export interface Places {
  /** A card's box as of the screen before this update. */
  before(handle: Handle): Rect | undefined;
  /** The box of a unit's attached cards as of before this update (the last one shown). */
  beforeAttached(host: Handle): Rect | undefined;
  /** A card's box on the screen now. */
  after(handle: Handle): Rect | undefined;
  /** The box of the cards attached to a unit now (the last one). */
  afterAttached(host: Handle): Rect | undefined;
  /** A zone's box now, and the size of one card in it. */
  zone(seat: number, zone: string): { box: Rect; card?: { w: number; h: number } } | undefined;
  /** Previous visible position, counting from the top of a stack or the end of a hidden hand. */
  beforeSlot?(seat: number, zone: string, depth: number): Rect | undefined;
  /** Number of visible slots in a hand or stack, if present. */
  slotCount?(seat: number, zone: string): number | undefined;
  /** For a hand or stack: the box of slot `index` as laid out now (where a card that ends in that slot sits). */
  slot?(seat: number, zone: string, index: number): Rect | undefined;
}

export interface Ghost {
  counterValue?: number;
  key: string;
  /** Set only for a card the viewer may see (it is drawn with its face at one end or both). */
  handle: Handle | null;
  from: Rect;
  to: Rect;
  faceFrom: boolean;
  faceTo: boolean;
  /** Public zone name for choosing the correct card back. */
  fromZone: string;
  /** Where it lands: the seat and zone, and the unit it goes under when it is attached to one. */
  toEnd: { seat: number; zone: string; host?: Handle };
  /** A card without a visible handle in its destination hand or stack: the slot it ends in (the real card of that slot stays hidden until it lands). */
  toSlot?: number;
  /** The card goes under a unit (it lands there, or leaves from there): it is drawn at card shape, not squeezed into the unit's thin strip, and fades into / out of it. */
  tuckTo: boolean;
  tuckFrom: boolean;
  /** How long after the step starts this card launches (ms), so cards of one step follow each other. */
  delay: number;
}

export interface PlanOptions {
  /** Most ghosts for one step. */
  max?: number;
  /** Flight time of one card (ms); the stagger is cut so the whole step stays within a quarter longer than this. */
  ms?: number;
  /**
   * Identical cards are interchangeable, so the engine names one of them (`handle`); when the player clicked or dragged another, the
   * flight starts at the one they used. Maps the engine's handle to the card the player actually used.
   */
  origins?: ReadonlyMap<Handle, Handle>;
}

const centred = (box: Rect, size: { w: number; h: number }): Rect => ({ x: box.x + (box.w - size.w) / 2, y: box.y + (box.h - size.h) / 2, w: size.w, h: size.h });

/** One card-sized box at the middle of a zone's box, when the zone has no card to point at (the zone's own card size, else the other end's). */
function inZone(z: { box: Rect; card?: { w: number; h: number } }, like?: { w: number; h: number }): Rect {
  const size = z.card ?? (like ? uprightOf(like) : { w: z.box.w, h: z.box.h });
  // A zone whose cards are drawn sideways (a card wider than tall): the card travelling there or from there is turned a quarter turn.
  return { ...centred(z.box, size), ...(z.card && size.w > size.h * 1.1 ? { turn: 90 } : {}) };
}

/** The launch pause between cards for `n` cards that fly for `ms` each: 80 ms, cut so the whole step is at most a quarter longer than one flight. */
export function staggerStep(n: number, ms: number, over = false): number {
  if (n <= 1) return 0;
  const step = over ? STAGGER_QUICK_MS : STAGGER_MS;
  return Math.min(step, (ms * STAGGER_SHARE) / (n - 1));
}

/** How much of a card's size a card tucked under a unit is drawn at. */
export const TUCK_SCALE = 0.7;
/** A card-shaped box centred on `strip`, at TUCK_SCALE of the card `like`. */
function tucked(strip: Rect, like: Rect): Rect {
  const up = uprightOf(like);
  const w = up.w * TUCK_SCALE;
  const h = up.h * TUCK_SCALE;
  return { x: strip.x + strip.w / 2 - w / 2, y: strip.y + strip.h / 2 - h / 2, w, h };
}

/** Damage checks have no visible zone. Remember just the public Life slots
 * until the opponent's decision, including a batch of damage. A Trigger
 * consumes its slot too, without inventing any transfer to the hand. */
export function withLifeOrigins(places: Places, moves: readonly MoveView[], viewer: number, life: string, waiting: Map<number, Rect[]>): Places {
  const origins = new Map<number, Rect[]>();
  const depths = new Map<number, number>();
  for (const { from, to } of moves) {
    if (from.seat === viewer || from.seat !== to.seat) continue;
    const seat = from.seat;
    if (from.zone === "damage-check") {
      const queue = waiting.get(seat);
      const origin = queue?.shift();
      if (origin) origins.set(seat, [...(origins.get(seat) ?? []), origin]);
      if (!queue?.length) waiting.delete(seat);
    }
    if (from.zone !== life) continue;
    const depth = depths.get(seat) ?? 0;
    depths.set(seat, depth + 1);
    if (to.zone !== "damage-check") continue;
    const slot = places.beforeSlot?.(seat, life, depth);
    if (slot) waiting.set(seat, [...(waiting.get(seat) ?? []), slot]);
  }
  return { ...places, beforeSlot: (seat, zone, depth) =>
    zone === "damage-check" && seat !== viewer
      ? origins.get(seat)?.[depth] : places.beforeSlot?.(seat, zone, depth) };
}

/** The ghosts for one update: one per move that can be placed at both ends, staggered; moves past the cap are left out (they snap). */
export function planGhosts(moves: readonly MoveView[] | undefined, places: Places, opts: PlanOptions | number = {}): Ghost[] {
  const o: PlanOptions = typeof opts === "number" ? { max: opts } : opts;
  const max = o.max ?? MAX_ANIMATED;
  if (!moves || moves.length === 0) return [];
  const out: Ghost[] = [];
  // Unidentified arrivals use the new slots in deal order. Identified cards always use their actual position.
  const stackKey = (m: MoveView) => `${m.to.seat}:${m.to.zone}`;
  const flown = new Map<string, number>();
  for (const m of moves.slice(0, max)) {
    if (m.to.host === undefined && places.slotCount?.(m.to.seat, m.to.zone) !== undefined) flown.set(stackKey(m), (flown.get(stackKey(m)) ?? 0) + 1);
  }
  const rank = new Map<string, number>();
  const departures = new Map<string, number>();
  moves.slice(0, max).forEach((m, i) => {
    const h = m.handle ?? null;
    let from: Rect | undefined;
    if (h !== null) {
      const used = o.origins?.get(h);
      from = (m.from.host !== undefined ? places.beforeAttached(m.from.host) : undefined) ?? (used !== undefined ? places.before(used) : undefined) ?? places.before(h);
    }
    if (m.from.host === undefined && places.beforeSlot) {
      const source = `${m.from.seat}:${m.from.zone}`;
      const depth = departures.get(source) ?? 0;
      departures.set(source, depth + 1);
      from ??= places.beforeSlot(m.from.seat, m.from.zone, depth);
    }
    let to: Rect | undefined;
    if (h !== null) to = (m.to.host !== undefined ? places.afterAttached(m.to.host) : undefined) ?? places.after(h);
    // The visible destination takes precedence over the slot assigned in deal order.
    let toSlot: number | undefined;
    if (m.to.host === undefined && flown.has(stackKey(m))) {
      const r = rank.get(stackKey(m)) ?? 0;
      rank.set(stackKey(m), r + 1);
      const idx = (places.slotCount?.(m.to.seat, m.to.zone) ?? 0) - flown.get(stackKey(m))! + r;
      const box = idx >= 0 ? places.slot?.(m.to.seat, m.to.zone, idx) : undefined;
      if (box && to === undefined) {
        to = box;
        toSlot = idx;
      }
    }
    const zf = places.zone(m.from.seat, m.from.zone);
    const zt = places.zone(m.to.seat, m.to.zone);
    from ??= zf ? inZone(zf, to) : undefined;
    to ??= zt ? inZone(zt, from) : undefined;
    if (!from || !to) return;
    // A card going under (or coming out from under) a unit keeps its shape: it shrinks a little and ends centred on the unit's strip.
    const tuckTo = m.to.host !== undefined;
    const tuckFrom = m.from.host !== undefined;
    if (tuckTo) to = tucked(to, from);
    if (tuckFrom) from = tucked(from, to);
    // A card that did not really travel (same box, same size, same turn) needs no ghost.
    if (Math.abs(from.x - to.x) < 2 && Math.abs(from.y - to.y) < 2 && Math.abs(from.w - to.w) < 2 && Math.abs(from.h - to.h) < 2 && (from.turn ?? 0) === (to.turn ?? 0)) return;
    out.push({
      key: `${i}:${h ?? "hidden"}:${m.from.zone}>${m.to.zone}`,
      handle: h,
      ...(m.counterValue ? { counterValue: m.counterValue } : {}),
      from,
      to,
      faceFrom: h !== null && m.face_from,
      faceTo: h !== null && m.face_to,
      tuckTo,
      tuckFrom,
      fromZone: m.from.zone,
      toEnd: { seat: m.to.seat, zone: m.to.zone, ...(m.to.host !== undefined ? { host: m.to.host } : {}) },
      ...(toSlot !== undefined ? { toSlot } : {}),
      delay: 0,
    });
  });
  const step = staggerStep(out.length, o.ms ?? 800, moves.length > max);
  out.forEach((g, k) => (g.delay = Math.round(k * step)));
  return out;
}

/** The size of the card drawn in a box when it stands upright (a turned card's box has width and height swapped). */
const uprightOf = (r: { w: number; h: number; turn?: number }): { w: number; h: number } => (Math.abs((r.turn ?? 0) % 180) === 90 ? { w: r.h, h: r.w } : { w: r.w, h: r.h });

export interface GhostPose {
  /** Offset of the card's centre from where it starts (px). */
  x: number;
  y: number;
  /** Size relative to the starting size, per axis, applied before the turn. */
  sx: number;
  sy: number;
  /** Turn in degrees. */
  rot: number;
  /** 0..1 how high the card is lifted (peaks mid-flight); sets the extra size and the shadow. */
  lift: number;
  /** Turn over, degrees from 0 (the starting side) to 180 (the landing side). 0 when the card keeps its side. */
  flip: number;
  /** Opacity: 1, less while a card fades into (or out of) the unit it is tucked under. */
  fade: number;
  crop: number;
}

/** The ghost's box as laid out at the start: its upright size and centre, and the same at the end. */
export function ghostGeometry(g: Pick<Ghost, "from" | "to">) {
  const up0 = uprightOf(g.from);
  const up1 = uprightOf(g.to);
  return {
    up0,
    up1,
    c0: { x: g.from.x + g.from.w / 2, y: g.from.y + g.from.h / 2 },
    c1: { x: g.to.x + g.to.w / 2, y: g.to.y + g.to.h / 2 },
    rot0: g.from.turn ?? 0,
    rot1: g.to.turn ?? 0,
  };
}

/** How far the path bulges off the straight line, as a share of its length, and the most it may bulge (px). */
export const ARC_SHARE = 0.22;
export const ARC_MAX = 150;

/**
 * Where the card is `t` of the way along its flight (0 at launch, 1 at landing; a spring may go a little past 1 and settle back).
 * The path is a curve that bulges upward, not a straight line; the card grows and lifts mid-flight, turns smoothly between its start
 * and end turn, and turns over when `flips`.
 */
export function ghostPose(g: Pick<Ghost, "from" | "to" | "faceFrom" | "faceTo"> & Partial<Pick<Ghost, "tuckTo" | "tuckFrom">>, t: number): GhostPose {
  const { up0, up1, c0, c1, rot0, rot1 } = ghostGeometry(g);
  const dx = c1.x - c0.x;
  const dy = c1.y - c0.y;
  const dist = Math.hypot(dx, dy);
  // The upper hand opens onto the mat. Its outward arc would run behind
  // the title bar, especially for hand-to-trash moves across the top row.
  const upper = g.from.handCrop !== undefined || g.to.handCrop !== undefined;
  // Other moves lift towards the top of the board.
  let nx = -dy;
  let ny = dx;
  if (ny > 0 || (ny === 0 && nx > 0)) {
    nx = -nx;
    ny = -ny;
  }
  const len = Math.hypot(nx, ny) || 1;
  const bulge = Math.min(ARC_MAX, dist * ARC_SHARE);
  const cx = dx / 2 + (upper ? 0 : (nx / len) * bulge * 2);
  const cy = dy / 2 + (upper ? Math.min(up0.h, up1.h, dist * 0.24) : (ny / len) * bulge * 2);
  const u = 1 - t;
  const clamped = Math.min(1, Math.max(0, t));
  const lift = Math.sin(Math.PI * clamped);
  // Clip against the same fixed ceiling as the hand, even during the lift.
  const y = 2 * u * t * cy + t * t * dy;
  const sy = (1 + (up1.h / up0.h - 1) * t) * (1 + 0.12 * lift);
  const hand = g.from.handCrop !== undefined ? g.from : g.to;
  const ceiling = hand.y + hand.h * (hand.handCrop ?? 0);
  const height = up0.h * sy;
  const top = c0.y + y - height / 2;
  return {
    x: 2 * u * t * cx + t * t * dx,
    y,
    sx: (1 + (up1.w / up0.w - 1) * t) * (1 + 0.12 * lift),
    sy,
    rot: rot0 + (rot1 - rot0) * t,
    lift,
    crop: upper && height > 0 ? Math.min(1, Math.max(0, (ceiling - top) / height)) : 0,
    flip: g.faceFrom !== g.faceTo ? 180 * clamped : 0,
    fade: Math.min(g.tuckTo ? 1 - Math.min(1, Math.max(0, (t - 0.72) / 0.28)) : 1, g.tuckFrom ? Math.min(1, Math.max(0, t / 0.28)) : 1),
  };
}

/** Find a card (a unit's attached cards included) in a view. */
export function findCard(view: View | null | undefined, handle: Handle): CardView | undefined {
  const inCard = (c: CardView): CardView | undefined => (c.handle === handle ? c : c.attached?.map(inCard).find((x) => x));
  for (const p of view?.players ?? []) {
    for (const z of p.zones) {
      for (const c of z.cards ?? []) {
        const f = inCard(c);
        if (f) return f;
      }
      for (const u of z.face_up ?? []) {
        const f = inCard(u.card);
        if (f) return f;
      }
    }
  }
  return undefined;
}

/** What a ghost draws: the card's face (only when the move gave its handle and a view shows it), else a back. */
export function ghostFace(g: Ghost, next: View | null, prev: View | null): CardView | null {
  if (g.handle === null || (!g.faceFrom && !g.faceTo)) return null;
  return findCard(next, g.handle) ?? findCard(prev, g.handle) ?? null;
}

/**
 * A card just taken from a hidden stack and waiting for its owner's yes/no. The observation names it (`source`) only for the player
 * who may see it, so this is empty for everyone else: the opponent never gets a face, a handle or an overlay. `current` is the one the
 * open question is about (the last queued entry, as the prompt panel reads it); `all` are every such card the viewer may see
 * (their moves into the hand wait until each question is answered).
 */
export interface TakenHold {
  current: { handle: Handle; seat: number; face: CardView } | null;
  all: Handle[];
}
export function takenHold(view: View | null | undefined, pending: readonly PendingObs[] | undefined): TakenHold {
  const none: TakenHold = { current: null, all: [] };
  if (!view || !pending || view.prompt?.purpose !== "taken") return none;
  const mine = pending.filter((p): p is Extract<PendingObs, { kind: "taken" }> => p.kind === "taken" && p.source !== null && p.card !== null && p.player === view.viewer);
  const seen = mine.filter((p) => findCard(view, p.source!) !== undefined);
  if (seen.length === 0) return none;
  const last = seen[seen.length - 1]!;
  return { current: { handle: last.source!, seat: last.player, face: findCard(view, last.source!)! }, all: seen.map((p) => p.source!) };
}

/** Split a step's moves: the moves of the held cards wait (they fly when their question is answered), the rest fly now. */
export function splitHeld(moves: readonly MoveView[] | undefined, held: readonly Handle[]): { now: MoveView[]; held: MoveView[] } {
  const set = new Set(held);
  const out = { now: [] as MoveView[], held: [] as MoveView[] };
  for (const m of moves ?? []) (m.handle != null && set.has(m.handle) ? out.held : out.now).push(m);
  return out;
}

/** Where a taken card is shown while its question is open: the top slot of the stack it came out of (or the middle of the stack's box when it is now empty). */
export function takenAnchor(places: Places, seat: number, zone: string): Rect | undefined {
  const prior = places.beforeSlot?.(seat, zone, 0);
  if (prior) return prior;
  const n = places.slotCount?.(seat, zone);
  if (n !== undefined && n > 0) return places.slot?.(seat, zone, n - 1);
  const z = places.zone(seat, zone);
  return z ? inZone(z) : undefined;
}

/** How far a flip has turned (degrees, 180 = back, 0 = face) after `t` of its time; 0..1. The card starts showing its back and ends face up. */
export const flipAngle = (t: number): number => 180 * (1 - Math.min(1, Math.max(0, t)));

// Only positions known to the picker. Each move departs from the original
// fan, before either back was removed. Do not infer a choice on replay.
export function blindSlots(count: number, options: View["legal_choices"], last: number, departures: number) {
  const offered = new Set(options.flatMap(c => c.type === "mode" ? [c.index] : []));
  if (!offered.has(last) || last < 0 || last >= count || departures < 1 || departures > 2) return [];
  const chosen = Array.from({ length: count }, (_, i) => i).filter(i => !offered.has(i));
  chosen.push(last);
  return chosen.length === departures ? chosen : [];
}
