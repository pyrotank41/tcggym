import { useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Choice, PackInfo, View } from "@tcggym/engine-client";
import { useGame } from "../app/context.tsx";
import type { currentAbility } from "../lib/ability.ts";
import { CardReader, usePreviewSetter } from "./Preview.tsx";
import { Button, ErrorNote } from "./Ui.tsx";

type Ability = ReturnType<typeof currentAbility>;

// Inspect only the source disclosed by the current decision, even if it has
// already left the table. Reading never dispatches an engine choice.
export function EffectSource({ ability, pack }: { ability: NonNullable<Ability>; pack: PackInfo }) {
  const preview = usePreviewSetter();
  const [reading, setReading] = useState<string>();
  const { id, info, name } = ability;
  if (!info) return <>{name}</>;
  const card = { id, info };
  return <>
    <button key={id} type="button" className="effect-source" aria-label={`View card · ${name}`}
      title="View card" aria-haspopup="dialog"
      onMouseEnter={e => preview(card, e.currentTarget)} onMouseLeave={() => preview(null)}
      onFocus={e => preview(card, e.currentTarget)} onBlur={() => preview(null)}
      onPointerDown={e => e.stopPropagation()}
      onClick={() => setReading(id)}>
      <span>{name}</span><svg aria-hidden="true" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" strokeWidth="1.7">
        <circle cx="6.5" cy="6.5" r="4.5" /><path d="M10 10l4 4" />
      </svg>
    </button>
    {reading === id && createPortal(<CardReader reading={card} pack={pack} onClose={() => setReading(undefined)} />, document.body)}
  </>;
}

// Keep the question in the interaction rail so the board stays visible and clickable.
export function AbilityDecision({ ability, view, pack, onChoose }: {
  ability: Ability; view: View; pack: PackInfo; onChoose?: ((c: Choice) => void) | undefined;
}) {
  const error = useGame(s => s.error);
  const part = view.prompt?.purpose === "may";
  const yes = view.legal_choices.find(c => c.type === "answer" && c.yes);
  const no = view.legal_choices.find(c => c.type === "answer" && !c.yes);
  const label = part ? "Optional step" : ability?.role ? ability.role + " effect" : "Optional effect";
  return <section aria-label="Question" className="prompt-box ability-inline">
    <h2>{ability ? <EffectSource ability={ability} pack={pack} /> : label}</h2>
    {ability && <p className="ability-timing">{[ability.theirs && "Opponent’s card", ability.when,
      ability.number && "Effect " + ability.number, ability.id].filter(Boolean).join(" · ")}</p>}
    <p className="ability-cue">{ability?.cue ?? (part ? "Do the optional part of this effect?" : "Activate this card’s effect?")}</p>
    {ability?.cost && <p className="ability-cost"><b>Cost</b> {ability.cost}</p>}
    {ability?.free && <p className="life-hint">No activation cost</p>}
    {ability && ability.waiting.length > 0 && <p className="life-hint">Also pending · <b>{ability.waiting.join(", ")}</b></p>}
    <ErrorNote message={error} />
    <div className="ability-actions">
      {yes && <Button kind="primary" disabled={!onChoose} onClick={e => { if (e.detail < 2) onChoose?.(yes); }}>
        {part ? "Use this step" : ability?.cost ? "Pay cost & activate" : "Activate effect"}
      </Button>}
      {no && <Button disabled={!onChoose} onClick={e => { if (e.detail < 2) onChoose?.(no); }}>{part ? "Skip step" : "Skip effect"}</Button>}
    </div>
  </section>;
}

export function ConfirmSkip({ action, ability, cancel, confirm }: {
  action: string; ability: Ability; cancel: () => void; confirm: () => void;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const title = useId();
  const hint = useId();
  useLayoutEffect(() => {
    const dialog = modal.current!;
    dialog.showModal();
    back.current?.focus({ preventScroll: true });
    return () => { if (dialog.open) dialog.close(); };
  }, []);
  return createPortal(<dialog ref={modal} className="life-reveal skip-dialog" role="alertdialog"
    aria-labelledby={title} aria-describedby={hint}
    onKeyDown={e => { if (e.key === "Escape") e.stopPropagation(); }}
    onCancel={e => { e.preventDefault(); cancel(); }}>
    {ability && <p className="ability-timing">{ability.name} · {ability.when ?? ability.id}</p>}
    <h2 id={title}>{action}?</h2>
    <p id={hint}>You can’t undo this choice.</p>
    <div className="ability-actions">
      <Button onClick={e => { if (e.detail < 2) confirm(); }}>Confirm skip</Button>
      <Button ref={back} kind="primary" onClick={cancel}>Go back</Button>
    </div>
  </dialog>, document.body);
}
