import { logCardName } from "./logCards.ts";
import type { GameSnapshot, LogEntry, MoveEnd, PackInfo, View } from "@tcggym/engine-client";
import { cardName, zoneOf } from "./choices.ts";

export type MatchEntry = LogEntry & { elapsed?: number; revealed?: { id: string; name: string } };


/** Read only explicit reveal captions already delivered to this seat. The
 * catalog supplies names and artwork, never additional card identities. */
export function logReveal(pack: PackInfo, entry: MatchEntry) {
  const caption = /^((?:You|Opponent|Player [1-9][0-9]*) revealed) (.+)\.$/.exec(entry.text);
  if (!caption) return undefined;
  const [, label, body] = caption;
  if (entry.revealed) return { label, cards: [entry.revealed] };

  const cards: NonNullable<MatchEntry["revealed"]>[] = [];
  const parts = body!.split(", ");
  let candidate = "";
  for (const part of parts) {
    candidate = candidate ? `${candidate}, ${part}` : part;
    const named = / \(([^()]+)\)$/.exec(candidate);
    const id = named?.[1] ?? candidate;
    const info = pack.cards.find(card => card.id === id);
    if (!info || (named && candidate !== `${info.name} (${id})`)) continue;
    cards.push({ id, name: info.name });
    candidate = "";
  }
  if (candidate || !cards.length) return undefined;
  return { label, cards };
}

const question = "Opponent answers a question.";
const choice = "Opponent makes a choice.";

// In particular, dealing Life after the second answer is not a redraw.
function openingHand(pack: PackInfo, previous: GameSnapshot, next: GameSnapshot, seat: number) {
  const step = previous.observation.pending.at(-1);
  const after = next.observation;
  if (step?.kind !== "setup" || previous.observation.view.decision_maker !== seat) return;
  const first = step.pos === 0 && after.view.prompt?.purpose === "mulligan";
  const last = step.pos === 1 && !after.pending.some(p => p.kind === "setup");
  if (!first && !last) return;
  const changed = next.moves?.some(m => m.from.seat === seat && m.to.seat === seat &&
    (m.from.zone === pack.roles.hand || m.to.zone === pack.roles.hand));
  return changed ? "Opponent takes a mulligan." : "Opponent keeps their opening hand.";
}

function visibleName(pack: PackInfo, view: View, end: MoveEnd, handle: number) {
  const zone = zoneOf(view, end.seat, end.zone);
  const card = zone?.cards?.find(c => c.handle === handle) ?? zone?.face_up?.find(f => f.card.handle === handle)?.card;
  return card && logCardName(pack, card.id);
}

// Report what changed on the table, independently of who was asked the
// question. An opponent's effect can move one of the viewer's cards too.
function visibleResults(pack: PackInfo, previous: GameSnapshot, next: GameSnapshot, seat: number, revealed: boolean) {
  const before = previous.observation.view;
  const after = next.observation.view;
  const pending = previous.observation.pending.at(-1);
  const { hand, board, library, trash, primary_unit, support_zone } = pack.roles;
  const lines: string[] = [];
  const draws = new Map<number, number>();
  const effect = next.observation.pending.at(-1);
  // Only use a target remembered by the same visible effect. A handle
  // remembered by an older task must not be presented as this choice.
  const same = pending?.kind === "effect" && effect?.kind === "effect" && effect.player === seat &&
    effect.source != null && effect.source === pending.source;
  const oldDetail = same && pending.detail as { chosen?: number; number?: number; effect?: number } | null;
  const detail = same && effect.detail as { chosen?: number; number?: number; effect?: number; chosen_hidden?: boolean } | null;
  const visible = oldDetail && detail && oldDetail.effect === detail.effect && !detail.chosen_hidden;
  if (visible && detail.number != null && detail.number !== oldDetail.number)
    lines.push(`Opponent chooses ${detail.number}.`);
  for (const { from, to, handle, face_from, face_to } of next.moves ?? []) {
    const name = handle == null ? undefined :
      (face_to ? visibleName(pack, after, to, handle) : undefined) ??
      (face_from ? visibleName(pack, before, from, handle) : undefined);
    const own = to.seat === after.viewer;
    if (revealed && !own && from.zone === library && to.zone === hand) continue;
    if (from.zone === "damage-check" || from.zone === pack.damage_zone) {
      if (to.zone === hand) lines.push(own ? `You add ${name ?? "a Life card"} to your hand.` :
        `Opponent adds ${name ?? "a Life card"} to their hand.`);
      else if (pending?.kind === "taken" && from.seat === seat && name && (to.zone === "resolving" || to.zone === trash || to.zone === board))
        lines.push(`Opponent uses the Trigger of ${name}.`);
      else if (to.zone === trash && name) lines.push(`${name} goes from Life to the trash.`);
    } else if (from.zone === library && to.zone === hand && !name) {
      draws.set(to.seat, (draws.get(to.seat) ?? 0) + 1);
    } else if (name && from.host == null && to.host == null) {
      if (to.zone === trash && from.zone === hand) lines.push(own ? `You discard ${name}.` : `Opponent discards ${name}.`);
      else if (to.zone === trash) lines.push(`${name} goes to the trash.`);
      else if (to.zone === hand) lines.push(`${name} goes to ${own ? "your" : "the opponent’s"} hand.`);
      else if (to.zone === library) lines.push(`${name} returns to ${own ? "your" : "the opponent’s"} deck.`);
      else if (to.zone === board || to.zone === support_zone) lines.push(`${name} enters play.`);
      else if (to.zone === pack.damage_zone) lines.push(`${name} goes to ${own ? "your" : "the opponent’s"} Life.`);
    }
  }
  for (const [player, count] of draws) {
    const what = count === 1 ? "a card" : `${count} cards`;
    lines.push(player === after.viewer ? `You add ${what} from your deck to your hand.` :
      `Opponent adds ${what} from their deck to their hand.`);
  }
  for (const player of after.players) {
    for (const zone of player.zones) {
      if (![board, primary_unit, support_zone].includes(zone.name)) continue;
      const prior = zoneOf(before, player.seat, zone.name)?.cards;
      for (const card of zone.cards ?? []) {
        const old = prior?.find(c => c.handle === card.handle);
        if (old && old.rested !== card.rested)
          lines.push(`${logCardName(pack, card.id)} ${card.rested ? "is rested" : "becomes active"}.`);
        else if (old && visible && detail.chosen === card.handle && detail.chosen !== oldDetail.chosen)
          lines.push(`Opponent chooses ${logCardName(pack, card.id)}.`);
      }
    }
  }
  return lines;
}

/** The referee sends the viewer's public turn record.
 * A reveal can start and end in the same update. Never reconstruct the pick
 * from a hidden hand, the search options, or a post-game deck list. */
export function matchEntries(pack: PackInfo | null, previous: GameSnapshot | null, next: GameSnapshot): MatchEntry[] {
  const view = next.observation.view;
  const before = previous?.observation.view;
  if (pack?.game !== "onepiece" || !before || previous?.game_id !== next.game_id ||
      before.viewer !== view.viewer || view.players.length !== 2) return next.log;

  const opponent = view.players.find(p => p.seat !== view.viewer);
  const prior = before.players.find(p => p.seat === opponent?.seat);
  if (!opponent || !prior) return next.log;

  // Other kinds of turn records can disappear. Count only public reveals,
  // retaining repeated copies even if both have the same printed number.
  const seen = before.turn === view.turn ? prior.turn_log?.filter(m => m.kind === "revealed").length ?? 0 : 0;
  const ids = (opponent.turn_log ?? []).filter(m => m.kind === "revealed").slice(seen).map(m => m.card);
  // Some packs only show a face-up card while the effect is resolving.
  const hand = opponent.zones.find(z => z.name === pack.roles.hand);
  const pending = [...ids];
  for (const move of next.moves ?? []) {
    if (move.from.seat !== opponent.seat || move.to.seat !== opponent.seat ||
        move.from.zone !== pack.roles.library || move.to.zone !== pack.roles.hand ||
        !move.face_to || move.handle == null) continue;
    const card = hand?.face_up?.find(f => f.card.handle === move.handle)?.card;
    if (!card) continue;
    const duplicate = pending.indexOf(card.id);
    if (duplicate >= 0) pending.splice(duplicate, 1);
    else ids.push(card.id);
  }
  const cards = ids.map(id => ({ id, name: cardName(pack, id) }));
  const captions = cards.map(({ id, name }) => name === id ? id : `${name} (${id})`);
  const reveals = cards.map(({ id, name }, i) => {
    return { seat: opponent.seat, text: `Opponent revealed ${captions[i]}.`, revealed: { name, id } };
  });

  const own = view.players.find(p => p.seat === view.viewer);
  const ownPrior = before.players.find(p => p.seat === view.viewer);
  const ownSeen = before.turn === view.turn ? ownPrior?.turn_log?.filter(m => m.kind === "revealed").length ?? 0 : 0;
  const ownReveals = own?.turn_log?.filter(m => m.kind === "revealed").slice(ownSeen).map(({ card: id }) => {
    const name = cardName(pack, id);
    return { seat: view.viewer, text: `You revealed ${name === id ? id : `${name} (${id})`}.`, revealed: { id, name } };
  }) ?? [];

  // Native snapshots and replays can already have precise wording. Preserve
  // that wording and add the card reader only once per public reveal.
  const lines: MatchEntry[] = [];
  for (const entry of next.log) {
    if (entry.seat !== opponent.seat) { lines.push(entry); continue; }
    if (reveals.length && entry.text === `Opponent revealed ${captions.join(", ")}.`) continue;
    if (entry.text !== choice && entry.text !== question) { lines.push(entry); continue; }
    const opening = entry.text === question && openingHand(pack, previous, next, opponent.seat);
    if (opening) { lines.push({ seat: entry.seat, text: opening }); continue; }
    const results = visibleResults(pack, previous, next, opponent.seat, reveals.length > 0);
    for (const text of results) lines.push({ seat: entry.seat, text });
  }
  return [...lines, ...reveals, ...ownReveals];
}
