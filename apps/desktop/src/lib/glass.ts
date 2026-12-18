import type { CSSProperties } from "react";

export const glassControls = {
  mat: { label: "Playmat opacity", min: 25, max: 100, unit: "%" },
  panels: { label: "Panel opacity", min: 70, max: 100, unit: "%" },
  blur: { label: "Background blur", min: 0, max: 32, unit: "px" },
  rim: { label: "Edge highlight", min: 0, max: 60, unit: "%" },
} as const;

export type GlassControl = keyof typeof glassControls;
export const glassKeys = Object.keys(glassControls) as GlassControl[];
export type Glass = { enabled: boolean } & Record<GlassControl, number>;
export const defaultGlass: Glass = { enabled: true, mat: 31, panels: 73, blur: 2, rim: 28 };

export function readGlass(saved?: Partial<Glass>): Glass {
  const next = { ...defaultGlass };
  if (typeof saved?.enabled === "boolean") next.enabled = saved.enabled;
  for (const key of glassKeys) {
    const value = saved?.[key];
    const { min, max } = glassControls[key];
    if (typeof value === "number" && Number.isFinite(value)) next[key] = Math.max(min, Math.min(max, Math.round(value)));
  }
  return next;
}

export function glassStyle(g: Glass): CSSProperties {
  return {
    "--glass-mat": g.mat + "%",
    "--glass-panels": g.panels + "%",
    "--glass-filter": g.blur ? "blur(" + g.blur + "px)" : "none",
    "--glass-rim": g.rim / 100,
  } as CSSProperties;
}
