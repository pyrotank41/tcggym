import type { CardInfo, CardView, PackInfo } from "@tcggym/engine-client";
import { effectiveStat } from "./cards.ts";

/**
 * What the face of a card shows, worked out from the card's own data and the pack's optional `card_face.json` hints.
 * Pure and game-neutral: the words come from the pack (stat names, colour words, kinds), none are known here.
 */
export type FaceVariant =
  /** A kind the pack lists as `resource_kinds`: its own style, no frame colour. */
  | "resource"
  /** The card has the hinted life stat (a leader): a life badge instead of the cost. */
  | "life"
  /** The card has power: a unit. */
  | "unit"
  /** Neither (a spell, a stage...). */
  | "plain";

/** The frame colour used when a card has no colour, or the pack gives none to its colour word. */
export const NEUTRAL_FRAME = "#8d93a1";

export interface FaceLayout {
  variant: FaceVariant;
  /** Frame colours: none (neutral), one, or two (split frame). */
  frame: string[];
  /** CSS `background` of the frame. */
  frameBackground: string;
  cost?: number;
  /** The base cost differs from the shown one. */
  costModified: boolean;
  baseCost?: number;
  life?: number;
  alternateBadgeLabel?: string;
  power?: number;
  /** The base power differs from the shown one (a bonus or a malus is on). */
  powerModified: boolean;
  basePower?: number;
  counter?: number;
  responseBonusLabel?: string;
  /** The type banner: the card's kind. */
  kind: string;
  /** Traits and the attribute word, for the features line. */
  features: string[];
  /** The stats of the card that have no place of their own on the face (shown as small chips on a large card). */
  extras: [string, number][];
}

/** The frame colours of a card: the pack's colour of each colour word of the card, at most two (a third is ignored). */
export function frameColors(info: CardInfo | undefined, colors: Record<string, string> | undefined): string[] {
  const out: string[] = [];
  for (const w of info?.colors ?? []) {
    const c = colors?.[w] ?? colors?.[w.toLowerCase()];
    if (c && !out.includes(c)) out.push(c);
    if (out.length === 2) break;
  }
  return out;
}

/** One colour: solid. Two: a split frame (diagonal, hard edge). None: neutral. */
export function frameBackground(frame: string[]): string {
  if (frame.length === 0) return NEUTRAL_FRAME;
  if (frame.length === 1) return frame[0]!;
  return `linear-gradient(115deg, ${frame[0]} 0 50%, ${frame[1]} 50% 100%)`;
}

export function faceLayout(info: CardInfo | undefined, view: CardView | undefined, pack: PackInfo | null | undefined): FaceLayout {
  const hints = pack?.card_face ?? null;
  const part = (p: "cost" | "power" | "counter" | "life") => {
    const stats = hints?.stats;
    if (!stats && pack?.game === "onepiece") return p;
    return p === "life" ? stats?.alternate_badge ?? stats?.life : p === "counter" ? stats?.response_bonus ?? stats?.counter : stats?.[p];
  };
  const stat = (name: string | undefined, attach?: boolean) => (name === undefined ? undefined : effectiveStat(info, view, name, attach ? pack?.attach : undefined, pack));
  const powerName = part("power");
  const power = stat(powerName, true);
  const basePower = powerName === undefined ? undefined : info?.stats[powerName];
  const costName = part("cost");
  const baseCost = costName === undefined ? undefined : info?.stats[costName];
  const lifeName = part("life");
  // A card that lists the life stat as 0 simply has none (only a leader has life).
  const life = lifeName !== undefined && (info?.stats[lifeName] ?? 0) > 0 ? info!.stats[lifeName] : undefined;
  const counterName = part("counter");
  const counter = counterName !== undefined && info?.stats[counterName] !== undefined && info.stats[counterName] > 0 ? info.stats[counterName] : undefined;
  const used = new Set([part("cost"), part("power"), part("counter"), part("life")].filter((x): x is string => !!x));
  const resource = !!info && !!hints?.resource_kinds?.includes(info.kind);
  const frame = resource ? [] : frameColors(info, hints?.colors);
  return {
    variant: resource ? "resource" : life !== undefined ? "life" : power !== undefined ? "unit" : "plain",
    frame,
    frameBackground: frameBackground(frame),
    ...(stat(part("cost")) !== undefined && life === undefined ? { cost: stat(part("cost"))! } : {}),
    costModified: stat(costName) !== undefined && baseCost !== undefined && stat(costName) !== baseCost,
    ...(baseCost !== undefined ? { baseCost } : {}),
    ...(life !== undefined ? { life, alternateBadgeLabel: lifeName } : {}),
    ...(power !== undefined ? { power } : {}),
    powerModified: power !== undefined && basePower !== undefined && power !== basePower,
    ...(basePower !== undefined ? { basePower } : {}),
    ...(counter !== undefined ? { counter, responseBonusLabel: counterName } : {}),
    kind: info?.kind ?? "",
    features: [...(info?.traits ?? []), ...(info?.attribute ? [info.attribute] : [])],
    extras: Object.entries(info?.stats ?? {}).filter(([k, v]) => !used.has(k) && v !== 0),
  };
}
