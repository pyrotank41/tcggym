import type { Choice, Handle, OptionView, PackInfo, PendingObs, View } from "@tcggym/engine-client";
import { cardIndex, cardName, choiceKey, costLine, costText, describeChoice, optionChoice, purposeTitle, resourcePickTitle, seatLabel, effectTriggerText, hasTakenEffect, takenTerms } from "../lib/choices.ts";
import { cardRules, infoOf, variantBonuses } from "../lib/cards.ts";
import { currentAbility } from "../lib/ability.ts";
import { AbilityDecision, EffectSource } from "./AbilityDecision.tsx";
import { CardSearch } from "./CardSearch.tsx";
import { isCardSearch, privateCardPrompt } from "../lib/cardSelection.ts";
import { LifeReveal } from "./LifeReveal.tsx";
import { CardFace } from "./CardFace.tsx";
import { usePreviewSetter } from "./Preview.tsx";

type Entry = { o: OptionView; choice: Choice };

/**
 * The open question (response window, target choice, yes/no, optional effect, setup questions,
 * trigger order...). Pass comes first. Every button stands for one entry of the engine's legal
 * choice list; others are disabled.
 *
 * A response window can offer, besides Pass and response cards: "Block" (step a unit in front of
 * the attack) and "Counter" (discard a card for a defence bonus). They get their own headings so
 * it is clear what each does, and the attack line shows what the counters have added so far.
 */
export function PromptPanel({ view, pack, pending, onChoose, onOrder, extra = [], touch = false, onTable = new Set<string>() }: { view: View; pack: PackInfo; pending: PendingObs[]; onChoose?: ((c: Choice) => void) | undefined; onOrder?: ((cards: Handle[]) => void) | undefined; touch?: boolean; /** Choices already on clickable cards on the table. */ onTable?: ReadonlySet<string>; /** Legal choices the board cannot offer: shown as plain buttons so nothing is unreachable. */ extra?: Choice[] }) {
  const preview = usePreviewSetter();
  const prompt = view.prompt;
  if (!prompt && extra.length === 0) return null;
  if (!prompt) {
    return (
      <section aria-label="Other moves" className="prompt-box">
        <h2 className="text-sm font-semibold">Other moves</h2>
        <div className="mt-1 flex flex-wrap gap-1">
          {extra.map((c) => (
            <button key={choiceKey(c)} type="button" disabled={!onChoose} onClick={() => onChoose?.(c)} className="rounded-md border border-line bg-surface2 px-2 py-1 text-xs font-semibold hover:bg-accent-soft disabled:opacity-50">{describeChoice(c, view, pack)}</button>
          ))}
        </div>
      </section>
    );
  }
  if (pack.game === "onepiece" && isCardSearch(prompt.purpose)) {
    if (view.decision_maker !== view.viewer) return null;
    if (!extra.length && privateCardPrompt(view)) {
      const effect = pending.at(-1);
      const key = JSON.stringify([view.viewer, view.turn, view.phase, prompt, view.legal_choices,
        effect?.kind === "effect" ? effect.detail : null]);
      return <CardSearch key={key} view={view} pack={pack} ability={currentAbility(view, pack, pending)} onChoose={onChoose} onOrder={onOrder} />;
    }
  }
  if (pack.game === "onepiece" && view.decision_maker === view.viewer &&
      (prompt.purpose === "pay-cost" || prompt.purpose === "may") &&
      view.legal_choices.length > 0 && view.legal_choices.every(c => c.type === "answer")) {
    return <AbilityDecision ability={currentAbility(view, pack, pending)} view={view} pack={pack} onChoose={onChoose} />;
  }
  const legal = new Set(view.legal_choices.map(choiceKey));
  const idx = cardIndex(view);
  const battle = [...pending].reverse().find((p) => p.kind === "battle");
  let attackLine: string | null = null;
  let counterLine: string | null = null;
  if (battle && battle.kind === "battle") {
    const attacker = idx.get(battle.source);
    const target = battle.target.kind === "player" ? seatLabel(view, battle.target.seat) : cardName(pack, idx.get(battle.target.card)?.card.id);
    attackLine = `${attacker ? cardName(pack, attacker.card.id) : "A creature"} is attacking ${target}.`;
    const parts: string[] = [];
    if (battle.bonus) parts.push(`counters have added +${battle.bonus} defence`);
    if (battle.redirects) parts.push(battle.redirects === 1 ? "the attack was redirected once" : `the attack was redirected ${battle.redirects} times`);
    if (parts.length) counterLine = parts.join("; ") + ".";
  }
  // Does the unit that steps in front become tired? Taken from the ruleset's window, never assumed.
  const windowPending = [...pending].reverse().find((p) => p.kind === "window");
  const blockRests = windowPending && windowPending.kind === "window" ? pack.windows?.[windowPending.window]?.redirect?.rest : undefined;
  // Which step of the battle this is, in words (from the ruleset's own window declaration).
  const stepInfo = windowPending && windowPending.kind === "window" ? pack.windows?.[windowPending.window] : undefined;
  const stepName = stepInfo?.name;
  const nestedDepth = windowPending && windowPending.kind === "window" ? (windowPending.depth ?? 0) : 0;
  let stepLine: string | null = null;
  if (prompt.purpose === "respond" && windowPending && windowPending.kind === "window" && stepName) {
    if (nestedDepth > 0) stepLine = `A response was just played. This is the "${stepName}" step: you may answer it, or pass.`;
    else if (stepInfo?.responders === "actor" && windowPending.actor === view.viewer) stepLine = `This is the "${stepName}" step: you attacked, so you may respond first, or pass.`;
  }
  // "Use this effect?": say what it is, when it happens and what it costs, from the pack's own data.
  let effectLine: string | null = null;
  let pickLine: string | null = null;
  const eff = [...pending].reverse().find((p) => p.kind === "effect");
  const d = eff && eff.kind === "effect" ? (eff.detail as { card?: string; effect?: number; sub?: number } | null) : null;
  const effInfo = d?.card !== undefined && d.effect !== undefined ? pack.cards.find((c) => c.id === d.card)?.effects?.[d.effect] : undefined;
  if (prompt.purpose === "pay-cost" && d?.card !== undefined) {
    const cost = effInfo?.cost ? `Cost: ${costLine(effInfo.cost)}.` : effInfo ? "It costs nothing." : "";
    const when = effInfo ? `${effectTriggerText(effInfo)}: ` : "";
    effectLine = `${when}${cardName(pack, d.card)}. ${cost}`.trim();
  } else if (prompt.purpose === "cost-discard" && d?.card !== undefined) {
    effectLine = `${cardName(pack, d.card)}: ${effInfo?.cost ? costText(effInfo.cost) : "pay the cost"}.`;
  } else if (prompt.purpose === "pick" && d?.card !== undefined) {
    // "Up to N" questions come one pick at a time: say how many were already taken and whether stopping is allowed.
    const can = prompt.options.some((o) => o.kind === "no");
    pickLine = `${cardName(pack, d.card)}${effInfo ? ` (${effectTriggerText(effInfo).toLowerCase()})` : ""}. Cards picked so far: ${d.sub ?? 0}. ${can ? "You may pick another card, or stop here." : "You must pick one."}`;
  }
  // "The board is full": which card is waiting to enter.
  const entering = [...pending].reverse().find((p) => p.kind === "enter");
  const enterLine =
    prompt.purpose === "replace" && entering && entering.kind === "enter"
      ? `${entering.id ? cardName(pack, entering.id) : "A card"} is being played${pack.replace_on_play ? `; the unit you choose goes to your ${pack.replace_on_play}` : ""}.`
      : null;
  // A card taken from the damage zone: show it, say whether it has the game's "Trigger", and label the two answers by what they do.
  const takenP = prompt.purpose === "taken" ? [...pending].reverse().find((p) => p.kind === "taken") : undefined;
  if (pack.game === "onepiece" && prompt.purpose === "taken") {
    if (takenP?.kind !== "taken" || takenP.player !== view.viewer ||
        view.decision_maker !== view.viewer || !takenP.card || takenP.source === null) return null;
    return <LifeReveal key={takenP.source} id={takenP.card} pack={pack} view={view} onChoose={onChoose} />;
  }
  const takenId = takenP && takenP.kind === "taken" ? takenP.card : null;
  const taken = prompt.purpose === "taken" ? { id: takenId, has: hasTakenEffect(pack, takenId), terms: takenTerms(pack), info: takenId ? infoOf(pack, takenId) : undefined } : null;
  const takenName = takenId ? cardName(pack, takenId) : "a card";
  const entries = prompt.options.map((o) => ({ o, choice: optionChoice(o) })).filter((x): x is Entry => x.choice !== null);
  const isPlainButton = (o: OptionView) => o.kind === "pass" || o.kind === "yes" || o.kind === "no" || o.kind === "seat" || o.kind === "trigger" || o.kind === "mode";
  // Ordering effects needs explicit labels even when their sources are clickable.
  // A trash pile only exposes its top card; keep every offered trash pick here.
  const shown = entries.filter(({ o, choice }) => o.kind === "trigger" ||
    o.kind === "card" && (o.zone === pack.roles.trash || idx.get(o.card)?.zone === pack.roles.trash) ||
    !onTable.has(choiceKey(choice)));
  const buttons = shown.filter((e) => isPlainButton(e.o)).sort((a, b) => Number(b.o.kind === "pass") - Number(a.o.kind === "pass"));
  const cards = shown.filter((e) => e.o.kind === "card");
  const blocks = shown.filter((e) => e.o.kind === "redirect");
  const counters = shown.filter((e) => e.o.kind === "counter" || e.o.kind === "counter-to");
  const handHint = entries.some(({ o, choice }) => onTable.has(choiceKey(choice)) &&
    (o.kind === "card" || o.kind === "counter" || o.kind === "counter-to") && idx.get(o.card)?.zone === pack.roles.hand);
  const boardHint = entries.some(({ o, choice }) => onTable.has(choiceKey(choice)) &&
    (o.kind === "redirect" || o.kind === "trigger" || o.kind === "card" && idx.get(o.card)?.zone !== pack.roles.hand));
  const ok = (choice: Choice) => !!onChoose && legal.has(choiceKey(choice));

  const cardButton = ({ o, choice }: Entry, label: string, extra?: string) => {
    if (o.kind !== "card" && o.kind !== "redirect" && o.kind !== "counter" && o.kind !== "counter-to") return null;
    return (
      <button key={choiceKey(choice)} type="button" disabled={!ok(choice)} onClick={() => onChoose?.(choice)}
        onMouseEnter={(e) => preview({ info: o.id ? infoOf(pack, o.id) : undefined, id: o.id ?? undefined }, e.currentTarget)}
        onMouseLeave={() => preview(null)}
        aria-label={label}
        className="rounded-lg ring-2 ring-accent hover:-translate-y-1 disabled:opacity-50"
      >
        <CardFace info={o.id ? infoOf(pack, o.id) : undefined} id={o.id ?? "?"} pack={pack} size="sm" />
        {extra && <span className="block rounded-b-md bg-accent px-1 text-center text-xs font-semibold text-accent-ink">{extra}</span>}
      </button>
    );
  };
  const name = (o: OptionView) => (o.kind === "card" || o.kind === "redirect" || o.kind === "counter") && o.id ? cardName(pack, o.id) : "a card";

  const resolving = pack.game === "onepiece" ? currentAbility(view, pack, pending) : undefined;
  if (prompt.purpose === "blind-hand" && pack.layout && buttons.length && !extra.length &&
      buttons.every(({ choice }) => choice.type === "mode") && buttons.length === entries.length) {
    return <section aria-label="Question" className="prompt-box">
      {resolving && <p className="text-xs font-semibold text-accent"><EffectSource ability={resolving} pack={pack} /></p>}
      <h2 className="text-sm font-semibold">Choose a card from your opponent’s hand</h2>
      <details className="blind-fallback">
        <summary>Choose by number</summary>
        <div className="flex flex-wrap gap-1">
          {buttons.map(({ choice }) => <button key={choiceKey(choice)} type="button"
            disabled={!ok(choice)} aria-label={describeChoice(choice, view, pack)}
            onClick={() => onChoose?.(choice)}>{choice.type === "mode" && choice.index + 1}</button>)}
        </div>
      </details>
    </section>;
  }
  const resourcePick = prompt.purpose === "resource-pick";
  const title = taken && takenId ? `${taken.terms.Zone} card revealed: ${takenName}` : prompt.purpose === "respond" && stepName ? `Battle step: ${stepName}`
    : resourcePick ? resourcePickTitle(prompt.resource_pick, view.viewer) : purposeTitle(prompt.purpose);
  const noTriggerHint = taken ? `This card has ${taken.terms.none}` : "";
  return (
    <section aria-label="Question" className="prompt-box">
      {resolving && <p className="text-xs font-semibold text-accent"><EffectSource ability={resolving} pack={pack} />{resolving.when && " · " + resolving.when}</p>}
      <h2 className="text-sm font-semibold">{title}</h2>
      {resolving?.cue && <p className="text-sm">{resolving.cue}</p>}
      {taken && takenId && (
        <div className="mt-1 flex items-start gap-3" data-taken-card="">
          {/* With a board, the card is shown face up on the board itself (over its stack); only a pack without a board shows it here. */}
          {!pack.layout && (
            <div onMouseEnter={(e) => preview({ info: taken.info, id: takenId }, e.currentTarget)} onMouseLeave={() => preview(null)}>
              <CardFace info={taken.info} id={takenId} pack={pack} size="sm" />
            </div>
          )}
          <div className="min-w-0 text-xs">
            {taken.has === false ? (
              <p className="text-muted">{`It has ${taken.terms.none}. It goes to your hand.`}</p>
            ) : (
              <>
                <p className="text-muted">{`This card may have a ${taken.terms.trigger}. Use it now, or keep the card in your hand. Using it shows the card to everyone.`}</p>
                {taken.info?.text && <p className="mt-1 whitespace-pre-wrap text-ink" aria-label="Card text">{cardRules(taken.info)}</p>}
              </>
            )}
          </div>
        </div>
      )}
      {prompt.purpose === "mulligan" && pack.game === "onepiece" && <p className="text-muted">A mulligan shuffles this hand back and deals a new one.</p>}
      {stepLine && <p className="text-xs text-muted">{stepLine}</p>}
      {effectLine && <p className="text-xs text-muted">{effectLine}</p>}
      {pickLine && <p className="text-xs text-muted">{pickLine}</p>}
      {enterLine && <p className="text-xs text-muted">{enterLine}</p>}
      {resourcePick && (prompt.resource_pick?.left ?? 0) > 1 && <p className="text-xs text-muted">Choosing a card of the larger group uses that kind for all the rest.</p>}
      {attackLine && <p className="text-xs text-muted">{attackLine}</p>}
      {counterLine && <p className="text-xs text-muted">{counterLine}</p>}
      {handHint && <p className="text-xs font-semibold" data-hand-hint="">{touch ? "Tap" : "Click"} a card in your hand.</p>}
      {boardHint && <p className="text-xs font-semibold">{touch ? "Tap" : "Click"} a marked card on the table.</p>}
      <div className="mt-1 flex flex-wrap items-end gap-3">
        {buttons.map(({ o, choice }) => {
          if (taken && takenId && (o.kind === "yes" || o.kind === "no")) {
            const off = o.kind === "yes" && taken.has === false;
            const label = o.kind === "yes" ? `Activate ${taken.terms.Trigger}` : taken.has === false ? `${taken.terms.None}, add to hand` : "Don't use it (add to hand)";
            return (
              <span key={choiceKey(choice)} className="flex flex-col items-start">
                <button
                  type="button"
                  disabled={off || !ok(choice)}
                  aria-disabled={off || !ok(choice)}
                  aria-describedby={off ? "taken-hint" : undefined}
                  title={off ? noTriggerHint : undefined}
                  onClick={() => onChoose?.(choice)}
                  className={`rounded-md px-4 py-1.5 text-sm font-semibold disabled:opacity-50 ${o.kind === "yes" ? "bg-accent text-accent-ink" : "border border-line bg-surface2 text-ink"} hover:opacity-90`}
                >
                  {label}
                </button>
                {off && <span id="taken-hint" className="text-[11px] text-muted">{noTriggerHint}.</span>}
              </span>
            );
          }
          return (
          <button
            key={choiceKey(choice)}
            type="button"
            disabled={!ok(choice)}
            onClick={() => onChoose?.(choice)}
            className={`rounded-md px-4 py-1.5 text-sm font-semibold disabled:opacity-50 ${o.kind === "pass" ? "bg-accent text-accent-ink" : "border border-line bg-surface2 text-ink"} hover:opacity-90`}
          >
            {o.kind === "trigger" ? (() => {
              const effect = o.id ? infoOf(pack, o.id)?.effects?.[o.effect] : undefined;
              const timing = effect?.trigger === "on-play" ? "On Play" : effect ? effectTriggerText(effect) : "Effect";
              const copies = prompt.options.filter(other => other.kind === "trigger" && other.id === o.id && other.effect === o.effect);
              const copy = copies.length > 1 ? ` (copy ${copies.indexOf(o) + 1})` : "";
              return `${o.id ? cardName(pack, o.id) : "a card"}${copy} · ${timing}`;
            })() : o.kind === "pass" ? "Pass" : prompt.purpose === "mulligan" && pack.game === "onepiece" && o.kind === "yes" ? "Mulligan" : describeChoice(choice, view, pack)}
          </button>
          );
        })}
        {cards.map((e) => {
          // Which DON!!: each different card with its own face; a variant (for example the Double DON!!) also names its bonus.
          const bonus = resourcePick && e.o.kind === "card" && e.o.id ? variantBonuses(pack).get(e.o.id) : undefined;
          return cardButton(e, `${prompt.purpose === "respond" ? "Play" : "Choose"} ${name(e.o)}`, bonus !== undefined ? `+${bonus}` : undefined);
        })}
      </div>
      {blocks.length > 0 && (
        <div className="mt-3" role="group" aria-label="Block">
          <h3 className="text-sm font-semibold">Block: step in front of the attack{blockRests ? " (the unit becomes rested)" : ""}</h3>
          <div className="mt-1 flex flex-wrap items-end gap-3">{blocks.map((e) => cardButton(e, `Block with ${name(e.o)}`))}</div>
        </div>
      )}
      {counters.length > 0 && (
        <div className="mt-3" role="group" aria-label="Counter">
          <h3 className="text-sm font-semibold">Counter: discard a card to raise your defence</h3>
          <div className="mt-1 flex flex-wrap items-end gap-3">
            {counters.map((e) => {
              if (e.o.kind === "counter-to") {
                const label = describeChoice(e.choice, view, pack);
                return cardButton(e, label, label);
              }
              return cardButton(e, `Discard ${name(e.o)} as a counter`, e.o.kind === "counter" ? `+${e.o.bonus}` : undefined);
            })}
          </div>
        </div>
      )}
      {extra.length > 0 && (
        <div className="mt-2" role="group" aria-label="Other moves">
          <h3 className="text-xs font-semibold">Other moves</h3>
          <div className="mt-1 flex flex-wrap gap-1">
            {extra.map((c) => (
              <button key={choiceKey(c)} type="button" disabled={!ok(c)} onClick={() => onChoose?.(c)} className="rounded-md border border-line bg-surface2 px-2 py-1 text-xs font-semibold hover:bg-accent-soft disabled:opacity-50">
                {describeChoice(c, view, pack)}
              </button>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}
