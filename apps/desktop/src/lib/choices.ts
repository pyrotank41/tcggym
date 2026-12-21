import type { AttackTarget, CardView, Choice, CostInfo, CostKind, Handle, OptionView, PackInfo, PendingObs, ResourcePickView, TriggerObs, View, ZoneView } from "@tcggym/engine-client";
import { attachBonus, infoOf } from "./cards.ts";

export interface Located {
  seat: number;
  zone: string;
  card: CardView;
}

/** Every card the viewer may see, by handle. */
export function cardIndex(view: View): Map<Handle, Located> {
  const m = new Map<Handle, Located>();
  for (const p of view.players)
    for (const z of p.zones) for (const card of z.cards ?? []) m.set(card.handle, { seat: p.seat, zone: z.name, card });
  return m;
}

export function zoneOf(view: View, seat: number, name: string): ZoneView | undefined {
  return view.players.find((p) => p.seat === seat)?.zones.find((z) => z.name === name);
}

export function counterOf(view: View, seat: number, name: string): number | undefined {
  return view.players.find((p) => p.seat === seat)?.counters.find((c) => c.name === name)?.value;
}

/** The bridge and UI may serialize the same choice with fields in different orders. */
export const choiceKey = (c: Choice) => JSON.stringify(c, (_key, value: unknown) =>
  value !== null && typeof value === "object" && !Array.isArray(value)
    ? Object.fromEntries(Object.keys(value).sort().map((key) => [key, (value as Record<string, unknown>)[key]]))
    : value,
);

export function sameAttackTarget(a: AttackTarget, b: AttackTarget): boolean {
  return a.kind === "player" ? b.kind === "player" && a.seat === b.seat : b.kind === "unit" && a.card === b.card;
}

const ORDER: Record<Choice["type"], number> = {
  pass: 0,
  answer: 1,
  seat: 2,
  trigger: 3,
  select: 4,
  redirect: 5,
  counter: 6,
  "counter-to": 6,
  attach: 7,
  play: 8,
  activate: 9,
  attack: 10,
  "end-phase": 11,
  mode: 2,
};

/** Pass first (the brief), then answers, selections, plays, attacks, and ending the phase last. */
export function sortChoices(cs: Choice[]): Choice[] {
  return cs
    .map((c, i) => [c, i] as const)
    .sort((a, b) => ORDER[a[0].type] - ORDER[b[0].type] || (a[0].type === "answer" && b[0].type === "answer" ? Number(b[0].yes) - Number(a[0].yes) : 0) || a[1] - b[1])
    .map(([c]) => c);
}

export function cardName(pack: PackInfo, id: string | null | undefined): string {
  if (!id) return "a card";
  return pack.cards.find((c) => c.id === id)?.name ?? id;
}

export function seatLabel(view: View, seat: number): string {
  return seat === view.viewer ? "you" : view.players.length === 2 ? "the opponent" : `seat ${seat}`;
}

/** A plain-words label for a legal choice, made from what the viewer may see. */
export function describeChoice(c: Choice, view: View, pack: PackInfo): string {
  const idx = cardIndex(view);
  const nameOf = (h: Handle, fallback: string) => {
    const l = idx.get(h);
    if (l) return cardName(pack, l.card.id);
    const opt = view.prompt?.options.find((o) => (o.kind === "card" || o.kind === "redirect" || o.kind === "counter") && o.card === h);
    return opt && (opt.kind === "card" || opt.kind === "redirect" || opt.kind === "counter") && opt.id ? cardName(pack, opt.id) : fallback;
  };
  switch (c.type) {
    case "pass":
      return "Pass";
    case "end-phase":
      return `End the ${view.phase} phase`;
    case "answer": {
      const purpose = view.prompt?.purpose;
      if (purpose === "mulligan") return c.yes ? "Mulligan: shuffle your hand back and draw a new one" : "Keep this hand";
      if (purpose === "take-top" || purpose === "search") return c.yes ? "Take it" : "Take none";
      if (purpose === "pick") return c.yes ? "Yes" : "Stop here: no more cards";
      if (purpose === "arrange-hand") return "Keep the remaining order";
      if (purpose === "taken") return c.yes ? `Activate ${takenTerms(pack).Trigger}` : "Don't use it";
      if (purpose === "top-or-bottom") return c.yes ? "Use the top card" : "Use the bottom card";
      if (purpose === "replace-instead" && !c.yes) return "Skip this replacement";
      if (purpose === "replace-may") return c.yes ? "Do the replacing action instead" : "Skip this replacement";
      if ((purpose === "buffer-place" || purpose === "life-place") && !c.yes) return "Put it at the bottom";
      if (purpose === "place-top-or-bottom") return c.yes ? "Keep them on top of your deck" : "Put them at the bottom of your deck";
      if (purpose === "may") return c.yes ? "Yes, do it" : "No, skip it";
      return c.yes ? "Yes" : "No";
    }
    case "play": {
      const cost = idx.get(c.card) ? pack.cards.find((x) => x.id === idx.get(c.card)!.card.id)?.stats["cost"] : undefined;
      return `Play ${nameOf(c.card, "a card")}${cost !== undefined ? ` (cost ${cost})` : ""}`;
    }
    case "attack": {
      const target = c.target.kind === "player" ? seatLabel(view, c.target.seat) : nameOf(c.target.card, "a creature");
      return `Attack ${target} with ${nameOf(c.attacker, "a creature")}`;
    }
    case "select":
      if (view.prompt?.purpose === "respond") return `Play ${nameOf(c.card, "a card")}`;
      if (view.prompt?.purpose === "replace-instead") return `Trash ${nameOf(c.card, "a card")} instead`;
      if (view.prompt?.purpose === "buffer-place" || view.prompt?.purpose === "life-place") return `Keep ${nameOf(c.card, "it")} on top`;
      if (view.prompt?.purpose === "peek") return `Done looking (${nameOf(c.card, "a card")} stays where it is)`;
      if (view.prompt?.purpose === "return-resource") {
        const l = idx.get(c.card);
        if (l) return `Return a ${l.card.rested ? "rested" : "active"} ${cardName(pack, l.card.id)}`;
        for (const p of view.players)
          for (const z of p.zones)
            for (const u of z.cards ?? []) {
              const a = u.attached?.find((x) => x.handle === c.card);
              if (a) return `Return the ${cardName(pack, a.id)} given to ${cardName(pack, u.id)}`;
            }
      }
      return `Choose ${nameOf(c.card, "a card")}`;
    case "attach": {
      const pool = idx.get(c.card);
      const unit = nameOf(c.target, "a unit");
      const bonus = pack.attach ? ` (+${pool ? attachBonus(pack.attach, pool.card, pack) : pack.attach.bonus} ${pack.attach.stat})` : "";
      return `Attach ${pool ? cardName(pack, pool.card.id) : "a resource"} to ${unit}${bonus}`;
    }
    case "redirect":
      return `Block: step in front of the attack with ${nameOf(c.card, "a unit")}`;
    case "counter": {
      const opt = view.prompt?.options.find((o) => o.kind === "counter" && o.card === c.card);
      const bonus = opt && opt.kind === "counter" ? ` (+${opt.bonus} defence)` : "";
      return `Counter: discard ${nameOf(c.card, "a card")}${bonus}`;
    }
    case "counter-to": {
      const opt = view.prompt?.options.find((o) => o.kind === "counter-to" && o.card === c.card && o.target === c.target);
      const bonus = opt?.kind === "counter-to" ? ` (+${opt.bonus})` : "";
      return `Counter: boost ${nameOf(c.target, "a unit")}${bonus} by discarding ${nameOf(c.card, "a card")}`;
    }
    case "seat":
      return c.seat === view.viewer ? "You go first" : view.players.length === 2 ? "The opponent goes first" : `Seat ${c.seat} goes first`;
    case "activate": {
      const l = idx.get(c.card);
      const effect = l ? pack.cards.find((x) => x.id === l.card.id)?.effects?.[c.effect] : undefined;
      return `Activate ${nameOf(c.card, "a card")}${effect ? ` (${effectCostText(effect)})` : ""}`;
    }
    case "trigger": {
      const opt = view.prompt?.options.find((o) => o.kind === "trigger" && o.card === c.card && o.effect === c.effect);
      const name = opt && opt.kind === "trigger" && opt.id ? cardName(pack, opt.id) : "a card";
      return `Resolve next: effect ${c.effect + 1} of ${name}`;
    }
    case "mode":
      if (view.prompt?.purpose === "end-phase-order") {
        const option = view.prompt.options.find((o) => o.kind === "mode" && o.index === c.index);
        if (option?.kind === "mode") {
          const name = option.card_id ? cardName(pack, option.card_id) : "an ongoing effect";
          const effect = option.effect === undefined ? name : `effect ${option.effect + 1} of ${name}`;
          return option.process === "expire" ? `Let ${effect} expire next` : `Resolve ${effect} next`;
        }
      }
      if (view.prompt?.purpose === "replacement-order") {
        const option = view.prompt.options.find((o) => o.kind === "mode" && o.index === c.index);
        if (option?.kind === "mode" && option.card_id) {
          const duplicate = view.prompt.options.some((o) => o.kind === "mode" && o.index !== option.index && o.card_id === option.card_id && o.effect === option.effect);
          const located = option.source === undefined ? undefined : idx.get(option.source);
          const cards = located && zoneOf(view, located.seat, located.zone)?.cards;
          const position = cards?.findIndex((card) => card.handle === option.source) ?? -1;
          const suffix = duplicate && position >= 0 ? ` (position ${position + 1})` : "";
          const name = `${cardName(pack, option.card_id)}${suffix}`;
          return option.effect === undefined ? `Consider ${name} next` : `Consider effect ${option.effect + 1} of ${name} next`;
        }
      }
      if (view.prompt?.purpose === "blind-hand") return `Face-down card ${c.index + 1}`;
      if (view.prompt?.purpose === "how-many") return c.index === 0 ? "None" : `${c.index}`;
      if (view.prompt?.purpose === "choose-number") return `${c.index}`;
      if (view.prompt?.purpose === "cost-alternative") return `Pay alternative ${c.index + 1}`;
      if (view.prompt?.purpose === "look-life") return c.index === 0 ? "Look at none" : c.index === 1 ? "Your Life" : "Your opponent's Life";
      if (view.prompt?.purpose === "look-buffer") return c.index === 0 ? "Look at none" : c.index === 1 ? "Your damage buffer" : "Your opponent's damage buffer";
      if (view.prompt?.purpose === "delayed-order") {
        const kept = view.players.find((p) => p.seat === view.viewer)?.delayed?.[c.index];
        return kept ? `Next: the end-of-turn effect of ${cardName(pack, kept.card)}` : `End-of-turn effect ${c.index + 1}`;
      }
      return `Option ${c.index + 1}`;
  }
}

/** The choice an option of the open question stands for. */
export function optionChoice(o: OptionView): Choice | null {
  switch (o.kind) {
    case "yes":
      return { type: "answer", yes: true };
    case "no":
      return { type: "answer", yes: false };
    case "pass":
      return { type: "pass" };
    case "card":
      return { type: "select", card: o.card };
    case "redirect":
      return { type: "redirect", card: o.card };
    case "counter":
      return { type: "counter", card: o.card };
    case "counter-to":
      return { type: "counter-to", card: o.card, target: o.target };
    case "seat":
      return { type: "seat", seat: o.seat };
    case "trigger":
      return { type: "trigger", card: o.card, effect: o.effect };
    case "mode":
      return { type: "mode", index: o.index };
    default:
      return null;
  }
}

type CostLike = CostInfo;

/** The cost as the "use this effect?" question states it: counters and tired cards the way earlier games did, new kinds in words. */
export function costLine(cost: CostLike): string {
  const kind = cost.kind ?? "counter";
  if (kind === "counter") return `${cost.amount} ${cost.counter}`;
  return costText(cost);
}

/** One cost of an effect in words. Several costs list every part (a pack from before the parts were sent says "and more"). */
export function costText(cost: CostLike): string {
  const kind = cost.kind ?? "counter";
  if (kind.startsWith("either:")) {
    if (cost.parts && cost.parts.length > 0) return cost.parts.map((p) => costText(p)).join(", or ");
    return "one of several costs";
  }
  if (kind.startsWith("multi:")) {
    if (cost.parts && cost.parts.length > 0) return cost.parts.map((p) => costText(p)).join(", and ");
    const first = costText({ ...cost, kind: kind.slice(6).split("+")[0] as CostKind });
    return `${first} and more`;
  }
  switch (kind) {
    case "rest":
      return `rest ${cost.amount} ${cost.counter}`;
    case "discard":
      return `discard ${cost.amount} ${cost.filter ? (cost.amount === 1 ? "card" : "cards") + ` (${cost.filter})` : cost.amount === 1 ? "card" : "cards"} from your hand`;
    case "tire-self":
      return "rest this card";
    case "return":
      return `return ${cost.amount} attached ${cost.amount === 1 ? "resource" : "resources"} to the resource deck`;
    case "return-chosen":
      return `return ${cost.amount}${cost.filter === "or more" ? " or more" : ""} of your ${cost.amount === 1 && cost.filter !== "or more" ? "resource" : "resources"} on the field (your choice) to the resource deck`;
    case "detach-chosen":
      return `return ${cost.amount} of the resources given to your cards (your choice) to your resource area, rested`;
    case "return-active":
      return `return ${cost.amount} untired ${cost.amount === 1 ? "resource" : "resources"} to the resource deck`;
    case "move-self":
      return `put this card into your ${cost.counter}`;
    case "mill":
      return `trash ${cost.amount} ${cost.amount === 1 ? "card" : "cards"} from the top of your ${cost.counter}`;
    case "life":
    case "buffer-cards":
      return `move ${cost.amount} ${cost.amount === 1 ? "card" : "cards"} from the ${cost.filter ?? "top"} of your damage zone to your ${cost.counter}`;
    case "buffer-all":
      return `move all your damage-buffer cards to your ${cost.counter}${cost.filter === "at least one" ? " (you need at least one)" : ""}`;
    case "turn-buffer":
      // `counter` names the end: top (also older apps' default), bottom, or top-or-bottom (the player chooses)
      return cost.counter === "top-or-bottom"
        ? `turn the top or the bottom damage-buffer card ${cost.filter === "face-up" ? "face up" : "face down"}`
        : `turn the ${cost.counter === "bottom" ? "bottom" : "top"} ${cost.amount} damage-buffer ${cost.amount === 1 ? "card" : "cards"} ${cost.filter === "face-up" ? "face up" : "face down"}`;
    case "choose": {
      const what = "cards";
      const which = cost.filter ? ` (${cost.filter})` : "";
      const verb = cost.counter.startsWith("move:")
        ? `put ${cost.amount} of your ${what}${which} into your ${cost.counter.slice(5)}`
        : cost.counter.startsWith("give:")
          ? `give ${cost.counter.slice(5)} active ${cost.counter.slice(5) === "1" ? "resource card" : "resource cards"} to ${cost.amount} of your ${what}${which}`
        : cost.counter.startsWith("bonus:")
          ? `give ${cost.amount} of your ${what}${which} ${cost.counter.split(":")[2]} ${cost.counter.split(":")[1]}`
          : `${cost.counter === "remove" ? "destroy" : cost.counter} ${cost.amount} of your ${what}${which}`;
      return verb;
    }
    default:
      return `pay ${cost.amount} ${cost.counter}`;
  }
}

/** The card an event trigger reacts to, in words. */
function subjectText(side: string | null | undefined, when: string | null | undefined, own: string, plain: string): string {
  const who = side === "opponent" ? "one of an opponent's cards" : side === "any" ? plain : own;
  return when ? `${who} (${when})` : who;
}

/**
 * When an effect happens, in words. For the event triggers the effect's `when` filter says which card it reacts to
 * (`whenSide`: whose cards, `when`: the filter in words); without one it reacts to its own card.
 */
export function triggerText(trigger: string, whenSide?: string | null, when?: string | null): string {
  const hasWhen = whenSide != null;
  switch (trigger) {
    case "start-of-turn":
      return "At the start of your turn";
    case "start-of-opponent-turn":
      return "At the start of an opponent's turn";
    case "end-of-turn":
      return "At the end of your turn";
    case "end-of-opponent-turn":
      return "At the end of an opponent's turn";
    case "on-block":
      return "When this card steps in front of an attack";
    case "on-attacked-after-redirect":
      return "When this card is attacked and the attack is not redirected";
    case "on-attacked":
      return hasWhen ? `When ${subjectText(whenSide, when, "one of your cards", "a card")} is attacked` : "When this card is attacked";
    case "on-leave":
      return hasWhen ? `When ${subjectText(whenSide, when, "one of your cards", "a card")} leaves play` : "When this card leaves play";
    case "on-card-played":
      return hasWhen ? `When ${subjectText(whenSide, when, "one of your cards", "a card")} is played` : "When you play a card";
    case "on-play":
      return "When this card is played";
    case "on-response":
      return "When played in response";
    case "on-attack":
      return "When this card attacks";
    case "on-destroyed":
      return "When this card is destroyed";
    case "on-taken":
      return "When this card is taken from your damage zone";
    case "activate":
      return "Activated ability";
    case "instead-of-ko":
      return "If this card would be destroyed, instead";
    case "instead-of-ko-in-battle":
      return "If this card would be destroyed in battle, instead";
    case "instead-of-leave":
      return "If this card would leave play, instead";
    default:
      return trigger;
  }
}

/** The trigger of a pack effect in words. */
export function effectTriggerText(e: { trigger: string; when_side?: string | null; when?: string | null }): string {
  return triggerText(e.trigger, e.when_side, e.when);
}

/** What using an effect costs and how often it may be used, in words. */
export function effectCostText(e: { cost: CostInfo | null; once?: "card" | "name" | null }): string {
  const parts: string[] = [];
  if (e.cost) parts.push(costText(e.cost));
  else parts.push("free");
  if (e.once === "card") parts.push("once per turn");
  else if (e.once === "name") parts.push("once per turn for every card with this name");
  return parts.join(", ");
}

const cap = (t: string) => t.charAt(0).toUpperCase() + t.slice(1);

/** The game's words for the taken-card moment: the pack's `terms`, else the generic words. `Name` forms start with a capital. */
export function takenTerms(pack: PackInfo) {
  const t = pack.card_face?.terms;
  const trigger = t?.trigger ?? "trigger";
  const none = t?.trigger_none ?? "no trigger";
  return { trigger, none, Trigger: cap(trigger), None: cap(none), zone: pack.damage_zone ?? "damage zone", Zone: cap(pack.damage_zone ?? "damage zone") };
}

/** Does this card have an effect that runs when it is taken? `null` when the pack does not say (older or fake packs). */
export function hasTakenEffect(pack: PackInfo, id: string | null | undefined): boolean | null {
  const c = id ? pack.cards.find((x) => x.id === id) : undefined;
  if (!c?.effects) return null;
  return c.effects.some((e) => e.trigger === "on-taken");
}

/** The referee asks about costs even when a private filter cannot be met. Only
 * skip a discard when the public hand count alone proves it impossible. Paying
 * can still matter even if the effect would leave a stat unchanged. */
export function automaticPromptChoice(view: View, pending: PendingObs[], pack: PackInfo | null): Choice | undefined {
  const purpose = view.prompt?.purpose;
  if (purpose === "end-phase-order") return automaticExpiryChoice(view);
  if (!pack || view.decision_maker !== view.viewer || (purpose !== "pay-cost" && purpose !== "order")) return;

  const top = pending.at(-1);
  if (!top || (top.kind !== "effect" && top.kind !== "order") || top.player !== view.viewer) return;
  // Multiple events can queue the same effect on one card. The referee
  // accepts only (card, effect), so identical commands cannot change the order.
  // Submit one and let the referee decide what happens to the remaining effects.
  // A turn cannot change while this group resolves. Order an inapplicable
  // trigger out of the way. Never pick between two live effects.
  if (purpose === "order" && top.kind === "order") {
    for (const { source, detail } of top.rest) {
      if (!detail?.card || detail.effect === undefined || source == null) continue;
      const mine = infoOf(pack, detail.card)?.effects?.[detail.effect]?.owner_turn;
      if (typeof mine !== "boolean" || mine === (view.active === top.player)) continue;
      const choice = view.legal_choices.find(c => c.type === "trigger" && c.card === source && c.effect === detail.effect);
      if (choice) return choice;
    }
  }
  const first = view.legal_choices[0];
  if (purpose === "order" && top.kind === "order" && first?.type === "trigger"
    && view.legal_choices.length > 1 && view.legal_choices.every(c =>
      c.type === "trigger" && c.card === first.card && c.effect === first.effect)) return first;
  const count = zoneOf(view, view.viewer, pack.roles.hand)?.count;
  if (count === undefined) return;
  const impossible = (detail: TriggerObs["detail"]) => {
    if (!detail?.card || detail.effect === undefined) return false;
    const cost = infoOf(pack, detail.card)?.effects?.[detail.effect]?.cost;
    return cost?.kind === "discard" && cost.amount > count;
  };
  if (purpose === "pay-cost" && top.kind === "effect" && impossible(top.detail as TriggerObs["detail"])) {
    return view.legal_choices.find(c => c.type === "answer" && !c.yes);
  }
  // An earlier effect (even one already ordered) could draw the card needed
  // for a later cost. Only a whole group of impossible discards is safe.
  if (purpose === "order" && top.kind === "order" && top.rest.length > 0
    && [...top.chosen, ...top.rest].every(t => impossible(t.detail))) {
    return view.legal_choices.find(c => c.type === "trigger");
  }
}

/** Expiry-only prompts can use the referee's first legal order. Mixed orders can change play. */
export function automaticExpiryChoice(view: View): Choice | undefined {
  const prompt = view.prompt;
  const first = prompt?.options[0];
  if (prompt?.purpose !== "end-phase-order" || first?.kind !== "mode"
    || !prompt.options.every((option) => option.kind === "mode" && option.process === "expire")) return undefined;
  return view.legal_choices.find((choice) => choice.type === "mode" && choice.index === first.index);
}

/**
 * The heading of a `resource-pick` question: a rule rested, set active, gave or returned some DON!! cards (resource cards) without
 * naming them, and they differ (for example the Double DON!! and plain DON!!): which ones? `left`: how many are still to choose.
 */
export function resourcePickTitle(pick: ResourcePickView | undefined, viewer: number): string {
  if (!pick) return purposeTitle("resource-pick");
  const theirs = pick.owner !== viewer;
  const which = theirs ? "Which of your opponent's DON!!" : "Which DON!!";
  // A rest may pay a cost or carry out an effect; the question does not say which.
  const text = pick.kind === "rest" ? `${which} is rested?`
    : pick.kind === "ready" ? `${which} is set active?`
    : pick.kind === "give" ? `${which} is given?`
    : `${which} returns to the DON!! deck?`;
  return pick.left > 1 ? `${text} (${pick.left} more)` : text;
}

export function purposeTitle(p: string): string {
  switch (p) {
    case "resource-pick":
      return "Which DON!! card is used?";
    case "respond":
      return "Response window";
    case "pay-cost":
      return "Use this effect?";
    case "taken":
      return "A card was taken from your damage zone. Use its effect (if it has one)? Using it shows the card to everyone; saying no shows nothing.";
    case "mulligan":
      return "Keep your opening hand?";
    case "first-player":
      return "Who goes first?";
    case "order":
      return "Choose which of your effects happens next";
    case "discard":
      return "Choose a card to discard";
    case "target":
      return "Choose a target";
    case "take-top":
      return "Look at the top cards: take one, or none";
    case "search":
      return "Search: take one of these cards, or none";
    case "bottom-order":
      return "Put one of these cards on the bottom of your deck next (the order is yours to choose)";
    case "pick":
      return "Choose a card";
    case "replace":
      return "Your board is full: choose a unit to send away";
    case "cost-discard":
      return "Choose a card to discard to pay the cost";
    case "cost-pick":
      return "Choose a card to pay the cost";
    case "cost-alternative":
      return "The cost names alternatives: choose which one to pay";
    case "move-given":
      return "Choose the card to give to, then the given resources to move (or stop)";
    case "play-first":
      return "Two cards are played: choose the one that enters normally (the other enters rested)";
    case "top-or-bottom":
      return "Pay the cost: use the top or the bottom card of your damage zone";
    case "choose-one":
      return "Choose one of the effect's options";
    case "replace-instead":
      return "One of your cards would leave play: trash a card from your hand instead, or let it leave";
    case "replace-may":
      return "One of your cards would leave play: carry out a replacement effect instead, or let it leave";
    case "life-to-deck":
      return "Choose a Life card to place at the top of your deck";
    case "buffer-to-library":
      return "Choose a damage-buffer card to put on top of your deck";
    case "life-order":
      return "Put the Life cards back in order: choose the next one from the top down";
    case "buffer-order":
      return "Put the damage-buffer cards back in order, starting with the top card";
    case "peek":
      return "You look at these cards; they stay where they are";
    case "choose-number":
      return "Choose a number (for example a cost) for the effect";
    case "return-resource":
      return "Return a resource card to its deck: which one?";
    case "may":
      return "The effect says \"you may\": do this part of it?";
    case "look-life":
      return "Look at the top Life card of which player (or none)?";
    case "look-buffer":
      return "Choose whose top damage-buffer card to look at, or look at none";
    case "life-place":
      return "The Life card you looked at: keep it on top, or put it at the bottom";
    case "buffer-place":
      return "Keep the damage-buffer card on top, or put it at the bottom?";
    case "delayed-order":
      return "Several of your effects happen at the end of this turn: choose which one happens next";
    case "replacement-order":
      return "Several effects could change what happens: choose which to consider next";
    case "end-phase-order":
      return "Choose which of your effects resolves or expires next";
    case "how-many":
      return "How many? (\"up to\": you may choose fewer, or none; for a draw, one more card or stop)";
    case "blind-hand":
      return "Choose a face-down card without looking at it";
    case "arrange-hand":
      return "Arrange your hand for the blind pick, or keep the remaining order";
    case "top-order":
      return "Put the cards you looked at in order: choose the next one from the top down";
    case "place-top-or-bottom":
      return "The cards you looked at, in the order you chose: on top of your deck, or at the bottom?";
    default:
      return "Your answer is needed";
  }
}
