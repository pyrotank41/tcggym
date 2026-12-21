import { useLayoutEffect, useRef, useState } from "react";
import type { Choice, GameSnapshot, Observation, PackInfo } from "@tcggym/engine-client";

/** During setup first_seat is the chooser. The chosen starter is view.active.
 * The other seat cannot see the chooser's prompt, so wait for the deal. */
function openingHand(observation: Observation, pack: PackInfo) {
  const { view, turns_taken: turnsTaken } = observation;
  if (pack.game !== "onepiece" || view.result || view.prompt?.purpose === "first-player" ||
      !turnsTaken?.length || turnsTaken.some(n => n !== 0) || view.players.length !== 2 ||
      !view.players.some(p => p.seat === view.active)) return null;
  const own = view.players.find(p => p.seat === view.viewer);
  return own?.zones.find(z => z.name === pack.roles.hand && z.count > 0);
}

export function TurnOrderNotice({ observation, pack }: { observation: Observation; pack: PackInfo }) {
  if (!openingHand(observation, pack)) return null;
  const { view } = observation;

  return <p className="turn-order-notice" role="status" aria-live="polite">
    <strong>{view.active === view.viewer ? "You go first" : "You go second"}</strong>
  </p>;
}

// Online opening hands are dealt together. Only the starter is asked initially.
// Key the local answer to the exact hand so an unrelated prompt can never use it.
export function mulliganKey(snapshot: GameSnapshot, pack: PackInfo) {
  if (!snapshot.online || snapshot.status === "over" || snapshot.online.take_back?.pending) return null;
  const { view } = snapshot.observation;
  const hand = openingHand(snapshot.observation, pack);
  if (!hand?.cards?.length || hand.cards.length !== hand.count || snapshot.human_seat !== view.viewer) return null;
  const early = snapshot.status === "waiting-for-opponent" && !view.prompt &&
    view.viewer !== view.active && view.decision_maker === view.active;
  const asked = snapshot.status === "your-move" && view.prompt?.purpose === "mulligan" &&
    view.decision_maker === view.viewer && [true, false].every(yes =>
      view.legal_choices.some(c => c.type === "answer" && c.yes === yes));
  if (!early && !asked) return null;
  return JSON.stringify([snapshot.game_id, view.viewer, view.active, hand.cards.map(c => [c.handle, c.id])]);
}

export function OpeningMulligan({ snapshot, disabled, choose }: {
  snapshot: GameSnapshot; disabled: boolean; choose: (choice: Choice) => void;
}) {
  const [queued, setQueued] = useState<boolean | null>(null);
  const sent = useRef(false);
  const asked = snapshot.status === "your-move" && snapshot.observation.view.prompt?.purpose === "mulligan";
  useLayoutEffect(() => {
    if (!asked || queued === null || disabled || sent.current) return;
    sent.current = true;
    setQueued(null);
    choose({ type: "answer", yes: queued });
  }, [asked, queued, disabled, choose]);

  function answer(yes: boolean) {
    if (asked) choose({ type: "answer", yes });
    else setQueued(yes);
  }
  return <section className="prompt-box" aria-label="Question">
    {queued !== null ? <div role="status">
      <h2>{queued ? "Mulligan selected" : "Keeping your hand"}</h2>
      <p>Waiting for your opponent…</p>
    </div> : <>
      <h2 className="text-sm font-semibold">Keep your opening hand?</h2>
      <p className="text-muted">A mulligan shuffles this hand back and deals a new one.</p>
      <div className="mt-1 flex flex-wrap items-end gap-3">
        <button type="button" className="rounded-md border border-line bg-surface2 font-semibold" disabled={disabled} onClick={() => answer(true)}>Mulligan</button>
        <button type="button" className="rounded-md border border-line bg-surface2 font-semibold" disabled={disabled} onClick={() => answer(false)}>Keep this hand</button>
      </div>
    </>}
  </section>;
}
