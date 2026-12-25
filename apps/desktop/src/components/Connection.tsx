import { roomFailure } from "../lib/roomUpdates.ts";
import { Button, ErrorNote } from "./Ui.tsx";

/** A seat that can no longer be reached. The only thing left to do is go back. */
export function SeatEnded({ reason, onBack }: { reason: string; onBack: () => void }) {
  return <section className="seat-ended" aria-label="Session over">
    <h2 role="status">{reason}</h2>
    <p>Your completed games are in Stats.</p>
    <Button kind="primary" onClick={onBack}>Back to Play</Button>
  </section>;
}

export const retrying = (message: string | null) => message === "Reconnecting…" ||
  (roomFailure(message) === "retry" && !message!.includes("confirmed."));

/** The seat retries a lost connection by itself. Anything else needs the player. */
export function SeatProblem({ message, retry, busy, onClose }: {
  message: string | null; retry: () => void; busy?: boolean; onClose?: () => void;
}) {
  if (!message) return null;
  if (retrying(message)) return <div role="status" className="flex items-start gap-3 rounded-lg border border-line bg-surface px-3 py-2 text-sm">
    <span className="flex-1">Connection lost. Reconnecting…</span>
    <button type="button" className="text-muted underline" disabled={busy} onClick={retry}>Try now</button>
  </div>;
  return <>
    <ErrorNote message={message} {...(onClose && { onClose })} />
    <Button disabled={busy} onClick={retry}>Reconnect to match</Button>
  </>;
}
