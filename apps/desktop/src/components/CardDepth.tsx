import { createContext, useSyncExternalStore, type CSSProperties, type MouseEvent } from "react";

export const SolidTable = createContext(false);

const reduced = typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : null;
function subscribe(onChange: () => void) {
  reduced?.addEventListener?.("change", onChange);
  return () => reduced?.removeEventListener?.("change", onChange);
}

export function useReducedMotion() {
  return useSyncExternalStore(subscribe, () => reduced?.matches ?? false);
}

// Each strip is a plane perpendicular to the print. None carries card information.
export function CardEdges() {
  return <>
    <span aria-hidden="true" className="stock-edge stock-left" />
    <span aria-hidden="true" className="stock-edge stock-right" />
    <span aria-hidden="true" className="stock-edge stock-top" />
    <span aria-hidden="true" className="stock-edge stock-bottom" />
  </>;
}

// Compress the large deck's range to stay within the pad. Its top stays exactly
// on the measured slot, including when the last card leaves the pile.
export function DeckStock({ count, resource }: { count: number; resource: boolean }) {
  if (count < 2) return null;
  const depth = Math.min(15, 3 + (count - 1) * (resource ? 0.86 : 0.26));
  return <div aria-hidden="true" className="deck-stock" style={{ "--thickness": depth + "px" } as CSSProperties}>
    <CardEdges />
  </div>;
}

// The pointer target never moves. Convert screen coordinates into the
// card's local axes, including sideways Life and upside-down opponents.
export function tiltCard(event: MouseEvent<HTMLElement>) {
  const button = event.currentTarget;
  if (event.buttons || button.closest("[data-moving]")) return;
  const rect = button.getBoundingClientRect();
  if (!rect.width || !rect.height) return;
  const dx = Math.max(-1, Math.min(1, 2 * (event.clientX - rect.left) / rect.width - 1));
  const dy = Math.max(-1, Math.min(1, 2 * (event.clientY - rect.top) / rect.height - 1));
  const turn = button.closest<HTMLElement>("[data-turn]")?.dataset.turn;
  const [x, y] = turn === "90" ? [dy, -dx] : turn === "180" ? [-dx, -dy] : turn === "270" ? [-dy, dx] : [dx, dy];
  button.style.setProperty("--pitch", (-y * 8).toFixed(1) + "deg");
  button.style.setProperty("--yaw", (x * 11).toFixed(1) + "deg");
}
