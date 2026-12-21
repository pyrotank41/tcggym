import type { AttackTarget, CardView, GameSnapshot, Handle, MoveEnd, MoveView, PackInfo, View } from "@tcggym/engine-client";
import { infoOf } from "./cards.ts";

type VisibleCard = { card: CardView; end: MoveEnd };

function visibleCards(view: View) {
  const visible = new Map<Handle, VisibleCard>();
  function add(card: CardView, end: MoveEnd) {
    visible.set(card.handle, { card, end });
    for (const attachment of card.attached ?? []) add(attachment, { ...end, host: card.handle });
  }
  for (const { seat, zones } of view.players) {
    for (const zone of zones) {
      const end = { seat, zone: zone.name };
      for (const card of zone.cards ?? []) add(card, end);
      for (const { card } of zone.face_up ?? []) add(card, end);
    }
  }
  return visible;
}

function samePlace(a: MoveEnd, b: MoveEnd) {
  return a.seat === b.seat && a.zone === b.zone && a.host === b.host;
}

function sameTarget(a: AttackTarget, b: AttackTarget) {
  return a.kind === "unit" ? b.kind === "unit" && a.card === b.card : b.kind === "player" && a.seat === b.seat;
}

/** One Piece adds the counter to the public defender's battle-only power modifiers. */
function counterValue(previous: GameSnapshot, next: GameSnapshot, before: Map<Handle, VisibleCard>, after: Map<Handle, VisibleCard>) {
  const old = [...previous.observation.pending].reverse().find(p => p.kind === "battle");
  const battle = [...next.observation.pending].reverse().find(p => p.kind === "battle");
  if (!old || !battle || old.player !== battle.player || old.source !== battle.source ||
      old.action !== battle.action || !sameTarget(old.target, battle.target)) return undefined;
  const bonus = (battle.bonus ?? 0) - (old.bonus ?? 0);
  if (bonus > 0) return bonus;
  if (battle.target.kind !== "unit") return undefined;
  const target = battle.target.card;
  const oldMods = before.get(target)?.card.mods.filter(m => m.until_battle && m.stat === "power");
  const mods = after.get(target)?.card.mods.filter(m => m.until_battle && m.stat === "power");
  if (oldMods && mods && mods.length === oldMods.length + 1 && oldMods.every((m, i) => m.amount === mods[i]?.amount)) {
    const amount = mods.at(-1)?.amount;
    if (amount !== undefined && amount > 0) return amount;
  }
  return undefined;
}

/** Infer only a transfer proven by shared visible handles or by a named referee action and its visible arrival. */
export function onlineMoves(pack: PackInfo, previous: GameSnapshot | null, next: GameSnapshot): MoveView[] | undefined {
  if (!previous?.online || !next.online || previous.game_id !== next.game_id || previous.pack_id !== next.pack_id ||
      previous.status === "over" || previous.human_seat !== next.human_seat ||
      next.online.revision <= previous.online.revision ||
      (previous.online.session_id && next.online.session_id && previous.online.session_id !== next.online.session_id)) return undefined;
  const prior = previous.observation.view;
  const view = next.observation.view;
  if (prior.viewer !== view.viewer || prior.turn > view.turn) return undefined;
  const fromRevision = previous.online.revision;
  const toRevision = next.online.revision;
  const adjacent = toRevision === fromRevision + 1;
  const lines = next.log.filter(line => line.revision !== undefined && line.revision > fromRevision && line.revision <= toRevision);
  if (lines.some(line => line.text.startsWith("Rewind accepted."))) return undefined;

  const before = visibleCards(prior);
  const after = visibleCards(view);
  // A restored board retires all seat-scoped handles. One Piece's public leaders
  // remain visible across forward choices, even if the room's log is delayed.
  if (![...before.values()].some(old => after.get(old.card.handle)?.card.id === old.card.id)) return undefined;
  const moves: MoveView[] = [];
  const arrivals: VisibleCard[] = [];
  for (const [handle, current] of after) {
    const old = before.get(handle);
    if (old && (old.card.id !== current.card.id || samePlace(old.end, current.end))) continue;
    arrivals.push(current);
    if (old && adjacent) moves.push({ handle, from: old.end, to: current.end, face_from: true, face_to: true });
  }

  const { hand, trash } = pack.roles;
  const publicZones = new Set(pack.zones.filter(zone => zone.visibility === "public").map(zone => zone.name));
  for (const line of lines) {
    if (line.seat === view.viewer) continue;
    const priorHand = prior.players.find(p => p.seat === line.seat)?.zones.find(z => z.name === hand);
    if (!priorHand?.count) continue;
    const matches = arrivals.filter(({ card, end }) => {
      if (end.seat !== line.seat || end.host != null || !publicZones.has(end.zone)) return false;
      const old = before.get(card.handle);
      if (old && (old.end.seat !== line.seat || old.end.zone !== hand || old.end.host != null)) return false;
      const info = infoOf(pack, card.id);
      const name = info?.name ?? card.id;
      if (end.zone === trash && isDiscard(line.text, name)) {
        // Missing updates can still show a single named discard. Multiple
        // copies of the name leave the visible arrival's path ambiguous.
        return adjacent || lines.filter(other => other.seat === line.seat && isDiscard(other.text, name)).length === 1;
      }
      return adjacent && line.text === `Opponent plays ${name}.` &&
        (end.zone === trash || end.zone === pack.kinds.find(k => k.name === info?.kind)?.play_to);
    });
    if (matches.length !== 1) continue;
    const { card, end } = matches[0]!;
    let move = moves.find(m => m.handle === card.handle);
    const old = before.get(card.handle);
    if (!move && (old || priorHand.cards === null)) {
      move = { handle: card.handle, from: { seat: line.seat, zone: hand }, to: end, face_from: !!old, face_to: true };
      moves.push(move);
    }
    const info = infoOf(pack, card.id);
    if (adjacent && move && info?.kind === "character" && end.zone === trash && isCounter(line.text, info.name)) {
      const value = counterValue(previous, next, before, after);
      if (value !== undefined) move.counterValue = value;
    }
  }
  return moves.length ? moves : undefined;
}

function isDiscard(line: string, name: string) {
  return line === `Opponent discards ${name}.` || isCounter(line, name);
}

function isCounter(line: string, name: string) {
  const prefix = `Opponent discards ${name} as a counter`;
  return line === `${prefix}.` || (line.startsWith(`${prefix} to boost `) && line.endsWith("."));
}

/** Local games already supply movement paths. Add the same confirmed counter
 * amount without changing the engine's paths or the recorded position. */
export function localCounter(pack: PackInfo, previous: GameSnapshot | null, next: GameSnapshot): GameSnapshot {
  if (!previous || previous.game_id !== next.game_id || !next.moves?.length ||
      !next.log.some(line => line.text.includes(" as a counter"))) return next;
  const after = visibleCards(next.observation.view);
  const candidates = next.moves.filter(m => {
    if (m.from.zone !== pack.roles.hand || m.to.zone !== pack.roles.trash || !m.face_to ||
        m.handle == null || m.to.seat === next.human_seat) return false;
    const card = after.get(m.handle)?.card;
    const info = card && infoOf(pack, card.id);
    return info?.kind === "character" && next.log.some(line => line.seat === m.to.seat && isCounter(line.text, info.name));
  });
  if (candidates.length !== 1) return next;
  const amount = counterValue(previous, next, visibleCards(previous.observation.view), after);
  return amount ? { ...next, moves: next.moves.map(m => m === candidates[0] ? { ...m, counterValue: amount } : m) } : next;
}
