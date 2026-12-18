import type { Choice, PackInfo, PendingObs, View } from "@tcggym/engine-client";
import { infoOf } from "./cards.ts";
import { costLine, effectTriggerText, hasTakenEffect } from "./choices.ts";

const timing: Record<string, string> = {
  "on-destroyed": "On K.O.", "on-hit": "After dealing damage", "on-attack": "When attacking",
  "on-own-attack": "When you attack",
  "on-opponent-attack": "When your opponent attacks", "on-play": "On play", activate: "Activate Main",
  "on-life-left": "When a card leaves Life", "on-card-activated": "When a card is activated",
  "on-trigger-activated": "When a Trigger activates", "on-ko": "When a card is K.O.’d",
  "on-rested": "When a card is rested", "on-taken": "Life Trigger",
};

// Only the top task describes this question. An older effect can belong to a
// completely different card, even when the current source is hidden.
export function currentAbility(view: View, pack: PackInfo, pending: PendingObs[]) {
  const top = pending.at(-1);
  if (top?.kind !== "effect" || !top.detail || view.decision_maker !== view.viewer) return;
  const d = top.detail as { card?: string; effect?: number; action?: number };
  if (!d.card || d.effect === undefined) return;
  const info = infoOf(pack, d.card);
  const effect = info?.effects?.[d.effect];
  const part = view.prompt?.purpose === "may";
  const start = part && d.action === undefined ? undefined : (d.action ?? 0) + (part ? 1 : 0);
  // A "may" asks about the following block. Never describe a preceding
  // action, the enclosing cost already paid, or a later alternative.
  const cue = start === undefined ? undefined : effect?.steps?.slice(start).find(Boolean);
  const cost = !part && effect?.cost ? costLine(effect.cost).replaceAll("cost-area", "DON!!") : undefined;
  const when = effect && (timing[effect.trigger] ?? effectTriggerText(effect).replaceAll("-", " "));
  // Only list the viewer’s other visible, unstarted effects. Conditions can
  // still change, so this describes the queue without promising another choice.
  const waiting: string[] = [];
  for (let i = pending.length - 2; i >= 0; i--) {
    const task = pending[i];
    if (task?.kind !== "effect") break;
    if (task.player !== view.viewer || task.source == null || !task.detail) continue;
    const next = task.detail as { card?: string; stage?: number };
    if (next.stage !== 0 || !next.card) continue;
    const other = infoOf(pack, next.card);
    if (other) waiting.push(other.name);
  }
  const role = info?.kind === "leader" ? "Leader" : info?.kind === "character" ? "Character" : undefined;
  return { id: d.card, info, role, waiting, name: info?.name ?? d.card, when, cost, free: !!effect && !effect.cost && !part,
    number: (info?.effects?.length ?? 0) > 1 ? d.effect + 1 : null,
    cue: top.player === view.viewer ? cue : cue?.replace(/\byour\b/g, "the opponent’s"),
    theirs: top.player !== view.viewer };
}

export function declineText(view: View, pack: PackInfo, pending: PendingObs[], choice: Choice) {
  const purpose = view.prompt?.purpose;
  if (pack.game !== "onepiece" || !purpose || view.legal_choices.length < 2) return;
  if (choice.type === "mode" && choice.index === 0) {
    if (purpose === "how-many") return view.prompt?.give_rested ? "Skip attaching DON!!" : "Choose none";
    if (purpose === "look-buffer" || purpose === "look-life") return "Skip looking at Life";
  }
  if (choice.type !== "answer" || choice.yes) return;
  switch (purpose) {
    case "may": return "Skip this step";
    case "pay-cost": return "Skip this effect";
    case "replace-instead": case "replace-may": return "Skip this replacement";
    case "pick": return "Stop picking cards";
    case "search": case "take-top": return "Take no card";
    case "taken": {
      const life = [...pending].reverse().find(p => p.kind === "taken");
      if (life?.kind === "taken" && life.player === view.viewer && life.card &&
          hasTakenEffect(pack, life.card) !== false) return "Skip the Trigger and add to hand";
    }
  }
}
