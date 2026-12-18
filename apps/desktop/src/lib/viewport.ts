import { useSyncExternalStore } from "react";

export const COARSE_QUERY = "(pointer: coarse)";

const matches = (query: string): boolean => {
  try {
    return typeof window !== "undefined" && typeof window.matchMedia === "function" && window.matchMedia(query).matches;
  } catch {
    return false;
  }
};

function subscribe(query: string, onChange: () => void): () => void {
  try {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return () => undefined;
    const mq = window.matchMedia(query);
    mq.addEventListener?.("change", onChange);
    return () => mq.removeEventListener?.("change", onChange);
  } catch {
    return () => undefined;
  }
}

function useMedia(query: string): boolean {
  return useSyncExternalStore(
    (cb) => subscribe(query, cb),
    () => matches(query),
    () => false,
  );
}

/** A touch screen as the main pointer: enable card actions that need an alternative to hovering or dragging. */
export function useCoarsePointer(): boolean {
  return useMedia(COARSE_QUERY);
}
