import { useEffect, useMemo, useState } from "react";
import type { Choice, Handle, PackInfo, View } from "@tcggym/engine-client";
import { boardPayment } from "../lib/reach.ts";
import { Button } from "./Ui.tsx";

export function useDonPayment(view: View | undefined, pack: PackInfo | null | undefined, revision?: number) {
  const pick = useMemo(() => view && pack ? boardPayment(view, pack) : null, [view, pack]);
  // Keep local edits across a poll of the same position. Never carry them to the next decision.
  const key = pick && (revision === undefined ? view : JSON.stringify([revision, view?.viewer, pick]));
  const [selection, setSelection] = useState<{ key: typeof key; cards: Handle[] } | null>(null);
  useEffect(() => {
    setSelection(null);
    if (!key) return;
    function escape(e: KeyboardEvent) {
      if (e.key === "Escape" && !document.querySelector("dialog[open]")) setSelection(null);
    }
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [key]);
  if (!pick) return null;
  const { cards, total, single, other } = pick;
  const selected = selection && selection.key === key ? selection.cards : [];
  function toggle(h: Handle) {
    if (!cards.includes(h)) return;
    if (selected.includes(h)) setSelection({ key, cards: selected.filter(c => c !== h) });
    else if (selected.length < total) setSelection({ key, cards: [...selected, h] });
  }
  const choice = selected.length === total ? selected.includes(single.card) ? single : other : null;
  return { cards, selected, total, choice, toggle, clear: () => setSelection(null) };
}

export type DonPayment = NonNullable<ReturnType<typeof useDonPayment>>;

export function PaymentPanel({ payment, onPay, disabled }: { payment: DonPayment; onPay: (c: Choice) => void; disabled: boolean }) {
  const { total, selected, choice, clear } = payment;
  return <section className="prompt-box" aria-label="DON!! payment">
    <h2>Pay {total} DON!!</h2>
    <p>Choose cards in your cost area. Each pays 1.</p>
    <p className="my-2 font-semibold" role="status">{selected.length} of {total} selected</p>
    <div className="flex flex-wrap gap-2">
      <Button disabled={disabled || !selected.length} onClick={clear}>Clear</Button>
      <Button kind="primary" disabled={disabled || !choice} onClick={() => choice && onPay(choice)}>Pay</Button>
    </div>
  </section>;
}
