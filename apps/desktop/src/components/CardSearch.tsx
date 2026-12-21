import { useId, useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import { createPortal } from "react-dom";
import type { Choice, Handle, OptionView, PackInfo, View } from "@tcggym/engine-client";
import { useGame } from "../app/context.tsx";
import { EffectSource } from "./AbilityDecision.tsx";
import type { currentAbility } from "../lib/ability.ts";
import { requiredOrder } from "../lib/cardSelection.ts";
import { infoOf } from "../lib/cards.ts";
import { CardBack, CardFace } from "./CardFace.tsx";
import { CardReader, type Previewed } from "./Preview.tsx";
import { Button, ErrorNote } from "./Ui.tsx";
import "./card-search.css";

type CardOption = Extract<OptionView, { kind: "card" }>;

const steps = new Map([
  ["take-top", { title: "Choose a card", action: "Add to hand" }],
  ["search", { title: "Search results", action: "Add to hand" }],
  ["bottom-order", { title: "Order cards for the bottom", action: "Put on bottom" }],
  ["top-order", { title: "Order cards from the top down", action: "Choose next" }],
]);

/** The gallery uses only this seat's offered options, including face-down options. */
export function CardSearch({ view, pack, ability, onChoose, onOrder }: {
  view: View; pack: PackInfo; ability: ReturnType<typeof currentAbility>;
  onChoose?: ((c: Choice) => void) | undefined;
  onOrder?: ((cards: Handle[]) => void) | undefined;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const review = useRef<HTMLButtonElement>(null);
  const moving = useRef<{ x: number; y: number } | null>(null);
  const dragged = useRef<Handle | null>(null);
  const title = useId();
  const [picked, pick] = useState<Handle | null>(null);
  const [reading, read] = useState<Previewed | null>(null);
  const error = useGame(s => s.error);
  const prompt = view.prompt!;
  const step = steps.get(prompt.purpose)!;
  const action = step.action !== "Add to hand" ? step.action
    : ability?.cue === "Play a card from the cards you look at" ? "Play card"
    : ability?.cue?.startsWith("Move to ") ? "Choose card" : "Add to hand";
  const [options, arrange] = useState(() => prompt.options.filter((o): o is CardOption => o.kind === "card"));
  const ordering = !!onOrder && requiredOrder(view) !== null;
  const choices = new Map(view.legal_choices.flatMap(c => c.type === "select" ? [[c.card, c] as const] : []));
  const decline = view.legal_choices.find(c => c.type === "answer" && !c.yes);
  const selectedIndex = options.findIndex(o => o.card === picked);
  const selected = options[selectedIndex];
  const choice = selected && choices.get(selected.card);
  const name = (option: CardOption) => option.id ? infoOf(pack, option.id)?.name ?? option.id : "Face-down card";
  const inspect = (option: CardOption) => {
    if (option.id) read({ id: option.id, info: infoOf(pack, option.id) });
  };

  function open() {
    if (!modal.current?.open) modal.current?.showModal();
    heading.current?.focus({ preventScroll: true });
  }

  useLayoutEffect(() => {
    open();
    const dialog = modal.current;
    const recenter = () => {
      dialog?.style.removeProperty("--panel-x");
      dialog?.style.removeProperty("--panel-y");
    };
    window.addEventListener("resize", recenter);
    return () => {
      window.removeEventListener("resize", recenter);
      if (dialog?.open) dialog.close();
    };
  }, []);

  function moveCard(handle: Handle, to: number) {
    arrange(cards => {
      const from = cards.findIndex(o => o.card === handle);
      if (from < 0 || to < 0 || to >= cards.length || to === from) return cards;
      const next = [...cards];
      next.splice(to, 0, next.splice(from, 1)[0]!);
      return next;
    });
    pick(handle);
  }

  function startMoving(event: PointerEvent<HTMLElement>) {
    if (event.button !== 0 || !modal.current) return;
    const bounds = modal.current.getBoundingClientRect();
    moving.current = { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  function movePanel(event: PointerEvent<HTMLElement>) {
    const dialog = modal.current;
    if (!moving.current || !dialog) return;
    const { width, height } = dialog.getBoundingClientRect();
    const x = Math.max(0, Math.min(window.innerWidth - width, event.clientX - moving.current.x));
    const y = Math.max(0, Math.min(window.innerHeight - height, event.clientY - moving.current.y));
    dialog.style.setProperty("--panel-x", `${x + width / 2}px`);
    dialog.style.setProperty("--panel-y", `${y + height / 2}px`);
  }

  return <>
    <section className="prompt-box" aria-label="Private card choice">
      <h2>{ability ? <EffectSource ability={ability} pack={pack} /> : step.title}</h2>
      <Button ref={review} kind="primary" onClick={open}>Show cards</Button>
    </section>
    {createPortal(<>
      <dialog className="private-card-panel" ref={modal} aria-labelledby={title}
        onClose={() => { if (!modal.current?.open) review.current?.focus(); }}
        onClick={e => {
          if (e.target !== e.currentTarget) return;
          const bounds = e.currentTarget.getBoundingClientRect();
          if (e.clientX < bounds.left || e.clientX >= bounds.right ||
              e.clientY < bounds.top || e.clientY >= bounds.bottom) e.currentTarget.close();
        }}
        onKeyDown={e => {
          if (e.key === "Escape") e.stopPropagation();
          if (e.key.toLowerCase() !== "z" || e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
          const item = modal.current?.querySelector<HTMLElement>("[data-result]:hover, [data-result]:focus-visible");
          const option = item ? options[Number(item.dataset.result)] : selected;
          if (option) inspect(option);
        }}>
        <header>
          <div className="private-card-grip" onPointerDown={startMoving} onPointerMove={movePanel}
            onLostPointerCapture={() => { moving.current = null; }}>
            <h2 id={title} ref={heading} tabIndex={-1}>{options.length ? step.title : "No matching cards"}</h2>
            {ability?.name && <p><EffectSource ability={ability} pack={pack} />{ability.when && " · " + ability.when}</p>}
            {ability?.cue && !prompt.purpose.endsWith("-order") && <p>{ability.cue}</p>}
          </div>
          <Button onClick={() => modal.current?.close()}>View board</Button>
        </header>
        {options.length > 0 && <div className="private-card-scroll">
          <div className="private-card-gallery" role="group" aria-label={ordering ? "Draw order" : "Card choices"}>
            {options.map((o, index) => <div key={o.card} className="private-card-position"
              onDragOver={e => {
                if (ordering && dragged.current !== null) {
                  e.preventDefault();
                  e.dataTransfer.dropEffect = "move";
                }
              }}
              onDrop={e => {
                if (!ordering || dragged.current === null || !onChoose) return;
                e.preventDefault();
                moveCard(dragged.current, index);
                dragged.current = null;
              }}>
              {ordering && <span className="private-card-number" aria-hidden="true">{index + 1}</span>}
              <button type="button" data-result={index} draggable={ordering && !!onChoose}
                disabled={!onChoose || !choices.has(o.card)} aria-pressed={picked === o.card}
                aria-label={`${name(o)}, ${index + 1} of ${options.length}`}
                onDragStart={e => {
                  if (!ordering || !onChoose) return;
                  dragged.current = o.card;
                  e.dataTransfer.effectAllowed = "move";
                  e.dataTransfer.setData("text/plain", "");
                }}
                onDragEnd={() => { dragged.current = null; }}
                onClick={() => pick(o.card)} onContextMenu={e => { e.preventDefault(); inspect(o); }}>
                <span className="private-card-print">
                  {o.id ? <CardFace info={infoOf(pack, o.id)} id={o.id} pack={pack} size="fill" hideText /> : <CardBack size="fill" />}
                </span>
                <span className="private-card-name">{name(o)}</span>
              </button>
            </div>)}
          </div>
          {ordering && <div className="private-card-guide">
            <span>Drawn first</span><span aria-hidden="true" />
            <span>{prompt.purpose === "bottom-order" ? "Bottom card" : "Drawn last"}</span>
          </div>}
        </div>}
        <ErrorNote message={error} />
        <footer>
          {decline && <Button disabled={!onChoose} onClick={e => { if (e.detail < 2) onChoose?.(decline); }}>
            {options.length ? "Take none" : "Continue"}
          </Button>}
          {ordering && <div className="private-card-arrows" role="group" aria-label="Move selected card">
            <Button aria-label="Move selected card left" disabled={!onChoose || selectedIndex <= 0}
              onClick={() => { if (selected) moveCard(selected.card, selectedIndex - 1); }}>←</Button>
            <Button aria-label="Move selected card right" disabled={!onChoose || selectedIndex < 0 || selectedIndex >= options.length - 1}
              onClick={() => { if (selected) moveCard(selected.card, selectedIndex + 1); }}>→</Button>
          </div>}
          {selected?.id && <Button onClick={() => inspect(selected)}>Enlarge</Button>}
          {options.length > 0 && <Button className="private-card-confirm" kind="primary"
            disabled={!onChoose || (!ordering && !choice)} onClick={e => {
              if (e.detail >= 2) return;
              if (ordering) onOrder?.(options.map(o => o.card));
              else if (choice) onChoose?.(choice);
            }}>
            {ordering ? "Confirm order" : action}
            {!ordering && selected && <span className="private-card-selected">{name(selected)}</span>}
          </Button>}
        </footer>
      </dialog>
      {reading && <CardReader pack={pack} reading={reading} onClose={() => read(null)} />}
    </>, document.body)}
  </>;
}
