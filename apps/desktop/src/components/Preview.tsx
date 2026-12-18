import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { CardInfo, CardView, PackInfo, View } from "@tcggym/engine-client";
import { findCard } from "../lib/anim.ts";
import { cardRules, effectiveStat } from "../lib/cards.ts";
import { effectCostText, effectTriggerText } from "../lib/choices.ts";
import { CardFace } from "./CardFace.tsx";
import { useOptionalServices } from "../app/context.tsx";

export const PREVIEW_NOTE = "Officially revealed, not yet released. Text and rules support may change.";

/** A preview card (beta rules): the mark, its one-line note and a pre-filled report when it plays wrong. */
export function PreviewMark({ info, pack }: { info: CardInfo | undefined; pack: PackInfo }) {
  const report = useOptionalServices()?.platform.updater?.reportPreviewCard;
  const [failed, setFailed] = useState<string | null>(null);
  if (!info?.preview) return null;
  return <div className="preview-mark" data-preview-card>
    <span className="preview-mark-label">Preview</span>
    <span className="preview-mark-note">{PREVIEW_NOTE}</span>
    {report && <button type="button" className="preview-mark-report"
      onClick={() => report(info.id, pack.pack_version).then(() => setFailed(null), (e: unknown) => setFailed(typeof e === "string" ? e : "Could not open the report."))}>
      Report a problem with this card
    </button>}
    {failed && <span role="alert" className="preview-mark-note">{failed}</span>}
  </div>;
}

/** A card the viewer may see, shown large in the side panel while the pointer or keyboard focus is on it. */
export interface Previewed {
  info: CardInfo | undefined;
  id?: string | undefined;
  view?: CardView | undefined;
}

/** Set the previewed card (`from`: the element the pointer or focus is on), or null when the pointer or focus leaves it. */
export type PreviewSetter = (p: Previewed | null, from?: Element | null) => void;
export const PreviewContext = createContext<PreviewSetter>(() => undefined);
export const usePreviewSetter = () => useContext(PreviewContext);

/** How long a "pointer left" waits before it clears the preview: a card that re-mounts under the pointer takes the preview straight back. */
export const PREVIEW_CLEAR_MS = 80;

/**
 * The previewed card, kept steady for reading. It changes only when the pointer (or focus) goes to another card or leaves the card;
 * a new position of the game never clears it (the old code cleared it on every update, so the text vanished when the opponent moved).
 * If the card under the pointer disappears (it moved, was replaced, left play) its preview stays up until the pointer next moves, since
 * the browser sends no "leave" for an element that is gone. A leave is applied after a short wait so that a card that is re-drawn
 * (leave, then enter again) does not flicker.
 */
export function usePreviewState(): [Previewed | null, PreviewSetter] {
  const [card, setCard] = useState<Previewed | null>(null);
  const from = useRef<Element | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const cancel = () => {
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
  };
  const set = useCallback<PreviewSetter>((p, el) => {
    cancel();
    if (p) {
      from.current = el ?? null;
      setCard(p);
    } else {
      timer.current = setTimeout(() => {
        timer.current = null;
        from.current = null;
        setCard(null);
      }, PREVIEW_CLEAR_MS);
    }
  }, []);
  useEffect(() => {
    // The pointer moved: if the element the preview came from is gone from the page and nothing took over, the pointer is on something else now.
    const moved = () => {
      const el = from.current;
      if (el && !el.isConnected) {
        from.current = null;
        setCard(null);
      }
    };
    window.addEventListener("pointermove", moved, true);
    return () => {
      window.removeEventListener("pointermove", moved, true);
      cancel();
    };
  }, []);
  return [card, set];
}

/** Printed wording stays plain text. Emphasize timing and keyword brackets without rewriting them. */
export function PrintedRules({ text }: { text: string }) {
  return <>{text.split(/(\[[^\]\n]{1,56}\])/g).map((piece, index, parts) =>
    index % 2 ? <strong className={piece === "[Trigger]" && (index === 1 && !parts[0] || parts[index - 1]?.endsWith("\n")) ? "rule-trigger" : "rule-keyword"} key={index}>{piece}</strong> : piece
  )}</>;
}

/** The large preview: the card, then its full rules text in an area of its own (scrolls when long). */
export function PreviewPanel({ card, pack, stacked = false, compact = false, emptyHint, enlargeHint = false }: { enlargeHint?: boolean; card: Previewed | null; pack: PackInfo; /** In a narrow bar: the card above its text, filling the remaining height. */ stacked?: boolean; /** In a phone sheet: a small card beside its stats, the text underneath. */ compact?: boolean; emptyHint?: string | undefined }) {
  const box = stacked ? "preview-box" : "";
  if (!card) {
    return (
      <section aria-label="Card preview" className={`empty-preview rounded-lg border border-line bg-surface p-3 text-sm text-muted ${box}`}>
        {emptyHint ?? (stacked ? "Point at a card to read it." : "Point at a card to see it larger, with its full text.")}
      </section>
    );
  }
  const { info, id, view } = card;
  const rulesText = cardRules(info);
  const power = effectiveStat(info, view, "power", pack.attach, pack);
  const cost = effectiveStat(info, view, "cost");
  if (stacked || compact) {
    // Shared play keeps the image and printed wording together. Touch uses a compact sheet.
    const stats = Object.entries(info?.stats ?? {}).filter(([k, v]) => k !== "cost" && k !== "power" && v !== 0);
    return (
      <section aria-label="Card preview" data-imported={info?.text?.startsWith("Coverage import:") || undefined} className={`preview-box preview-plate ${compact ? "is-compact" : ""}`}>
        <div className="pv-top">
          <div className="pv-card">
            <CardFace info={info} id={id} view={view} pack={pack} size="fill" hideText />
          </div>
          <div className="pv-stats">
            <h2>{info?.name ?? id ?? "Unknown card"}</h2>
            {info?.kind && <div>{info.kind}</div>}
            {(info?.colors ?? []).length > 0 && <div>{info!.colors.join(" / ")}</div>}
            {cost !== undefined && <div>Cost {cost}</div>}
            {power !== undefined && <div>Power {power}</div>}
            {stats.map(([k, v]) => (
              <div key={k}>
                {k.replace(/_/g, " ")} {v}
              </div>
            ))}
            {(info?.traits ?? []).length > 0 && <div>{info!.traits.join(" / ")}</div>}
            <div className="pv-id">{info?.id ?? id}</div>
          </div>
        </div>
        <PreviewMark info={info} pack={pack} />
        <div aria-label="Card text" className="pv-text">
          {rulesText ? <PrintedRules text={rulesText} /> : <span className="text-muted">No rules text.</span>}
        </div>
        {(info?.effects?.length ?? 0) > 0 && (
          <ul className="pv-effects">
            {info!.effects!.map((e, i) => (
              <li key={i}>
                {effectTriggerText(e)}
                {e.trigger === "activate" ? ` (${effectCostText(e)})` : ""}
              </li>
            ))}
          </ul>
        )}
        {enlargeHint && <span className="pv-enlarge">Right-click to enlarge</span>}
      </section>
    );
  }
  return (
    <section aria-label="Card preview" className={`flex rounded-lg border border-line bg-surface p-2 ${stacked ? `${box} flex-col items-center gap-2` : "gap-3"}`}>
      <CardFace info={info} id={id} view={view} pack={pack} size="lg" hideText />
      <div className={`min-w-0 text-sm ${stacked ? "w-full" : "flex-1"}`}>
        <h2 className="break-words font-semibold leading-tight">{info?.name ?? id ?? "Unknown card"}</h2>
        <PreviewMark info={info} pack={pack} />
        <p className="text-xs text-muted">
          {[info?.kind, cost !== undefined ? `cost ${cost}` : null, power !== undefined ? `power ${power}` : null].filter(Boolean).join(" · ")}
        </p>
        <div aria-label="Card text" className={`mt-1 whitespace-pre-wrap break-words text-xs leading-snug ${stacked ? "" : "max-h-44 overflow-y-auto"}`}>
          {rulesText || <span className="text-muted">No rules text.</span>}
        </div>
        {(info?.effects?.length ?? 0) > 0 && (
          <ul className="mt-1 text-[11px] text-muted">
            {info!.effects!.map((e, i) => (
              <li key={i}>
                {effectTriggerText(e)}
                {e.trigger === "activate" ? ` (${effectCostText(e)})` : ""}
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}

/** The previewed card as it is now (its power or tired state may have changed since the pointer arrived); if it is gone from the view, as it was. */
export function currentPreview(card: Previewed | null, view: View | null | undefined): Previewed | null {
  if (!card?.view) return card;
  const now = findCard(view, card.view.handle);
  return now && now.id === card.view.id ? { ...card, view: now } : card;
}

/** Shared read-only enlargement for visible cards on the mat or in a search. */
export function CardReader({ reading, pack, onClose }: { reading: Previewed; pack: PackInfo; onClose: () => void }) {
  const readingDialog = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const dialog = readingDialog.current;
    if (reading && dialog && !dialog.open) dialog.showModal();
  }, [reading]);
  return (
    <dialog ref={readingDialog} className="card-reading" aria-label={reading.info?.name ?? reading.id} onClose={onClose}>
      <div className="card-reading-body">
        <div className="card-reading-face">
          <CardFace info={reading.info} id={reading.id} pack={pack} size="fill" hideText />
        </div>
        <div className="card-reading-details">
          <form method="dialog"><button type="submit" autoFocus>Close</button></form>
          <h2>{reading.info?.name ?? reading.id}</h2>
          <p className="card-reading-id">{reading.id}</p>
          {reading.info?.text && !reading.info.text.startsWith("Coverage import:") && (
            <p aria-label="Card text" className="card-reading-text"><PrintedRules text={reading.info.text} /></p>
          )}
        </div>
      </div>
    </dialog>
  );
}
