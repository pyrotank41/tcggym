import { useLayoutEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { FinalZones, PackInfo } from "@tcggym/engine-client";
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
  const labels = { hand: "Hand", life: pack.game === "onepiece" ? "Life" : pack.damage_zone ?? "Life", deck: reveal ? "Deck list" : "Deck" };
  const cards = player[zone];
  const id = cards[index];
  const info = id ? infoOf(pack, id) : undefined;
  const title = other ? "Opponent’s cards" : "Your cards";
  const zones: (keyof FinalZones)[] = pack.damage_zone || pack.game === "onepiece" ? ["hand", "life", "deck"] : ["hand", "deck"];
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
          {labels[z]} <b>{player[z].length}</b>
        </button>)}
        {!reveal && zone !== "hand" && !!cards.length && <span>Top card first</span>}
      </div>
      {id ? <div className="final-body">
        <div className="final-grid" key={seat + zone}>
          {cards.map((card, i) => {
            const data = infoOf(pack, card);
            return <button type="button" key={i} aria-label={reveal ? data?.name ?? card : `${i + 1}. ${data?.name ?? card}`} aria-pressed={index === i}
              onClick={() => select(i)} onFocus={() => select(i)} onMouseEnter={() => select(i)}>
              <CardFace id={card} info={data} pack={pack} size="fill" hideText />
              {!reveal && zone !== "hand" && <b>{i + 1}</b>}
            </button>;
          })}
        </div>
        <aside>
          <div><CardFace id={id} info={info} pack={pack} size="fill" hideText /></div>
          <h3>{info?.name ?? id}</h3>
          <small>{id}</small>
          <p>{cardRules(info)}</p>
        </aside>
      </div> : <p className="final-empty" role="status">No cards left in {labels[zone]}.</p>}
      </>}
    </dialog>, document.body)}
  </>;
}
