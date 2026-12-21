import type { PackInfo, View } from "@tcggym/engine-client";
import type { Ghost } from "./anim.ts";

/** Only pause for faces actually in this viewer's public discard pile. */
export function discardCaption(g: Ghost, view: View, pack: PackInfo) {
  const { seat, zone } = g.toEnd;
  if (g.handle == null || !g.faceTo || seat === view.viewer || zone !== pack.roles.trash ||
      !pack.zones.some(z => z.name === zone && z.visibility === "public")) return;
  const card = view.players.find(p => p.seat === seat)?.zones.find(z => z.name === zone)
    ?.cards?.find(c => c.handle === g.handle);
  if (!card) return;
  const name = pack.cards.find(c => c.id === card.id)?.name ?? card.id;
  return name + (g.counterValue ? " · Counter +" + g.counterValue : " · To trash");
}

/** Space successive opponent plays without holding up the referee or player input.
 * Bound the backlog even if a single effect moves an entire pile. */
export function paceFlight(now: number, available: number, ms: number, delay: number, reading: boolean) {
  const start = Math.max(now + delay, Math.min(available, now + 2 * ms));
  return { delay: Math.round(start - now), available: start + ms * (reading ? 1.35 : 0.35) };
}

// Arrive, hold the face upright for half the flight, then settle into the pile.
export function readingProgress(t: number) {
  const fraction = Math.max(0, Math.min(1, t < .25 ? t * 4 : (1 - t) * 4));
  const lift = fraction * fraction * (3 - 2 * fraction);
  return { lift, travel: t < .5 ? lift / 2 : 1 - lift / 2 };
}
