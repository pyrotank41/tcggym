import { CardEdges, SolidTable, tiltCard } from "./CardDepth.tsx";
import { useContext, useRef, type ReactNode } from "react";
import type { CardInfo, CardView, PackInfo } from "@tcggym/engine-client";
import { CardBack, CardFace, type CardSize } from "./CardFace.tsx";
import { usePreviewSetter } from "./Preview.tsx";
import { cardRules } from "../lib/cards.ts";
import { LONG_PRESS_MS, LONG_PRESS_SLOP, useTouchTap } from "./Touch.tsx";

export interface CardAction {
  /** What happens on activation, in words ("Play Ember Pup"). */
  label: string;
  /** `e`: the click, so a modifier key can mean "add to the selection". */
  onActivate(e?: { shiftKey?: boolean; metaKey?: boolean; ctrlKey?: boolean }): void;
  /** Touch: a tap on this card does the action at once (it is a target being picked) instead of selecting it. */
  direct?: boolean;
  draggable?: boolean;
  onDragStart?(e: React.DragEvent): void;
  onDragEnd?(): void;
}

interface Props {
  info: CardInfo | undefined;
  id?: string;
  view?: CardView;
  pack: PackInfo;
  size?: CardSize;
  action?: CardAction | null;
  /** The card is chosen (for example the attacker waiting for a target). */
  selected?: boolean;
  /** The card can be chosen as a target of the current selection. */
  targetable?: boolean;
  /** Something is being chosen and this card is not part of it. */
  dimmed?: boolean;
  /** Much darker than `dimmed`: the card cannot be picked for the question that is open. */
  muted?: boolean;
  /** The card is one of the choices of the open question: shown at full brightness, even when it is rested. */
  offered?: boolean;
  /** Part of a multiple choice: a check mark shows it beyond the outline colour. */
  checked?: boolean;
  /** Resource counters expand in place instead of opening a reader. */
  compactResource?: "deck" | "pool";
  /** A card with no action can still be reached with the keyboard (focus shows it in the preview). */
  focusable?: boolean;
  /** The board draws its own count of attached cards (the face leaves its own off). */
  hideAttached?: boolean;
  children?: ReactNode;
}

export function describeCard(info: CardInfo | undefined, view: CardView | undefined, id?: string) {
  const name = info?.name ?? id ?? "unknown card";
  const parts = [name];
  if (info?.stats["cost"] !== undefined) parts.push(`cost ${info.stats["cost"]}`);
  if (info?.stats["power"] !== undefined) parts.push(`power ${info.stats["power"]}`);
  if (view?.rested) parts.push("rested");
  return parts.join(", ");
}

/** A visible card. It is a real button only when the legal choices say it can be used. */
export function CardButton({ info, id, view, pack, size = "md", action, selected, targetable, dimmed, muted, offered, checked, compactResource, focusable, hideAttached }: Props) {
  const preview = usePreviewSetter();
  const touch = useTouchTap();
  const handle = view?.handle;
  const tap = !compactResource && touch !== null && handle !== undefined ? { touch, handle } : null;
  // A mouse previews on hover. With touch the browser's imitation of hover must not preview (a tap selects, nothing else).
  const hover = touch || compactResource ? {} : { onMouseEnter: (e: React.MouseEvent) => preview({ info, id, view }, e.currentTarget), onMouseLeave: () => preview(null), onFocus: (e: React.FocusEvent) => preview({ info, id, view }, e.currentTarget), onBlur: () => preview(null) };
  // Long press: a large view while the finger stays; the click that may follow its release is swallowed.
  const press = useRef<{ timer: ReturnType<typeof setTimeout> | null; x: number; y: number; fired: boolean }>({ timer: null, x: 0, y: 0, fired: false });
  const stop = () => {
    if (press.current.timer !== null) clearTimeout(press.current.timer);
    press.current.timer = null;
  };
  const touchProps = tap
    ? {
        onPointerDown: (e: React.PointerEvent) => {
          if (e.pointerType === "mouse") return;
          stop();
          press.current.x = e.clientX;
          press.current.y = e.clientY;
          press.current.fired = false;
          press.current.timer = setTimeout(() => {
            press.current.timer = null;
            press.current.fired = true;
            tap.touch.zoom(tap.handle);
            setTimeout(() => (press.current.fired = false), 700);
          }, LONG_PRESS_MS);
        },
        onPointerMove: (e: React.PointerEvent) => {
          if (press.current.timer !== null && Math.hypot(e.clientX - press.current.x, e.clientY - press.current.y) > LONG_PRESS_SLOP) stop();
        },
        onPointerUp: stop,
        onPointerCancel: stop,
        onContextMenu: (e: React.MouseEvent) => e.preventDefault(),
      }
    : {};
  const tapped = tap !== null && tap.touch.tapped === tap.handle;
  const onTap = (e: React.MouseEvent) => {
    if (press.current.fired) {
      press.current.fired = false;
      return;
    }
    if (tap && !action?.direct) tap.touch.select(tap.handle);
    else action?.onActivate(e);
  };
  const restricted = pack.flags?.some((flag) =>
    (flag.meaning === "skip-refresh" || flag.meaning === "cannot-attack") && view?.flags?.includes(flag.name));
  const dim = dimmed || restricted;
  const solid = useContext(SolidTable) && size === "fill" && compactResource !== "deck" && !touch;
  const print = compactResource === "deck" ? <CardBack resource size={size} label="DON!! deck" /> : <CardFace info={info} id={id} view={view} pack={pack} size={size} hideAttached={hideAttached} className={[dim ? "cf-dimmed" : "", muted ? "cf-muted" : "", offered ? "cf-offered" : ""].filter(Boolean).join(" ") || undefined} />;
  const face = solid ? (
    <div className="card-lift">
      <div className="card-solid"><CardEdges />{print}</div>
    </div>
  ) : print;
  const box = size === "fill" ? "block h-full w-full" : "";
  const ring = tapped || selected ? "outline outline-2 outline-accent" : offered ? "outline outline-2 outline-offset-1 outline-accent/70" : targetable ? "outline outline-2 outline-bad" : "";
  const label = describeCard(info, view, id);
  if (!action) {
    return (
      <div onMouseMove={solid ? tiltCard : undefined} data-card-handle={view?.handle} data-tapped={tapped || undefined} data-dimmed={dim || undefined} aria-label={label} role="group" tabIndex={focusable ? 0 : undefined} data-resource={compactResource || undefined} title={compactResource || pack.game === "onepiece" ? undefined : info?.text ? `${info.name}: ${cardRules(info)}` : info?.name} {...hover} {...touchProps} onClick={tap ? onTap : undefined} className={`rounded-lg ${box} ${ring}`}>
        {face}
      </div>
    );
  }
  return (
    <button
      type="button"
      data-card-handle={view?.handle}
      onMouseMove={solid ? tiltCard : undefined}
      data-tapped={tapped || undefined} data-dimmed={dim || undefined}
      aria-label={`${label}. ${action.label}`}
      aria-pressed={selected}
      data-resource={compactResource || undefined}
      title={compactResource ? undefined : action.label}
      {...hover}
      draggable={action.draggable}
      onDragStart={action.onDragStart}
      onDragEnd={action.onDragEnd}
      {...touchProps}
      onClick={tap ? onTap : (e) => action.onActivate(e)}
      className={`rounded-lg cursor-pointer ${checked ? "relative" : ""} ${box} ${ring}`}
    >
      {face}
      {checked && <span className="sel-check" aria-hidden="true">
        <svg viewBox="0 0 16 16" width="80%" height="80%" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round"><path d="m3 8 3.3 3.4L13 4.8" /></svg>
      </span>}
    </button>
  );
}
