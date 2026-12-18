import { useId, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import type { Choice, OptionView, PackInfo, View } from "@tcggym/engine-client";
import { useGame } from "../app/context.tsx";
import type { currentAbility } from "../lib/ability.ts";
import { infoOf } from "../lib/cards.ts";
import { CardBack, CardFace } from "./CardFace.tsx";
import { CardReader, type Previewed } from "./Preview.tsx";
import { Button, ErrorNote } from "./Ui.tsx";

type CardOption = Extract<OptionView, { kind: "card" }>;

const steps = new Map([
  ["take-top", { title: "Choose a card", action: "Take card" }],
  ["search", { title: "Search results", action: "Choose card" }],
  ["bottom-order", { title: "Choose the next card for the bottom", action: "Put on bottom" }],
  ["top-order", { title: "Order cards from the top down", action: "Choose next" }],
]);

export function isCardSearch(purpose: string) {
  return steps.has(purpose);
}

/** Only the current player's offered options are displayed. No deck lookup,
 * guessed order or automatic choice when a matching card is unavailable. */
export function CardSearch({ view, pack, ability, onChoose }: {
  view: View; pack: PackInfo; ability: ReturnType<typeof currentAbility>;
  onChoose?: ((c: Choice) => void) | undefined;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const review = useRef<HTMLButtonElement>(null);
  const title = useId();
  const [picked, pick] = useState<CardOption | null>(null);
  const [reading, read] = useState<Previewed | null>(null);
  const error = useGame(s => s.error);
  const prompt = view.prompt!;
  const step = steps.get(prompt.purpose)!;
  const options = prompt.options.filter((o): o is CardOption => o.kind === "card");
  const choices = new Map(view.legal_choices.flatMap(c => c.type === "select" ? [[c.card, c] as const] : []));
  const decline = view.legal_choices.find(c => c.type === "answer" && !c.yes);
  const choice = picked && choices.get(picked.card);
  const name = (option: CardOption) => option.id ? infoOf(pack, option.id)?.name ?? option.id : "Face-down card";
  const inspect = (option: CardOption) => {
    if (option.id) read({ id: option.id, info: infoOf(pack, option.id) });
  };
  function open() {
    if (!modal.current?.open) modal.current?.showModal();
    heading.current?.focus({ preventScroll: true });
  }
  useLayoutEffect(() => {
    const dialog = modal.current;
    pick(null);
    read(null);
    open();
    return () => { if (dialog?.open) dialog.close(); };
  }, [view]);

  return <>
    <section className="prompt-box" aria-label="Card search">
      <h2>{ability?.name ?? step.title}</h2>
      <Button ref={review} kind="primary" onClick={open}>Review cards</Button>
    </section>
    {createPortal(<>
      <dialog className="card-search" ref={modal} aria-labelledby={title}
        style={{ "--results": Math.max(1, Math.min(5, options.length)) } as CSSProperties}
        onClose={() => { if (!modal.current?.open) review.current?.focus(); }}
        onKeyDown={e => {
          if (e.key === "Escape") e.stopPropagation();
          if (e.key.toLowerCase() !== "z" || e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
          const item = modal.current?.querySelector<HTMLElement>("[data-result]:hover, [data-result]:focus-visible");
          const option = item ? options[Number(item.dataset.result)] : picked;
          if (option) inspect(option);
        }}>
        <header>
          <div>
            <p>{[ability?.name ?? "Card search", ability?.when].filter(Boolean).join(" · ")}</p>
            <h2 id={title} ref={heading} tabIndex={-1}>{options.length ? step.title : "No matching cards"}</h2>
            {ability?.cue && !prompt.purpose.endsWith("-order") && <span>{ability.cue}</span>}
          </div>
          <button type="button" onClick={() => modal.current?.close()}>View board</button>
        </header>
        {options.length > 0 && <div className="search-results" role="group" aria-label="Card choices">
          {options.map((o, index) => <button type="button" key={o.card} data-result={index}
            disabled={!onChoose || !choices.has(o.card)} aria-pressed={picked?.card === o.card}
            aria-label={`Choose ${name(o)}, ${index + 1} of ${options.length}`}
            onClick={() => pick(o)} onContextMenu={e => { e.preventDefault(); inspect(o); }}>
            <span className="search-print">
              {o.id ? <CardFace info={infoOf(pack, o.id)} id={o.id} pack={pack} size="fill" hideText /> : <CardBack size="fill" />}
              {picked?.card === o.card && <span className="search-check" aria-hidden="true">✓</span>}
            </span>
            <span className="search-name">{name(o)}</span>
          </button>)}
        </div>}
        <ErrorNote message={error} />
        <footer>
          {decline && <Button disabled={!onChoose} onClick={e => { if (e.detail < 2) onChoose?.(decline); }}>
            {options.length ? "Take none" : "Continue"}
          </Button>}
          {options.length > 0 && <>
            {picked?.id ? <button className="search-read" type="button" onClick={() => inspect(picked)}>Enlarge</button>
              : <span className="search-hint">Select a card to review it</span>}
            <Button kind="primary" disabled={!onChoose || !choice} onClick={e => {
              if (choice && e.detail < 2) onChoose?.(choice);
            }}>{step.action}</Button>
          </>}
        </footer>
      </dialog>
      {reading && <CardReader pack={pack} reading={reading} onClose={() => read(null)} />}
    </>, document.body)}
  </>;
}
