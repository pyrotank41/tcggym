import type { BoardLayout, LayoutPlacement } from "@tcggym/engine-client";

/**
 * Board geometry: where every zone of one seat's half of the table goes, and how big and how far apart its cards are.
 * Pure arithmetic from the pack's layout.json and the size of the half, so it is the same in the app, in tests and
 * in the replay viewer, and a layout never needs pixel sizes of its own. Nothing here knows a game.
 *
 * Rules the numbers follow:
 *  - One card size for the whole board (`ch`, the card height): the largest at which every zone still fits.
 *  - The grid's rows are given the height their cards need (a row of characters with cards attached under them
 *    needs more than a plain row); what is left over is shared by the layout's row weights.
 *  - Cards in a row, fan or stack touch when they fit. When they do not, they overlap only as much as needed (at most
 *    the placement's `overlap`), and when even that is not enough they get smaller. So a zone's cards never leave its box.
 *  - The far half is the same arithmetic mirrored half a circle. Cards are not turned (only mirrored in position).
 */

/** Height / width of a card. */
export const RATIO = 1.4;
/** Padding inside a half, gap between cells, padding inside a zone, gap between touching cards (px). */
export const PAD = 4;
export const GAP = 4;
export const INSET = 2;
export const TOUCH = 3;
/** Height reserved for a zone's caption. */
export const LABEL_H = 13;
/** How far an attached card shows past the unit, how many are shown at that size, and the button row under a unit. */
export const PEEK = 6;
export const PEEKS = 3;
export const BTN_H = 16;
/** The least of a card that stays visible when cards overlap (px). */
export const MIN_VISIBLE = 5;
/** Smallest card height the board will draw. */
export const MIN_CH = 24;
/** Preferred overlap of a fan or stack when there is room (the placement's `overlap` is the most it may reach). */
export const PREFERRED_OVERLAP = 0.5;
/** `fit: natural`: the gap between rows, as a fraction of the card height (the signed-off drawing: 6 of 44), and the offset of an attached card behind its unit, as a fraction of the card width (6 of 31). */
export const NATURAL_ROW_GAP = 0.13;
export const BEHIND_OFFSET = 0.19;
/** `fit: natural`: the gap between zones that sit side by side, as a fraction of the card width, with its least and most (px). */
export const NATURAL_COL_GAP = 0.08;
export const NATURAL_COL_GAP_MIN = 6;
export const NATURAL_COL_GAP_MAX = 12;
export const naturalColGap = (ch: number) => Math.min(NATURAL_COL_GAP_MAX, Math.max(NATURAL_COL_GAP_MIN, (NATURAL_COL_GAP * ch) / RATIO));

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Sizes and starting positions of weighted tracks (columns or rows) that share `total` after the gaps. */
export function tracks(weights: number[], total: number, gap: number, minimum: number[] = []): { pos: number[]; size: number[] } {
  const free = Math.max(0, total - gap * (weights.length - 1));
  const sum = weights.reduce((a, b) => a + b, 0) || 1;
  // Tracks that need at least `minimum[i]` get it first; the rest shares what is left by weight.
  const need = weights.map((_, i) => Math.max(0, minimum[i] ?? 0));
  const needSum = need.reduce((a, b) => a + b, 0);
  const left = Math.max(0, free - needSum);
  const size = weights.map((w, i) => need[i]! + (left * w) / sum);
  const pos: number[] = [];
  let at = 0;
  for (const s of size) {
    pos.push(at);
    at += s + gap;
  }
  return { pos, size };
}

export interface Spec {
  zone: string;
  draw: LayoutPlacement["draw"];
  /** Card size relative to the board's card size. */
  sz: number;
  sideways: boolean;
  rotates: boolean;
  /** Most a card may be covered by its neighbour (0 for a row unless the placement says more). */
  overlap: number;
  attached: boolean;
  /** `attached: behind`: one attached card drawn behind the unit, offset equally right and down. */
  behind: boolean;
  /** Card widths the zone hangs outside the board's edge. */
  overhang: number;
  slots: number;
  captioned: boolean;
  align: "start" | "center" | "end";
}

export function specOf(pl: LayoutPlacement, capacity: number | null): Spec {
  const draw = pl.draw;
  return {
    zone: pl.zone,
    draw,
    sz: pl.card_size ?? 1,
    sideways: pl.orientation === "sideways",
    rotates: (pl.rest ?? "rotate") === "rotate",
    overlap: pl.overlap ?? (draw === "row" || draw === "pile" ? 0 : 0.85),
    attached: pl.attached === "under" || pl.attached === "behind",
    behind: pl.attached === "behind",
    overhang: pl.overhang ?? 0,
    slots: draw === "row" ? (pl.slots ?? capacity ?? 1) : draw === "stack" ? (pl.slots ?? 1) : 1,
    captioned: pl.label !== false,
    align: pl.align ?? "center",
  };
}

/** Width and height of one card of this placement for a board card height `ch`. */
export function cardBox(s: Spec, ch: number): { w: number; h: number } {
  const t = ch * s.sz;
  return s.sideways ? { w: t, h: t / RATIO } : { w: t / RATIO, h: t };
}

/** Space under a unit for its attached cards and for its button row (0 when the placement draws no attached cards). */
export function attachReserve(s: Spec): number {
  return s.attached && !s.behind ? PEEK * PEEKS + BTN_H : 0;
}

/** Width a slot of this placement must hold: a resting card turned a quarter turn is as wide as it is tall. */
export function slotWidth(s: Spec, ch: number): number {
  const b = cardBox(s, ch);
  return s.rotates ? Math.max(b.w, b.h) : b.w;
}

/** Height a zone's cards need (one line of cards, with the caption and the attached cards' room). */
export function neededHeight(s: Spec, ch: number): number {
  const b = cardBox(s, ch);
  const stackRoom = s.draw === "stack" ? (s.slots - 1) * Math.max(MIN_VISIBLE, b.h * (1 - s.overlap)) : 0;
  return b.h + stackRoom + attachReserve(s) + (s.captioned ? LABEL_H : 0) + 2 * INSET;
}

/** Fit `n` cards of footprint `f` along `avail`: the distance between neighbours and a shrink factor (1 = full size). */
export function fit1D(avail: number, n: number, f: number, preferredOverlap: number, maxOverlap: number): { pitch: number; scale: number } {
  if (n <= 1) return { pitch: f, scale: f > avail && f > 0 ? Math.max(avail, 1) / f : 1 };
  const touching = preferredOverlap <= 0;
  const preferred = touching ? f + TOUCH : f * (1 - Math.min(preferredOverlap, maxOverlap));
  const room = (avail - f) / (n - 1);
  const lowest = Math.max(MIN_VISIBLE, f * (1 - maxOverlap) + (maxOverlap <= 0 ? TOUCH : 0));
  if (room >= preferred) return { pitch: preferred, scale: 1 };
  if (room >= lowest) return { pitch: room, scale: 1 };
  // Not even the most overlap is enough: the cards get smaller so they still fit inside the box.
  const scale = Math.min(1, Math.max(avail, 1) / (f + (n - 1) * lowest));
  return { pitch: lowest * scale, scale };
}

export interface ZoneGeom {
  spec: Spec;
  /** The zone's cell in the half (already mirrored for the far half). */
  rect: Rect;
  /** Where the caption goes: under the cards, or above them in the far half. */
  captionTop: boolean;
  /** The slots (cards of a row or fan, one for a pile), in the zone's own coordinates (already mirrored for the far half). */
  slots: Slot[];
  /** Card size actually used in this zone (px), after any shrinking. */
  card: { w: number; h: number };
  flip: boolean;
  /**
   * The visible frame in the zone's own coordinates (mirrored for the far half). Row zones: the whole cell. Piles and stacks: only
   * as wide as their content (card, plus the room of an attached card drawn behind it) plus INSET each side, in the cell's full
   * height. It never moves a card: cards are placed in the cell, the frame is only drawn.
   */
  frame: Rect;
  /** The frame while a card of the zone has an attached card behind it: it also holds the attached card's offset (both sides, so it stays centred). */
  frameAttached: Rect;
  /** The frame while a pile's card rests (a card turned a quarter turn is as wide as it is tall); centred like `frame`. */
  frameRested: Rect;
}

export interface Slot {
  index: number;
  /** The card's box when upright and not resting. */
  box: Rect;
  /** Centre of a resting (turned) card, which is not the box's centre when units hang their attached cards below. */
  restCenter: { x: number; y: number };
  /** Width of the slot (the button row under a unit is as wide). */
  width: number;
}

export interface HalfGeom {
  /** Board card height and width (px). */
  ch: number;
  cw: number;
  zones: Map<string, ZoneGeom>;
  width: number;
  height: number;
  /** Free space beside the anchor zone's row, where the small phase list may go (already mirrored for the far half), or null. */
  phaseRect: Rect | null;
}

const mirrorRect = (r: Rect, w: number, h: number): Rect => ({ x: w - r.x - r.w, y: h - r.y - r.h, w: r.w, h: r.h });

/** The cell of a placement's columns for a set of column tracks. */
function colSpan(cols: { pos: number[]; size: number[] }, pl: LayoutPlacement) {
  const c0 = pl.col;
  const c1 = pl.col + (pl.col_span ?? 1) - 1;
  return { x: cols.pos[c0]!, w: cols.pos[c1]! + cols.size[c1]! - cols.pos[c0]! };
}

/** The largest card height at which every zone fits the width of its columns. */
function maxChForWidth(layout: BoardLayout, specs: Spec[], cols: { pos: number[]; size: number[] }, width: number): number {
  void width;
  let chW = Infinity;
  layout.zones.forEach((pl, i) => {
    const s = specs[i]!;
    const availW = colSpan(cols, pl).w - 2 * INSET;
    const k = cardBox(s, 1); // size per unit of ch
    if (s.draw === "stack" && ((s.sideways && s.slots === 1) || s.overhang > 0)) return;
    const main = Math.max(k.w, s.rotates ? k.h : 0);
    if (s.draw === "row") {
      const n = s.slots;
      const g = s.overlap <= 0 ? TOUCH : 0;
      const per = slotWidth(s, 1) * (1 + (n - 1) * (1 - s.overlap));
      chW = Math.min(chW, (availW - (n - 1) * g) / per);
    } else {
      chW = Math.min(chW, availW / main);
    }
  });
  return chW;
}

/** The largest card height at which the zones fit `width` when the gap between columns itself depends on the card size. */
function chForWidth(layout: BoardLayout, specs: Spec[], width: number, natural: boolean): number {
  if (!natural) return maxChForWidth(layout, specs, tracks(layout.columns, width, GAP), width);
  const fits = (ch: number) => maxChForWidth(layout, specs, tracks(layout.columns, width, naturalColGap(ch)), width) >= ch;
  let lo = 0;
  let hi = 6000;
  for (let i = 0; i < 50; i++) {
    const mid = (lo + hi) / 2;
    if (fits(mid)) lo = mid;
    else hi = mid;
  }
  return lo;
}

/**
 * `fit: natural`: the size of ONE half (inner size, inside its padding) that holds rows of exactly one card in the largest card
 * size the box allows. Height-limited when the box is wide, width-limited when it is narrow; the half never exceeds the box.
 */
export function naturalHalfSize(layout: BoardLayout, boxW: number, boxH: number, capacity: Record<string, number | null> = {}, handRows = 0): { w: number; h: number; ch: number } {
  const specs = layout.zones.map((pl) => specOf(pl, capacity[pl.zone] ?? null));
  const nr = layout.rows.length;
  const gapY = (ch: number) => Math.max(2, Math.round(NATURAL_ROW_GAP * ch));
  const rowsH = (ch: number) => {
    const need = new Array<number>(nr).fill(0);
    layout.zones.forEach((pl, i) => {
      if ((pl.row_span ?? 1) === 1) need[pl.row] = Math.max(need[pl.row]!, neededHeight(specs[i]!, ch));
    });
    return need.reduce((a, b) => a + b, 0) + gapY(ch) * (nr - 1);
  };
  // The width at which the columns hold cards of height `ch` (the fit is linear in the width, so a bisection is exact enough).
  const widthFor = (ch: number) => {
    let lo = 20;
    let hi = 6000;
    for (let i = 0; i < 40; i++) {
      const mid = (lo + hi) / 2;
      if (maxChForWidth(layout, specs, tracks(layout.columns, mid, naturalColGap(ch)), mid) >= ch) hi = mid;
      else lo = mid;
    }
    return hi;
  };
  const largest = (fits: (ch: number) => boolean) => {
    let lo = MIN_CH;
    let hi = 600;
    if (fits(hi)) return hi;
    if (!fits(lo)) return lo;
    for (let i = 0; i < 40; i++) {
      const mid = (lo + hi) / 2;
      if (fits(mid)) lo = mid;
      else hi = mid;
    }
    return lo;
  };
  // The shared page reserves a fraction of a card height per half for its hands.
  const ch = Math.floor(largest((c) => Math.ceil(rowsH(c)) + handRows * c <= boxH && widthFor(c) <= boxW));
  return { w: Math.min(boxW, Math.ceil(widthFor(ch))), h: Math.ceil(rowsH(ch)), ch };
}

/**
 * Lay out one half. `width` and `height` are the half's inner size (inside its padding). `counts` are the number of cards
 * drawn in each zone now (they set the overlap of fans, rows and stacks); `capacity` the zone's capacity from the ruleset.
 */
export function computeHalf(layout: BoardLayout, width: number, height: number, flip: boolean, counts: Record<string, number> = {}, capacity: Record<string, number | null> = {}, anchorZone?: string): HalfGeom {
  const specs = layout.zones.map((pl) => specOf(pl, capacity[pl.zone] ?? null));
  const natural = layout.fit === "natural";
  let cols = tracks(layout.columns, width, GAP);
  const gapY = (ch: number) => (natural ? Math.max(2, Math.round(NATURAL_ROW_GAP * ch)) : GAP);
  const colRect = (pl: LayoutPlacement) => colSpan(cols, pl);

  // 1. The largest card height at which every zone fits its columns.
  const chW = chForWidth(layout, specs, width, natural);

  // 2. The rows: each row needs the tallest of its single-row zones; the largest ch whose needs fit the height.
  const nr = layout.rows.length;
  const rowNeed = (ch: number) => {
    const need = new Array<number>(nr).fill(0);
    layout.zones.forEach((pl, i) => {
      if ((pl.row_span ?? 1) !== 1) return;
      need[pl.row] = Math.max(need[pl.row]!, neededHeight(specs[i]!, ch));
    });
    return need;
  };
  const rowsFit = (ch: number) => rowNeed(ch).reduce((a, b) => a + b, 0) + gapY(ch) * (nr - 1) <= height;
  let lo = MIN_CH;
  let hi = Math.max(MIN_CH, Math.min(chW, 600));
  let ch: number;
  if (rowsFit(hi)) ch = hi;
  else if (!rowsFit(lo)) ch = lo;
  else {
    for (let i = 0; i < 40; i++) {
      const mid = (lo + hi) / 2;
      if (rowsFit(mid)) lo = mid;
      else hi = mid;
    }
    ch = lo;
  }
  ch = Math.max(MIN_CH, Math.floor(ch));
  // Columns of the final card size: natural mode keeps a small gap between zones side by side (it grows with the card, so it only shrinks from the solved size).
  cols = tracks(layout.columns, width, natural ? naturalColGap(ch) : GAP);
  const rows = tracks(layout.rows, height, gapY(ch), rowNeed(ch));
  const rowRect = (pl: LayoutPlacement) => {
    const r0 = pl.row;
    const r1 = pl.row + (pl.row_span ?? 1) - 1;
    return { y: rows.pos[r0]!, h: rows.pos[r1]! + rows.size[r1]! - rows.pos[r0]! };
  };

  // 3. Each zone's cards.
  const zones = new Map<string, ZoneGeom>();
  layout.zones.forEach((pl, i) => {
    const s = specs[i]!;
    const cr = colRect(pl);
    const rr = rowRect(pl);
    // A zone that hangs outside the board's edge: its cell grows outward by that much (plus the padding between the board's edge and
    // the half), and its cards sit flush with the outer edge.
    const hang = s.overhang > 0 ? s.overhang * ((ch - 2 * INSET) / RATIO) + PAD + 1 : 0;
    // A zone in the last column (and not the first) hangs out of the right edge; any other, out of the left.
    const hangRight = hang > 0 && pl.col !== 0 && pl.col + (pl.col_span ?? 1) === layout.columns.length;
    const local: Rect = { x: hangRight ? cr.x : cr.x - hang, y: rr.y, w: cr.w + hang, h: rr.h };
    const label = s.captioned ? LABEL_H : 0;
    const availW = local.w - 2 * INSET;
    const availH = local.h - 2 * INSET - label;
    const n = Math.max(0, counts[pl.zone] ?? 0);
    const reserve = attachReserve(s);
    let box = cardBox(s, ch);
    const slots: Slot[] = [];
    // The content's horizontal extent (for the hugging frame of piles and stacks), in the cell's coordinates.
    let content: { x: number; w: number } | null = null;
    let contentRested: { x: number; w: number } | null = null;
    let contentAttached: { x: number; w: number } | null = null;
    const make = (index: number, x: number, y: number, w: number, h: number, width: number): Slot => ({
      index,
      box: { x, y, w, h },
      // A unit with attached strips below it turns about a point higher than its middle; one with a card behind it turns about its middle.
      restCenter: { x: x + w / 2, y: s.attached && !s.behind ? y + w / 2 : y + h / 2 },
      width,
    });
    const alignX = (span: number) => s.align === "start" ? INSET : s.align === "end" ? local.w - INSET - span : (local.w - span) / 2;
    if (s.draw === "pile") {
      // Fit the one card (and a unit's attached cards) in the cell.
      const k = Math.min(1, availW / Math.max(box.w, s.rotates ? box.h : 0), Math.max(availH - reserve, 1) / box.h);
      box = { w: box.w * k, h: box.h * k };
      const groupH = box.h + reserve;
      const y = INSET + Math.max(0, (availH - groupH) / 2);
      const wdt = Math.max(box.w, s.rotates ? box.h : 0);
      const x = alignX(box.w);
      slots.push(make(0, x, y, box.w, box.h, wdt));
      const room = s.behind ? Math.max(3, Math.round(BEHIND_OFFSET * box.w)) : 0;
      content = { x, w: box.w };
      contentAttached = { x: x - room, w: box.w + 2 * room };
      contentRested = { x: x + box.w / 2 - Math.max(wdt, box.w + 2 * room) / 2, w: Math.max(wdt, box.w + 2 * room) };
    } else if (s.draw === "stack") {
      if (s.sideways) {
        // A stack of sideways cards sizes itself to its column, then fits its height.
        let w = Math.min(box.w, availW);
        let h = w / RATIO;
        // Natural stacks with reserved slots have already budgeted a full print.
        // Extra Life changes only the exposed strip, never the size of a card.
        const f = fit1D(availH, n, h, PREFERRED_OVERLAP * 1.2, Math.max(s.overlap, 0.5));
        const fixed = natural && s.slots > 1 && availH >= h;
        const pitch = fixed && n > 1 ? Math.min(f.pitch, (availH - h) / (n - 1)) : f.pitch;
        if (!fixed) {
          w *= f.scale;
          h *= f.scale;
        }
        box = { w, h };
        const total = h + Math.max(0, n - 1) * pitch;
        const y0 = INSET + Math.max(0, (availH - total) / 2);
        const x = alignX(w);
        for (let j = 0; j < Math.max(n, 0); j++) slots.push(make(j, x, y0 + j * pitch, w, h, w));
        content = { x, w };
      } else {
        const k = Math.min(1, availW / box.w);
        box = { w: box.w * k, h: box.h * k };
        const f = fit1D(availH, n, box.h, PREFERRED_OVERLAP, s.overlap);
        box = { w: box.w * f.scale, h: box.h * f.scale };
        const total = box.h + Math.max(0, n - 1) * f.pitch;
        const y0 = INSET + Math.max(0, (availH - total) / 2);
        const sx = hang > 0 ? (hangRight ? local.w - box.w : 0) : (local.w - box.w) / 2;
        for (let j = 0; j < n; j++) slots.push(make(j, sx, y0 + j * f.pitch, box.w, box.h, box.w));
        content = { x: sx, w: box.w };
      }
    } else {
      // row (fixed slots) or fan (as many as there are cards)
      const count = s.draw === "row" ? Math.max(s.slots, n) : n;
      const k = Math.min(1, Math.max(availH - reserve, 1) / box.h);
      box = { w: box.w * k, h: box.h * k };
      const f0 = Math.max(box.w, s.rotates ? box.h : 0);
      const pref = s.draw === "row" ? 0 : PREFERRED_OVERLAP;
      const f = fit1D(availW, count, f0, pref, s.overlap);
      box = { w: box.w * f.scale, h: box.h * f.scale };
      const foot = f0 * f.scale;
      const total = foot + Math.max(0, count - 1) * f.pitch;
      const x0 = alignX(total);
      const groupH = box.h + reserve;
      const y = INSET + Math.max(0, (availH - groupH) / 2);
      for (let j = 0; j < count; j++) {
        const cx = x0 + foot / 2 + j * f.pitch;
        slots.push(make(j, cx - box.w / 2, y, box.w, box.h, foot));
      }
    }
    // The far half: the same cell and slots turned half a circle.
    // The frame: the content plus INSET each side (never beyond the cell), in the cell's full height; rows keep the whole cell.
    const hug = (c: { x: number; w: number } | null): Rect => {
      if (!c) return { x: 0, y: 0, w: local.w, h: local.h };
      const x0 = Math.max(0, c.x - INSET);
      const x1 = Math.min(local.w, c.x + c.w + INSET);
      return { x: x0, y: 0, w: Math.max(0, x1 - x0), h: local.h };
    };
    const frame = hug(content);
    const frameRested = hug(contentRested ?? content);
    const frameAttached = hug(contentAttached ?? content);
    const out: ZoneGeom = { spec: s, rect: local, captionTop: flip, slots, card: box, flip, frame, frameAttached, frameRested };
    if (flip) {
      out.frame = mirrorRect(frame, local.w, local.h);
      out.frameRested = mirrorRect(frameRested, local.w, local.h);
      out.frameAttached = mirrorRect(frameAttached, local.w, local.h);
      out.rect = mirrorRect(local, width, height);
      out.slots = slots.map((sl) => ({
        ...sl,
        box: mirrorRect(sl.box, local.w, local.h),
        restCenter: { x: local.w - sl.restCenter.x, y: local.h - sl.restCenter.y },
      }));
    }
    zones.set(pl.zone, out);
  });
  // Room for the phase list: the space in the anchor zone's row to the left of it, past any zone that is already there.
  let phaseRect: Rect | null = null;
  const candidates = [...layout.zones].sort((x, y) => Number(y.zone === anchorZone) - Number(x.zone === anchorZone));
  for (const anchor of candidates) {
    const ar = { ...colRect(anchor), ...rowRect(anchor) };
    const leftEdge = layout.zones
      .filter((z) => z !== anchor && rowRect(z).y < ar.y + ar.h && rowRect(z).y + rowRect(z).h > ar.y && colRect(z).x + colRect(z).w <= ar.x + 1)
      .reduce((m, z) => Math.max(m, colRect(z).x + colRect(z).w), 0);
    const x = leftEdge + GAP;
    const w = ar.x - GAP - x;
    if (w >= 48) {
      const r: Rect = { x, y: ar.y, w: Math.min(w, 84), h: ar.h };
      phaseRect = flip ? mirrorRect(r, width, height) : r;
      break;
    }
  }
  return { ch, cw: ch / RATIO, zones, width, height, phaseRect };
}

/** The rectangle a card at `slot` covers on the table (in the zone's coordinates): a resting card is turned a quarter turn. */
export function visualRect(slot: Slot, rested: boolean, rotates: boolean): Rect {
  if (!rested || !rotates) return slot.box;
  const { w, h } = slot.box;
  return { x: slot.restCenter.x - h / 2, y: slot.restCenter.y - w / 2, w: h, h: w };
}

/**
 * A unit and its attached cards: the card's visual rectangle, the attached cards (upright, narrower, each showing a little more
 * than the one before), and the button row. Below the unit in the near half and above it in the far half.
 */
export function unitParts(slot: Slot, rested: boolean, rotates: boolean, attached: number, flip: boolean) {
  const host = visualRect(slot, rested, rotates);
  const peek = attached > 0 ? Math.max(3, Math.min(PEEK, (PEEK * PEEKS) / attached)) : PEEK;
  const stripW = Math.round(slot.box.w * 0.86);
  const cx = host.x + host.w / 2;
  const strips: Rect[] = [];
  for (let i = 0; i < attached; i++) {
    const visible = (i + 1) * peek;
    const under = 6; // tucked beneath the host
    const x = cx - stripW / 2 + (i % 2 === 0 ? 3 : -3) * Math.ceil((i + 1) / 2) * (flip ? -1 : 1);
    const h = visible + under;
    const y = flip ? host.y - visible : host.y + host.h - under;
    strips.push({ x, y, w: stripW, h });
  }
  // The button row sits at a fixed place under the largest unit (and under all the attached cards).
  const by = flip ? slot.box.y - PEEK * PEEKS - BTN_H : slot.box.y + slot.box.h + PEEK * PEEKS;
  const buttons: Rect = { x: slot.box.x + slot.box.w / 2 - slot.width / 2, y: by, w: slot.width, h: BTN_H };
  return { host, strips, buttons, peek };
}

/**
 * `attached: behind`: ONE attached card drawn behind the unit, shifted the same distance right and down (left and up in the far
 * half, which is the near half turned half a circle). The shift is the same in both directions and scales with the card; the card
 * does not move when the unit rests. `badge` is the small round count on the unit's corner; `button` the pill of the unit's
 * activate abilities, centred on its lower edge (half of it in the gap between rows).
 */
export function behindParts(slot: Slot, flip: boolean) {
  const { x, y, w, h } = slot.box;
  const off = Math.max(3, Math.round(BEHIND_OFFSET * w));
  const dir = flip ? -1 : 1;
  const card: Rect = { x: x + dir * off, y: y + dir * off, w, h };
  const d = Math.max(14, Math.round(0.32 * w));
  const cx = (flip ? x : x + w) + dir * off * 0.4;
  const cy = (flip ? y : y + h) + dir * off * 0.4;
  const badge: Rect = { x: cx - d / 2, y: cy - d / 2, w: d, h: d };
  const bh = Math.max(22, Math.round(0.2 * h));
  const button: Rect = { x, y: y + h - bh * 0.45, w, h: bh };
  return { card, badge, button, off };
}

/** Height of the strip between the two halves (the turn line), the gap around it, and the least widths of the side columns (px). */
export const STRIP_H = 28;
export const BOARD_GAP = 4;
const MIN_SIDEBAR = 220;
export const COL_GAP = 8;

export interface PageGeom {
  /** Board card height (px) and the matching width. */
  ch: number;
  cw: number;
  /** A half's outer size (inner size plus its padding) and the whole mat. */
  halfW: number;
  halfH: number;
  matW: number;
  matH: number;
  strip: number;
  /** Side column widths and the gap between columns (it makes room for a zone that hangs outside the board). */
  left: number;
  right: number;
  gap: number;
  /** How far a zone hangs outside the mat (px). */
  hang: number;
}

/**
 * The whole page of a `fit: natural` layout from the size of the window area: the board is as large as the height allows (two
 * halves of three one-card rows and the strip between them), the sidebars take the rest of the width (the right one narrower, up to
 * a limit). Pure arithmetic, so tests and the app agree.
 */
export function pageGeometry(layout: BoardLayout, pageW: number, pageH: number, capacity: Record<string, number | null> = {}): PageGeom {
  const ov = Math.max(0, ...layout.zones.map((z) => z.overhang ?? 0));
  const minSide = Math.min(MIN_SIDEBAR, Math.floor(pageW * 0.22));
  const boxH = Math.floor((pageH - STRIP_H - 2 * BOARD_GAP) / 2) - 2 * PAD - 2;
  let hang = ov > 0 ? Math.ceil(ov * 90 / RATIO * 1.4) + PAD : 0;
  let nat = naturalHalfSize(layout, 400, boxH, capacity);
  for (let pass = 0; pass < 2; pass++) {
    const availMatW = pageW - 2 * minSide - 2 * (COL_GAP + hang);
    nat = naturalHalfSize(layout, Math.max(60, availMatW - 2 * PAD - 2), boxH, capacity);
    hang = ov > 0 ? Math.ceil(ov * (nat.ch / RATIO)) + PAD + 1 : 0;
  }
  // +2: the half's own 1px border.
  const halfW = nat.w + 2 * PAD + 2;
  const halfH = nat.h + 2 * PAD + 2;
  const leftover = Math.max(2 * minSide, pageW - halfW - 2 * (COL_GAP + hang));
  // Both sidebars get the same width, so the board sits in the middle of the window; spare width becomes equal margins (the page is centred).
  const side = Math.max(minSide, Math.min(440, Math.floor(leftover / 2)));
  const right = side;
  const left = side;
  return { ch: nat.ch, cw: nat.ch / RATIO, halfW, halfH, matW: halfW, matH: 2 * halfH + STRIP_H + 2 * BOARD_GAP, strip: STRIP_H, left, right, gap: COL_GAP + hang, hang };
}

/** A DON!! row needs a clickable edge for every card, even at ten. Fit the
 * actual mix of active and sideways cards and leave the count below them.
 * Hover and selection never change the hit boxes or move a neighbour. */
export function donSlots(g: ZoneGeom, cards: readonly { rested: boolean }[]): Slot[] {
  if (!cards.length) return [];
  const { w, h } = g.rect;
  const pad = 6;
  const preferredGap = Math.min(9, Math.max(3, w * .016));
  const turns = cards.map(c => c.rested && g.spec.rotates);
  const units = turns.reduce((sum, rotated) => sum + (rotated ? RATIO : 1), 0);
  const freeHeight = Math.max(1, h - 19 - 2 * pad);
  // Fan dense rows by at most 30% of the narrowest card per joint.
  // Even with both neighbours raised, the middle 40% stays clickable.
  const joins = cards.length - 1;
  const room = w - 2 * pad;
  // With two raised neighbours, visible width is width + 2 * gap.
  // Reserve a 26px centre where possible, even for a mixed upright/rested row.
  const centre = Math.min(26, room / units);
  const maxForCentre = (room - centre * joins / 2) / (units - joins / 2);
  const width = Math.max(1, Math.min(g.card.w, freeHeight / RATIO, room / (units - .3 * joins), maxForCentre));
  const gap = joins ? Math.min(preferredGap, (room - width * units) / joins) : 0;
  const height = width * RATIO;
  const cy = pad + freeHeight / 2;
  let x = pad;
  return turns.map((turned, index) => {
    const span = turned ? height : width;
    const cx = g.flip ? w - x - span / 2 : x + span / 2;
    x += span + gap;
    return { index, width: span, box: { x: cx - width / 2, y: cy - height / 2, w: width, h: height }, restCenter: { x: cx, y: cy } };
  });
}
