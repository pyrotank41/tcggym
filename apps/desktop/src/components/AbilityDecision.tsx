import { useId, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import type { Choice, PackInfo, View } from "@tcggym/engine-client";
import { useGame } from "../app/context.tsx";
import type { currentAbility } from "../lib/ability.ts";
import { CardFace } from "./CardFace.tsx";
import { Button, ErrorNote } from "./Ui.tsx";

type Ability = ReturnType<typeof currentAbility>;

// Each new question starts with focus on information. Escape and View board
// dismiss only the presentation. A second question can concern the same card.
export function AbilityDecision({ ability, view, pack, onChoose }: {
  ability: Ability; view: View; pack: PackInfo; onChoose?: ((c: Choice) => void) | undefined;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const title = useId();
  const error = useGame(s => s.error);
  const part = view.prompt?.purpose === "may";
  const yes = view.legal_choices.find(c => c.type === "answer" && c.yes);
  const no = view.legal_choices.find(c => c.type === "answer" && !c.yes);
  function open() {
    if (!modal.current?.open) modal.current?.showModal();
    heading.current?.focus({ preventScroll: true });
  }
  useLayoutEffect(() => {
    const dialog = modal.current;
    open();
    return () => { if (dialog?.open) dialog.close(); };
  }, [view]);
  const label = part ? "Optional step" : ability?.role ? ability.role + " effect" : "Optional effect";
  return <>
    <section aria-label="Question" className="prompt-box">
      <h2>{ability?.name ?? label}</h2>
      <Button kind="primary" onClick={open}>Review {part ? "step" : "effect"}</Button>
    </section>
    {createPortal(<dialog ref={modal} aria-labelledby={title} className="life-reveal ability-dialog">
      <div className="life-layout">
        {ability && <div className="life-print"><CardFace id={ability.id} info={ability.info} pack={pack} size="fill" hideText /></div>}
        <div className="life-decision">
          <div className="life-header">
            <h2 id={title} ref={heading} tabIndex={-1}>{label}</h2>
            <button type="button" onClick={() => modal.current?.close()}>View board</button>
          </div>
          <div>
            <h3>{ability?.name ?? "Use this effect?"}</h3>
            {ability && <p className="ability-timing">{[ability.theirs && "Opponent’s card", ability.when,
              ability.number && "Effect " + ability.number, ability.id].filter(Boolean).join(" · ")}</p>}
          </div>
          <div className="life-rules">
            <p className="ability-cue">{ability?.cue ?? (part ? "Do the optional part of this effect?" : "Activate this card’s effect?")}</p>
            {ability?.cost && <p className="ability-cost"><b>Cost</b> {ability.cost}</p>}
            {ability?.free && <p className="life-hint">No activation cost</p>}
            {ability && ability.waiting.length > 0 && <p className="life-hint">Also pending · <b>{ability.waiting.join(", ")}</b></p>}
            <ErrorNote message={error} />
          </div>
          <div className="ability-actions">
            {yes && <Button kind="primary" disabled={!onChoose} onClick={e => { if (e.detail < 2) onChoose?.(yes); }}>
              {part ? "Use this step" : ability?.cost ? "Pay cost & activate" : "Activate effect"}
            </Button>}
            {no && <Button disabled={!onChoose} onClick={e => { if (e.detail < 2) onChoose?.(no); }}>{part ? "Skip step" : "Skip effect"}</Button>}
          </div>
        </div>
      </div>
    </dialog>, document.body)}
  </>;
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
