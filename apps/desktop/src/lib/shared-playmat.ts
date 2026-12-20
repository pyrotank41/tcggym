import type { BoardLayout, PackInfo } from "@tcggym/engine-client";
import { COL_GAP, RATIO, computeHalf, naturalHalfSize, type ZoneGeom, type PageGeom, type Slot } from "./board.ts";

/** The same layout must be used for settings, play and replay. */
export function usesSharedPlaymat(pack: PackInfo, players = pack.players) {
  return pack.game === "onepiece" && players === 2;
}

export const SHARED_PLAYMAT: BoardLayout = {
  layout_version: 1,
  fit: "natural",
  hand_style: "row",
  sidebars: { left: ["log", "preview"], right: ["session", "prompt", "controls"] },
  // Leader needs room to turn sideways. Stage, deck and trash stay upright.
  columns: [1.05, 1, 1, 1, 1, 0.72, 0.8],
  rows: [1, 1],
  zones: [
    { zone: "life", align: "start", col: 0, row: 0, draw: "stack", slots: 5, orientation: "sideways", rest: "fade", overlap: 0.9, label: false },
    { zone: "character", col: 1, row: 0, col_span: 5, draw: "row", slots: 5, attached: "behind", label: false },
    { zone: "deck", align: "end", col: 6, row: 0, draw: "pile", rest: "fade", label: false },
    { zone: "don-deck", align: "start", col: 0, row: 1, draw: "pile", rest: "fade", label: false },
    { zone: "cost-area", col: 1, row: 1, col_span: 3, draw: "row", slots: 10, overlap: 0.9, label: false },
    { zone: "leader", col: 4, row: 1, draw: "pile", attached: "behind", label: false },
    { zone: "stage", col: 5, row: 1, draw: "pile", attached: "behind", rest: "fade", label: false },
    { zone: "trash", align: "end", col: 6, row: 1, draw: "pile", rest: "fade", label: false },
  ],
};

/** Give the row the unused edges of its neighbours. Keep the Leader's
 * sideways footprint reserved, so resting it never shifts the DON!! cards.
 * Run on the fresh geometry for this render, after mirroring. */
export function widenDonRow(zones: Map<string, ZoneGeom>) {
  const row = zones.get("cost-area")!;
  const deck = zones.get("don-deck")!;
  const leader = zones.get("leader")!;
  const [left, right] = row.flip ? [leader, deck] : [deck, leader];
  const gap = 6;
  const start = Math.min(row.rect.x, left.rect.x + left.frameRested.x + left.frameRested.w + gap);
  const end = Math.max(row.rect.x + row.rect.w, right.rect.x + right.frameRested.x - gap);
  row.rect = { ...row.rect, x: start, w: end - start };
  row.frame = row.frameRested = row.frameAttached = { ...row.frame, w: row.rect.w };
  // Trim invisible hit areas without moving either pile or its animation anchors.
  left.rect.w = Math.min(left.rect.w, start - left.rect.x);
  const offset = Math.max(0, end - right.rect.x);
  right.rect.x += offset;
  right.rect.w -= offset;
  for (const frame of [right.frame, right.frameRested, right.frameAttached]) frame.x -= offset;
  for (const slot of right.slots) {
    slot.box.x -= offset;
    slot.restCenter.x -= offset;
  }
}

export const SHARED_MAT_GAP = 2;
export const SHARED_HALF_PAD = 1;
export const SHARED_HAND_LIFT = 6;
// Space between the mat and each full-size hand also holds the DON!! count.
export const SHARED_HAND_GAP = 22;

export function sharedPlaymatGeometry(width: number, height: number): PageGeom {
  // Equal rails keep the mat centered before, during and after inspection.
  // The large reader opens separately and never resizes the play area.
  const desktop = width >= 1000;
  // Borrow the outer inset from the sidebars on a laptop, preserving card size
  // and the distance between the two middle rows.
  const inset = desktop && height >= 560 ? (height < 780 ? 3 : 5) : 0;
  const side = desktop ? Math.min(300, Math.max(162, Math.floor(width * 0.145) - inset)) : Math.max(78, Math.floor(width * 0.13));
  const available = width - 2 * (side + COL_GAP);
  const limit = Math.min(1700, Math.round(Math.max(500, height) * 1.31));
  const matW = desktop ? Math.min(available, limit) : available;
  const halfW = matW - 2 * inset;
  const halfPadding = 2 * SHARED_HALF_PAD + 2;
  const innerW = Math.max(40, halfW - halfPadding);
  const handsGap = 2 * SHARED_HAND_GAP + SHARED_HAND_LIFT;
  const innerH = Math.floor((height - 2 * inset - SHARED_MAT_GAP - handsGap) / 2) - halfPadding;
  const { h } = naturalHalfSize(SHARED_PLAYMAT, innerW, innerH, {}, 1);
  const ch = computeHalf(SHARED_PLAYMAT, innerW, h, false).ch;
  const halfH = h + halfPadding;
  return { ch, cw: ch / RATIO, halfW, halfH, matW, matH: 2 * (halfH + inset) + SHARED_MAT_GAP, strip: 0, left: side, right: side, gap: COL_GAP, hang: 0 };
}

/** Each DON!! uses the board print size, even when rested. Fan a crowded row
 * by its exposed edges, reserving space for a sideways card at the far end. */
export function sharedDonSlots(zone: ZoneGeom, cards: readonly { rested: boolean }[]): Slot[] {
  const { w, h } = zone.card;
  const pad = 6;
  const room = zone.rect.w - 2 * pad;
  const gap = Math.min(9, Math.max(3, zone.rect.w * .016));
  const spans = cards.map(c => c.rested ? h : w);
  const width = spans.reduce((sum, span) => sum + span, 0);
  const joins = spans.length - 1;
  const pitch = width > room && joins > 0 ? (room - Math.max(...spans)) / joins : null;
  const space = joins > 0 ? Math.min(gap, (room - width) / joins) : 0;
  const cy = zone.rect.h / 2;
  let edge = pad;
  return spans.map((span, index) => {
    const cx = zone.flip ? zone.rect.w - edge - span / 2 : edge + span / 2;
    edge += pitch ?? (span + space);
    return { index, width: span, box: { x: cx - w / 2, y: cy - h / 2, w, h }, restCenter: { x: cx, y: cy } };
  });
}
