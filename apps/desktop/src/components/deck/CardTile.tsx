import { useEffect, useRef } from "react";
import type { CardInfo, PackInfo } from "@tcggym/engine-client";
import { isPlayable } from "../../lib/decks.ts";
import { CardFace } from "../CardFace.tsx";
import { LONG_PRESS_MS, LONG_PRESS_SLOP } from "../Touch.tsx";

export type BanMark = { label: string; description: string };

/** Hover/focus/right-click/long-press give the large preview; the press handlers are shared by pool tiles, leader tiles and deck rows. */
export function usePreviewPress(card: CardInfo, onPreview: (card: CardInfo, open?: boolean) => void) {
  const press = useRef<{ x: number; y: number; timer: ReturnType<typeof setTimeout> } | null>(null);
  const held = useRef(false);
  const touch = useRef(false);
  const cancel = () => {
    if (press.current) clearTimeout(press.current.timer);
    press.current = null;
  };
  useEffect(() => cancel, []);
  return {
    held,
    touch,
    handlers: {
      onMouseEnter: () => onPreview(card), onFocus: () => onPreview(card),
      onPointerDown: (e: React.PointerEvent) => {
        cancel();
        touch.current = e.pointerType === "touch";
        held.current = false;
        if (e.pointerType !== "touch") return;
        press.current = { x: e.clientX, y: e.clientY, timer: setTimeout(() => { held.current = true; onPreview(card, true); }, LONG_PRESS_MS) };
      },
      onPointerMove: (e: React.PointerEvent) => {
        if (press.current && Math.hypot(e.clientX - press.current.x, e.clientY - press.current.y) > LONG_PRESS_SLOP) cancel();
      },
      onPointerUp: cancel, onPointerCancel: cancel, onPointerLeave: cancel,
    },
  };
}

/** One card in the pool (or the Leader picker). Click adds a copy; a tile that cannot be added is dimmed and says why. */
export function CardTile({ card, pack, inDeck, action, ban, blocked, outsideFormat, caption, onPick, onPreview }: {
  card: CardInfo; pack: PackInfo; inDeck?: number; action: string; ban?: BanMark; /** Why one more copy cannot be added. */ blocked?: string | null;
  outsideFormat?: string; caption?: boolean; onPick?: () => void; onPreview(card: CardInfo, open?: boolean): void;
}) {
  const { held, handlers } = usePreviewPress(card, onPreview);
  const playable = isPlayable(card);
  const reason = blocked ?? undefined;
  const label = outsideFormat ? `Not in ${outsideFormat}` : undefined;
  const hint = [...new Set([label, ban?.description, reason].filter(Boolean))].join(" ");
  return <button type="button"
    aria-label={`${action} ${card.name} (${card.id})${card.preview ? ", preview card" : ""}${inDeck ? `, ${inDeck} in deck` : ""}${hint ? `. ${hint}` : ""}`}
    aria-disabled={reason ? true : undefined}
    title={hint || undefined}
    className={`deck-card ${label ? "deck-card-outside" : ""} ${!playable ? "deck-card-blocked" : ""} ${reason && playable ? "deck-card-dim" : ""} ${inDeck ? "deck-card-in" : ""}`}
    {...handlers}
    onContextMenu={(e) => { e.preventDefault(); onPreview(card, true); }}
    onClick={() => { if (!held.current) { if (onPick) onPick(); else onPreview(card, true); } held.current = false; }}>
    <CardFace pack={pack} info={card} size="fill" hideText />
    {label ? <span className="deck-format-label">{label}</span>
      : ban && <span className="deck-ban-label">{ban.label}</span>}
    {card.preview && <span className="deck-preview-label" title="Officially revealed, not yet released.">Preview</span>}
    {!!inDeck && <span className="deck-count" aria-hidden="true">×{inDeck}</span>}
    {!playable && <span className="deck-blocked-label">Blocked</span>}
    {caption && <span className="deck-tile-name">{card.name}</span>}
  </button>;
}

/** A compact deck-list row: cost chip, name, number, count, and − / + buttons. Click or right-click removes one copy. */
export function DeckRow({ card, count, ban, canAdd, onAdd, onRemove, onPreview }: {
  card: CardInfo; count: number; ban?: BanMark; canAdd: boolean; onAdd(): void; onRemove(): void; onPreview(card: CardInfo, open?: boolean): void;
}) {
  const { held, touch, handlers } = usePreviewPress(card, onPreview);
  return <li className="deck-row">
    <button type="button" className={`deck-row-main ${!isPlayable(card) ? "deck-row-blocked" : ""}`} title={ban?.description}
      aria-label={`Remove ${card.name} (${card.id}), ${count} ${count === 1 ? "copy" : "copies"}${ban ? `. ${ban.description}` : ""}`}
      {...handlers}
      onContextMenu={(e) => {
        e.preventDefault();
        if (touch.current || held.current) {
          held.current = true;
          onPreview(card, true);
        } else onRemove();
      }}
      onClick={() => { if (!held.current) onRemove(); held.current = false; }}>
      <span className="deck-cost" aria-hidden="true">{card.stats.cost ?? "–"}</span>
      <span className="deck-row-name"><b>{card.name}</b><small>{card.id}{card.preview ? " · Preview" : ""}{ban ? ` · ${ban.label}` : ""}{!isPlayable(card) ? " · Blocked" : ""}</small></span>
      <span className="deck-count deck-row-count">×{count}</span>
    </button>
    <button type="button" className="deck-step" aria-label={`Decrease ${card.name}`} onClick={onRemove}>−</button>
    <button type="button" className="deck-step" aria-label={`Increase ${card.name}`} aria-disabled={!canAdd || undefined} onClick={onAdd}>+</button>
  </li>;
}
