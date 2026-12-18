import { useEffect, useState, useSyncExternalStore } from "react";
import { useSettings } from "../app/context.tsx";
import { backgroundLayers } from "../lib/backgrounds.ts";

/** Whether the dark theme is showing (the setting, or the system's choice when the setting follows it). */
export function useIsDark(): boolean {
  const theme = useSettings((s) => s.theme);
  const query = () => {
    try {
      return typeof matchMedia === "function" && matchMedia("(prefers-color-scheme: dark)").matches;
    } catch {
      return false;
    }
  };
  const [sys, setSys] = useState(query);
  useEffect(() => {
    if (theme !== "system" || typeof matchMedia !== "function") return;
    const mq = matchMedia("(prefers-color-scheme: dark)");
    const on = () => setSys(mq.matches);
    mq.addEventListener?.("change", on);
    return () => mq.removeEventListener?.("change", on);
  }, [theme]);
  return theme === "dark" || (theme === "system" && sys);
}

// Keep the saved preference intact when the OS temporarily requests solid surfaces.
const solid = typeof matchMedia === "function" ? matchMedia("(prefers-reduced-transparency: reduce), (forced-colors: active)") : null;
function subscribe(change: () => void) {
  solid?.addEventListener?.("change", change);
  return () => solid?.removeEventListener?.("change", change);
}
export function useSolidSurfaces() {
  return useSyncExternalStore(subscribe, () => solid?.matches ?? false);
}

/**
 * The table background: one fixed layer behind the whole window content (never above a card, never taking the pointer, never animated,
 * so reduced motion needs nothing). Midnight gets a soft wash of colour behind glass.
 */
export function TableBackdrop({ glass = false }: { glass?: boolean }) {
  const id = useSettings((s) => s.tableBackground);
  const dim = useSettings((s) => s.tableDim);
  const image = useSettings((s) => s.tableImage);
  const dark = useIsDark();
  const bg = backgroundLayers(id, dark, dim, image, glass);
  if (!bg) return null;
  return <div aria-hidden="true" data-testid="table-backdrop" data-background={id} data-dim={dim} style={{ position: "fixed", inset: 0, zIndex: -1, pointerEvents: "none", background: bg }} />;
}
