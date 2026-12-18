import { useId, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import type { Choice, PackInfo, View } from "@tcggym/engine-client";
import { useGame, useSettings } from "../app/context.tsx";
import { cardRules, infoOf } from "../lib/cards.ts";
import { hasTakenEffect } from "../lib/choices.ts";
import { CardFace } from "./CardFace.tsx";
import { Button, ErrorNote } from "./Ui.tsx";

/** Present only the owner's current Life decision. The table owns the held
 * card and its eventual transfer. Dismissing this view never submits a move. */
export function LifeReveal({ pack, view, id, onChoose }: {
  pack: PackInfo;
  view: View;
  id: string;
  onChoose: ((choice: Choice) => void) | undefined;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const returnButton = useRef<HTMLButtonElement>(null);
  const title = useId();
  const motion = useSettings((s) => s.cardAnimations);
  const error = useGame((s) => s.error);
  const info = infoOf(pack, id);
  const hasTrigger = hasTakenEffect(pack, id);
  const yes = view.legal_choices.find(c => c.type === "answer" && c.yes);
  const no = view.legal_choices.find(c => c.type === "answer" && !c.yes);
  const activate = hasTrigger !== false && yes;
  const rules = cardRules(info);
  // Emphasise the printed Trigger clause without inferring an effect from its wording.
  const triggerAt = hasTrigger && rules ? rules.search(/^\[Trigger\]|\bTrigger:/im) : -1;

  function open() {
    const dialog = modal.current;
    if (dialog && !dialog.open) {
      dialog.showModal();
      // Reading comes first. A key held from a previous decision must not
      // accidentally activate the Trigger or give up the choice.
      heading.current?.focus({ preventScroll: true });
    }
  }

  useLayoutEffect(() => {
    const dialog = modal.current;
    open();
    return () => { if (dialog?.open) dialog.close(); };
  }, []);

  return <>
    <section className="prompt-box" aria-label="Life card">
      <Button ref={returnButton} kind="primary" onClick={open}>Review Life card</Button>
    </section>
    {createPortal(
      <dialog ref={modal} aria-labelledby={title} className="life-reveal" data-motion={motion}
        onClose={() => { if (!modal.current?.open) returnButton.current?.focus(); }}>
        <div className="life-layout">
          <div className="life-print">
            <CardFace id={id} info={info} pack={pack} size="fill" hideText />
          </div>
          <div className="life-decision">
            <div className="life-header">
              <h2 id={title} tabIndex={-1} ref={heading}>Your Life card</h2>
              <button type="button" onClick={() => modal.current?.close()}>View board</button>
            </div>
            <h3>{info?.name ?? id}</h3>
            <div className="life-rules">
              {rules && <p aria-label="Card text">{triggerAt < 0 ? rules : <>
                {rules.slice(0, triggerAt)}<strong className="life-trigger">{rules.slice(triggerAt)}</strong>
              </>}</p>}
              <p className="life-hint">{hasTrigger === false ? "This card has no Trigger." :
                !yes ? "You can’t activate this Trigger now." :
                "Activating reveals this card to your opponent. Adding it to your hand keeps it private."}</p>
              <ErrorNote message={error} />
            </div>
            <div className="life-actions">
              {activate && <Button kind="primary" disabled={!onChoose} onClick={() => onChoose?.(activate)}>Activate Trigger</Button>}
              {no && <Button kind={activate ? "plain" : "primary"} disabled={!onChoose} onClick={e => { if (e.detail < 2) onChoose?.(no); }}>Add to hand</Button>}
            </div>
          </div>
        </div>
      </dialog>, document.body)}
  </>;
}
