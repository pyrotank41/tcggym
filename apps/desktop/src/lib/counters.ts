import type { Handle, OptionView, PackInfo, PendingObs, View } from "@tcggym/engine-client";
import { cardIndex } from "./choices.ts";
import { infoOf, effectiveStat } from "./cards.ts";

type CounterOption = Extract<OptionView, { kind: "counter" }>;

/** The counter option of the open question that discards hand card `handle` (its bonus comes from the question, never from a constant). */
export function counterOption(view: View, handle: Handle): CounterOption | undefined {
  return view.prompt?.options.find((o): o is CounterOption => o.kind === "counter" && o.card === handle);
}

/** Bonus of every card of the open question that can be discarded for one, by handle. */
export function counterBonuses(view: View): Map<Handle, number> {
  const m = new Map<Handle, number>();
  for (const o of view.prompt?.options ?? []) if (o.kind === "counter" || o.kind === "counter-to") m.set(o.card, o.bonus);
  return m;
}

/** Cards of the viewer's hand that the open question lets the viewer pick (a counter, a card to choose): they are shown highlighted and the others dimmed. */
export function handResponses(view: View, pack: PackInfo): Set<Handle> {
  const idx = cardIndex(view);
  const out = new Set<Handle>();
  for (const o of view.prompt?.options ?? []) {
    if (o.kind !== "card" && o.kind !== "counter" && o.kind !== "counter-to" && o.kind !== "trigger") continue;
    const card = idx.get(o.card);
    if (card?.zone === pack.roles.hand && card.seat === view.viewer) out.add(o.card);
  }
  return out;
}

export interface CounterOutcome {
  bonus: number;
  /** The defender's power now (with the counters so far) and with this card discarded; null when the pack gives the target no power. */
  before: number | null;
  after: number | null;
  /** The attacker's power, when known. */
  attack: number | null;
}

/** What discarding hand card `handle` as a counter would do to the battle in progress, from the pending battle and the cards' own stats. */
export function counterOutcome(view: View, pack: PackInfo, pending: PendingObs[], handle: Handle): CounterOutcome | null {
  const opt = counterOption(view, handle);
  if (!opt) return null;
  const battle = [...pending].reverse().find((p) => p.kind === "battle");
  if (!battle || battle.kind !== "battle") return { bonus: opt.bonus, before: null, after: null, attack: null };
  const idx = cardIndex(view);
  const power = (h: Handle | null) => {
    const l = h === null ? undefined : idx.get(h);
    return l ? effectiveStat(infoOf(pack, l.card.id), l.card, "power", pack.attach, pack) : undefined;
  };
  const targetPower = battle.target.kind === "unit" ? power(battle.target.card) : undefined;
  const before = targetPower === undefined ? null : targetPower + (battle.bonus ?? 0);
  return { bonus: opt.bonus, before, after: before === null ? null : before + opt.bonus, attack: power(battle.source) ?? null };
}
