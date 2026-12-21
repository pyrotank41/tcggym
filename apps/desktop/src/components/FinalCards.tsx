import { useLayoutEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { CardView, FinalZones, PackInfo } from "@tcggym/engine-client";
import { cardRules, infoOf } from "../lib/cards.ts";
import { CardFace } from "./CardFace.tsx";
import { Button } from "./Ui.tsx";

export interface PileSelection {
  seat: number;
  zone: keyof FinalZones;
  index: number;
}

export function FinalCards({ piles, reveal, viewer, pack, openOnMount = false, selection, onDismiss }: {
  piles?: FinalZones[]; reveal?: FinalZones; viewer: number; pack: PackInfo; openOnMount?: boolean;
  selection?: PileSelection; onDismiss?: () => void;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const heading = useId();
  const [visible, show] = useState(openOnMount || !!selection);
  useLayoutEffect(() => { if (visible) modal.current?.showModal(); }, [visible]);
  const [other, setOther] = useState(selection?.seat !== viewer);
  const [zone, setZone] = useState<keyof FinalZones>(selection?.zone ?? "hand");
  const [index, select] = useState(selection?.index ?? 0);
  const seat = other ? 1 - viewer : viewer;
  const player = reveal ?? (piles?.length === 2 ? piles[seat] : undefined);
  if (!player) return null;
  const labels = { hand: "Hand", life: !pack.damage_zone || pack.damage_zone === "life" ? "Life" : pack.damage_zone, deck: reveal ? "Deck list" : "Deck", deck_list: "Deck list" };
  const cards = player[zone] ?? [];
  const title = other ? "Opponent’s cards" : "Your cards";
  const zones: (keyof FinalZones)[] = pack.damage_zone || player.life.length ? ["hand", "life", "deck"] : ["hand", "deck"];
  if (!reveal && player.deck_list) zones.push("deck_list");
  return <>
    {!selection && <Button onClick={() => { setOther(true); setZone("hand"); select(0); show(true); }}>Opponent’s cards</Button>}
    {createPortal(<dialog className="final-cards" ref={modal} aria-labelledby={heading} onClose={() => { show(false); onDismiss?.(); }}>
      {visible && <>
      <header>
        <div><small>Match review · Player {seat + 1}</small><h2 id={heading}>{title}</h2></div>
        {!reveal && <Button onClick={() => { setOther(!other); select(0); }}>{other ? "See your cards" : "See opponent’s cards"}</Button>}
        <Button onClick={() => modal.current?.close()}>Close</Button>
      </header>
      <div className="final-tabs" role="group" aria-label="Card piles">
        {zones.map(z => <button key={z} type="button" aria-pressed={zone === z} onClick={() => { setZone(z); select(0); }}>
          {labels[z]} <b>{player[z]?.length}</b>
        </button>)}
        {!reveal && !!cards.length && (zone === "deck" ? <span>Next draw first</span> : zone === "life" ? <span>Top card first</span> : null)}
      </div>
      {cards[index] ? <PileContents key={seat + zone} cards={cards} pack={pack} index={index} select={select}
        mode={reveal || zone === "deck_list" ? "reveal" : zone === "hand" ? "hand" : "pile"} /> : <p className="final-empty" role="status">No cards left in {labels[zone]}.</p>}
      </>}
    </dialog>, document.body)}
  </>;
}

/** During play only the visible pile is passed in. No post-match data is needed. */
export function TrashCards({ cards, title, pack, onDismiss }: {
  cards: CardView[]; title: string; pack: PackInfo; onDismiss: () => void;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const heading = useId();
  const [selected, select] = useState(cards.at(-1)?.handle);
  useLayoutEffect(() => { modal.current?.showModal(); }, []);
  // The board draws the last card on top. Keep the inspected copy selected as new cards arrive.
  const ordered = [...cards].reverse();
  const index = Math.max(0, ordered.findIndex(c => c.handle === selected));
  return createPortal(<dialog className="final-cards" ref={modal} aria-labelledby={heading} onClose={onDismiss}>
    <header>
      <div><small>{cards.length} {cards.length === 1 ? "card" : "cards"} · Top card first</small><h2 id={heading}>{title}</h2></div>
      <Button onClick={() => modal.current?.close()}>Close</Button>
    </header>
    <PileContents cards={ordered.map(c => c.id)} pack={pack} index={index} select={i => select(ordered[i]?.handle)} mode="pile" />
  </dialog>, document.body);
}

function PileContents({ cards, pack, index, select, mode }: {
  cards: string[]; pack: PackInfo; index: number; select: (i: number) => void; mode: "pile" | "hand" | "reveal";
}) {
  const id = cards[index]!;
  const info = infoOf(pack, id);
  return <div className="final-body">
    <div className="final-grid">
      {cards.map((card, i) => {
        const data = infoOf(pack, card);
        return <button type="button" key={i} aria-label={mode === "reveal" ? data?.name ?? card : `${i + 1}. ${data?.name ?? card}`} aria-pressed={index === i}
          onClick={() => select(i)} onFocus={() => select(i)} onMouseEnter={() => select(i)}>
          <CardFace id={card} info={data} pack={pack} size="fill" hideText />
          {mode === "pile" && <b>{i + 1}</b>}
        </button>;
      })}
    </div>
    <aside>
      <div><CardFace id={id} info={info} pack={pack} size="fill" hideText /></div>
      <h3>{info?.name ?? id}</h3>
      <small>{id}</small>
      <p>{cardRules(info)}</p>
    </aside>
  </div>;
}
