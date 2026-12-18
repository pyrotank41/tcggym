import type { AttackTarget, Handle, PendingObs } from "@tcggym/engine-client";
import type { Rect } from "./anim.ts";

/**
 * The attack arrow: pure arithmetic (nothing here knows a game, or touches the page). The battle comes from the observation's
 * `pending` list (the attacker and the target of an attack are public), the boxes from the page.
 */

export interface Battle {
  /** The seat that attacks. */
  player: number;
  source: Handle;
  target: AttackTarget;
  /** Defence added by counters so far (public). */
  bonus: number;
}

/** The attack in progress (the innermost one), or null. It is on the queue from the declaration until the battle resolves or is cancelled. */
export function currentBattle(pending: readonly PendingObs[] | undefined): Battle | null {
  for (let i = (pending?.length ?? 0) - 1; i >= 0; i--) {
    const p = pending![i]!;
    if (p.kind === "battle") return { player: p.player, source: p.source, target: p.target, bonus: p.bonus ?? 0 };
  }
  return null;
}

export interface Pt {
  x: number;
  y: number;
}
export interface ArrowGeometry {
  /** The attacker's centre (where the round marker sits). */
  start: Pt;
  /** Where the tip rests: on the border of the target's box, on the line towards the curve. */
  end: Pt;
  ctrl: Pt;
  /** The middle of the curve (the label sits here). */
  mid: Pt;
  /** Direction of the tip, in radians. */
  angle: number;
  /** SVG path of the shaft (it stops short of the tip so the head covers the end). */
  d: string;
  /** The three corners of the head. */
  head: [Pt, Pt, Pt];
}

const centre = (r: Rect): Pt => ({ x: r.x + r.w / 2, y: r.y + r.h / 2 });
/** How far the curve bends away from the straight line, as a share of its length. */
export const BEND = 0.12;
export const HEAD_LEN = 16;
export const HEAD_HALF = 8;
/** Gap between the tip and the border of the target's box (px). */
export const TIP_GAP = 3;

/** Where the ray from the centre of `r` towards `p` leaves the box. */
function leave(r: Rect, p: Pt): Pt {
  const c = centre(r);
  const dx = p.x - c.x;
  const dy = p.y - c.y;
  const sx = dx === 0 ? Infinity : r.w / 2 / Math.abs(dx);
  const sy = dy === 0 ? Infinity : r.h / 2 / Math.abs(dy);
  const s = Math.min(sx, sy, 1);
  return { x: c.x + dx * s, y: c.y + dy * s };
}

/**
 * From the attacker's box to the target's box: it starts at the attacker's centre and ends at the target's border (the card is not
 * hidden by the tip). Only centres matter, so a card turned a quarter turn or the opponent's upside-down half gives the same
 * arrow. Null when the two centres coincide.
 */
export function arrowGeometry(from: Rect, to: Rect): ArrowGeometry | null {
  const a = centre(from);
  const b = centre(to);
  const len = Math.hypot(b.x - a.x, b.y - a.y);
  if (len < 1) return null;
  // The bend is always to the left of the direction of travel, so both seats' arrows look alike.
  const nx = (b.y - a.y) / len;
  const ny = -(b.x - a.x) / len;
  const ctrl = { x: (a.x + b.x) / 2 + nx * len * BEND, y: (a.y + b.y) / 2 + ny * len * BEND };
  const edge = leave(to, ctrl);
  const dirLen = Math.hypot(edge.x - ctrl.x, edge.y - ctrl.y) || 1;
  const ux = (edge.x - ctrl.x) / dirLen;
  const uy = (edge.y - ctrl.y) / dirLen;
  // Stand off the border, by the gap (the tip then rests just outside the target).
  const end = { x: edge.x - ux * TIP_GAP, y: edge.y - uy * TIP_GAP };
  const angle = Math.atan2(uy, ux);
  const base = { x: end.x - ux * HEAD_LEN, y: end.y - uy * HEAD_LEN };
  const head: [Pt, Pt, Pt] = [end, { x: base.x - uy * HEAD_HALF, y: base.y + ux * HEAD_HALF }, { x: base.x + uy * HEAD_HALF, y: base.y - ux * HEAD_HALF }];
  const mid = { x: 0.25 * a.x + 0.5 * ctrl.x + 0.25 * end.x, y: 0.25 * a.y + 0.5 * ctrl.y + 0.25 * end.y };
  const r = (n: number) => Math.round(n * 10) / 10;
  return { start: a, end, ctrl, mid, angle, d: `M ${r(a.x)} ${r(a.y)} Q ${r(ctrl.x)} ${r(ctrl.y)} ${r(base.x)} ${r(base.y)}`, head };
}

/** "5000 vs 4000", or null unless both powers are known. */
export function powerLabel(attacker: number | undefined, target: number | undefined): string | null {
  return attacker === undefined || target === undefined ? null : `${attacker} vs ${target}`;
}

/** Two arrow ends are the same place when they differ by less than half a pixel. */
export const samePt = (a: Pt, b: Pt) => Math.abs(a.x - b.x) < 0.5 && Math.abs(a.y - b.y) < 0.5;

/** A box part of the way (0..1) from `a` to `b`: the arrow's end glides to a new target on it. */
export function blendRect(a: Rect, b: Rect, t: number): Rect {
  const k = Math.min(1, Math.max(0, t));
  const m = (x: number, y: number) => x + (y - x) * k;
  return { x: m(a.x, b.x), y: m(a.y, b.y), w: m(a.w, b.w), h: m(a.h, b.h) };
}
/** Ease-out for the glide. */
export const easeOut = (t: number) => 1 - (1 - Math.min(1, Math.max(0, t))) ** 3;
