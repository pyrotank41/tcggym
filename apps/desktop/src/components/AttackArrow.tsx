import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { PackInfo, PendingObs, View } from "@tcggym/engine-client";
import { useSettings } from "../app/context.tsx";
import { ANIM_MS } from "../stores/settings.ts";
import { arrowGeometry, blendRect, currentBattle, easeOut, powerLabel, samePt, type ArrowGeometry, type Battle } from "../lib/attack.ts";
import type { Rect } from "../lib/anim.ts";
import { cardIndex } from "../lib/choices.ts";
import { infoOf } from "../lib/cards.ts";
import { faceLayout } from "../lib/cardface.ts";
import { rectOf } from "./AnimationLayer.tsx";

const cardEl = (h: number) => document.querySelector(`[data-card-handle="${h}"]`) ?? document.querySelector(`[data-anchor="c${h}"]`);

/** The box of whatever the attack is aimed at: a unit's card, or (a player) the leader card, the leader zone or the player's plate. */
function targetBox(battle: Battle, leaderZone: string | null | undefined): Rect | undefined {
  const t = battle.target;
  if (t.kind === "unit") {
    const el = cardEl(t.card);
    return el ? rectOf(el) : undefined;
  }
  const zone = leaderZone ? document.querySelector(`[data-zone-box="${t.seat}:${leaderZone}"]`) : null;
  const el = zone?.querySelector("[data-card-handle]") ?? zone ?? document.querySelector(`[data-anchor="p${t.seat}"]`);
  return el ? rectOf(el) : undefined;
}

const reducedMotion = () => {
  try {
    return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  } catch {
    return false;
  }
};

/** What the viewer is told about the two sides (names as the board shows them, and the powers when both are visible). */
function describe(view: View, pack: PackInfo, battle: Battle) {
  const idx = cardIndex(view);
  const mine = (seat: number) => seat === view.viewer;
  const nameOf = (h: number) => {
    const l = idx.get(h);
    if (!l) return "a card";
    const n = infoOf(pack, l.card.id)?.name ?? l.card.id;
    return mine(l.seat) ? n : `Opponent's ${n}`;
  };
  const a = idx.get(battle.source);
  const aPower = a ? faceLayout(infoOf(pack, a.card.id), a.card, pack).power : undefined;
  let tName: string;
  let tPower: number | undefined;
  if (battle.target.kind === "unit") {
    const l = idx.get(battle.target.card);
    tName = nameOf(battle.target.card);
    tPower = l ? faceLayout(infoOf(pack, l.card.id), l.card, pack).power : undefined;
  } else {
    const seat = battle.target.seat;
    tName = mine(seat) ? "you" : "the opponent";
    const primaryZone = pack.roles.primary_unit ?? pack.roles.leader;
    const lead = primaryZone ? view.players.find((p) => p.seat === seat)?.zones.find((z) => z.name === primaryZone)?.cards?.[0] : undefined;
    tPower = lead ? faceLayout(infoOf(pack, lead.id), lead, pack).power : undefined;
  }
  // The running defence from counters is public and is part of what the attacker must beat.
  if (tPower !== undefined) tPower += battle.bonus;
  return { aName: nameOf(battle.source), tName, label: powerLabel(aPower, tPower) };
}

/**
 * Cosmetic overlay: while a battle is in progress, an arrow from the attacker to what it attacks, over the cards and under the
 * pointer (it never takes a click, drag or hover). The boxes are measured from the page like the card animations do, so it lands
 * on the real places, whichever half they are in. It follows the cards while they move, and glides when the target changes.
 */
export function useAttackArrow({ still = false, view, pack, pending }: { still?: boolean; view: View; pack: PackInfo; pending: readonly PendingObs[] | undefined }): ReactNode {
  const on = useSettings((s) => s.showAttackArrow);
  const animations = useSettings((s) => s.cardAnimations) && !still;
  const speed = useSettings((s) => s.animSpeed);
  const battle = on ? currentBattle(pending) : null;
  const [geo, setGeo] = useState<(ArrowGeometry & { target: Rect }) | null>(null);
  const leaderZone = pack.roles.primary_unit ?? pack.roles.leader;
  const attackerKey = battle ? battle.source : null;
  const targetKey = battle ? (battle.target.kind === "unit" ? `u${battle.target.card}` : `p${battle.target.seat}`) : null;
  const live = useRef<{ battle: Battle | null; glide: boolean; ms: number }>({ battle: null, glide: false, ms: 0 });
  live.current = { battle, glide: animations && !reducedMotion(), ms: ANIM_MS[speed] * 0.5 };

  useLayoutEffect(() => {
    if (attackerKey === null) {
      setGeo(null);
      return;
    }
    let raf = 0;
    let timer = 0;
    let stopped = false;
    let seenTarget: string | null = null;
    let shown: Rect | undefined;
    let glideFrom: Rect | undefined;
    let glideAt = 0;
    const tick = () => {
      const b = live.current.battle;
      if (stopped || !b) return;
      const a = cardEl(b.source);
      const t = targetBox(b, leaderZone);
      let next: typeof geo = null;
      if (a && t) {
        const key = b.target.kind === "unit" ? `u${b.target.card}` : `p${b.target.seat}`;
        const now = typeof performance !== "undefined" ? performance.now() : Date.now();
        if (seenTarget !== null && key !== seenTarget && shown && live.current.glide) {
          glideFrom = shown;
          glideAt = now;
        }
        seenTarget = key;
        let box = t;
        if (glideFrom) {
          const k = (now - glideAt) / live.current.ms;
          if (k >= 1) glideFrom = undefined;
          else box = blendRect(glideFrom, t, easeOut(k));
        }
        shown = box;
        const arrow = arrowGeometry(rectOf(a), box);
        // Lock the frame to the actual defender, even during the arrow glide to a blocker.
        if (arrow) next = { ...arrow, target: t };
      }
      setGeo((g) => (g && next && samePt(g.target, next.target)
        && g.target.w === next.target.w && g.target.h === next.target.h && samePt(g.start, next.start) && samePt(g.end, next.end) && samePt(g.mid, next.mid) ? g : next));
      if (typeof requestAnimationFrame === "function") raf = requestAnimationFrame(tick);
      else timer = window.setTimeout(tick, 50);
    };
    tick();
    return () => {
      stopped = true;
      if (raf && typeof cancelAnimationFrame === "function") cancelAnimationFrame(raf);
      window.clearTimeout(timer);
    };
  }, [attackerKey, leaderZone]);

  if (!battle) return null;
  const { aName, tName, label } = describe(view, pack, battle);
  const side = battle.player === view.viewer ? "mine" : "theirs";
  const colour = side === "mine" ? "var(--accent)" : "var(--bad)";
  const draw = animations && !reducedMotion();
  const w = label ? label.length * 7.5 + 14 : 0;
  return (
    <>
      <p role="status" className="sr-only" data-testid="attack-sr">
        {aName} attacks {tName}
      </p>
      {geo && (
        <svg className="attack-layer" aria-hidden="true" data-testid="attack-arrow" data-side={side} data-target={targetKey ?? ""} style={{ pointerEvents: "none", ["--attack-ms" as string]: `${Math.round(ANIM_MS[speed] * 0.5)}ms` }}>
          <g data-testid="attack-target" transform={"translate(" + geo.target.x + " " + geo.target.y + ")"} fill="none">
            <rect x={-3} y={-3} width={geo.target.w + 6} height={geo.target.h + 6} rx={8} stroke="#290f30" strokeWidth={7} />
            <rect x={-3} y={-3} width={geo.target.w + 6} height={geo.target.h + 6} rx={8} stroke="#ff4466" strokeWidth={4.5} />
            <rect x={0} y={0} width={geo.target.w} height={geo.target.h} rx={6} stroke="#fff1c1" strokeWidth={2} />
          </g>
          <g key={attackerKey} data-draw={draw ? "" : undefined} style={{ pointerEvents: "none" }}>
            <path className="attack-shaft attack-halo" d={geo.d} pathLength={1} />
            <path className="attack-shaft" d={geo.d} pathLength={1} stroke={colour} />
            <g className="attack-end">
              <polygon points={geo.head.map((p) => `${p.x},${p.y}`).join(" ")} className="attack-head-halo" />
              <polygon points={geo.head.map((p) => `${p.x},${p.y}`).join(" ")} fill={colour} />
              <circle cx={geo.start.x} cy={geo.start.y} r={7} className="attack-head-halo" />
              <circle cx={geo.start.x} cy={geo.start.y} r={5} fill={colour} data-testid="attack-marker" />
            </g>
            {label && (
              <g className="attack-end" data-testid="attack-label" transform={`translate(${geo.mid.x} ${geo.mid.y})`}>
                <rect x={-w / 2} y={-11} width={w} height={22} rx={11} className="attack-plate" stroke={colour} />
                <text x={0} y={4.5} textAnchor="middle" className="attack-text">
                  {label}
                </text>
              </g>
            )}
          </g>
        </svg>
      )}
    </>
  );
}
