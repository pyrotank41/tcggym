import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { RoomAnnotation } from "@tcggym/engine-client";
import { useServices, useSettings } from "../app/context.tsx";
import { loadApps, showsFor, type AppListing } from "../lib/apps.ts";
import { listedProgramPage } from "../lib/links.ts";
import type { MatchEntry } from "../lib/matchLog.ts";
import { Sheet } from "./Sheet.tsx";
import { Button } from "./Ui.tsx";

type Line = MatchEntry & { annotation?: RoomAnnotation };

// The room log is cumulative. Anchor to the public lines already seen when
// the message arrived, even after a reconnect, repeated poll or replay seek.
export function chatLines(log: MatchEntry[], messages: RoomAnnotation[] = [], seat: number, hideOthers: boolean): Line[] {
  if (!messages.length) return log;
  const result: Line[] = [];
  let cursor = 0;
  for (const m of messages) {
    if ((m.seat !== 0 && m.seat !== 1) || (hideOthers && m.seat !== seat) ||
        !Number.isInteger(m.after) || m.after < cursor || m.after > log.length ||
        typeof m.message?.text !== "string" || !m.message.text.trim() || [...m.message.text].length > 200) continue;
    while (cursor < m.after) result.push(log[cursor++]!);
    result.push({ seat: m.seat, text: m.message.text, annotation: m });
  }
  return result.concat(log.slice(cursor));
}

export function useChatApp(id?: string, game?: string) {
  const { platform } = useServices();
  const [app, setApp] = useState<AppListing>();
  useEffect(() => {
    if (!id || !game) return;
    let active = true;
    void loadApps(platform.appsDirectory).then(({ apps }) => {
      if (active) setApp(apps.find(a => a.program === id && showsFor(a, game)));
    });
    return () => { active = false; };
  }, [id, game, platform]);
  return app?.program === id ? app : undefined;
}

export function ChatLine({ entry, app, seat }: { entry: RoomAnnotation; app?: AppListing; seat: number }) {
  const { platform } = useServices();
  const [failed, setFailed] = useState(false);
  const id = entry.program_id;
  const listing = id && app?.program === id ? app : undefined;
  const alias = entry.message.name;
  const name = id ? "From " + (listing?.name ?? id) : entry.seat === seat ? "You" :
    alias && /^[a-zA-Z0-9_-]{1,24}$/.test(alias) ? alias : "Player " + (entry.seat + 1);
  const action = entry.message.action;
  return <>
    <span className="font-medium text-accent">{name}</span> · <bdi>{entry.message.text}</bdi>
    {id && listing && action && platform.openProgramLink && listedProgramPage(action.url, listing.link_domains) &&
      <> <button type="button" className="text-left text-xs text-accent underline underline-offset-2"
        onClick={() => void platform.openProgramLink!(id, action.url).catch(() => setFailed(true))}>{action.label}</button></>}
    {failed && <span role="status"> Couldn’t open this link.</span>}
  </>;
}

// Match the room's two credits per seat, with one restored every five seconds.
const REFILL_MS = 5_000;
function roomLimit(messages: RoomAnnotation[] = [], seat: number) {
  let refill = 0, count = 0;
  for (const m of messages) {
    if (m.seat !== seat) continue;
    refill = Math.max(refill, m.timestamp_ms) + REFILL_MS;
    count++;
  }
  return { count, refill };
}

export function ChatInput({ roomId, seat, messages, sendBetween }: {
  sendBetween?(messageId: number, text: string): Promise<void>;
  roomId: number; seat: number; messages: RoomAnnotation[] | undefined;
}) {
  const { client, game, settings } = useServices();
  const chatName = useSettings(s => s.chatName);
  const [draft, setDraft] = useState("");
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const pending = useRef<{ id: number; text: string } | null>(null);
  // A successful send can arrive before the next room poll.
  const [local, setLocal] = useState({ count: 0, refill: 0 });
  const remote = roomLimit(messages, seat);
  const count = Math.max(local.count, remote.count);
  const refill = Math.max(local.refill, remote.refill);
  const [now, setNow] = useState(Date.now);
  const availableAt = refill - REFILL_MS;
  useEffect(() => {
    if (availableAt <= now) return;
    const timer = setTimeout(() => setNow(Date.now()), availableAt - Date.now());
    return () => clearTimeout(timer);
  }, [availableAt, now]);

  const text = draft.trim();
  const disabled = !text || busy || count >= 256 || availableAt > now;
  async function send() {
    if (disabled || (!client.sendRoomMessage && !sendBetween)) return;
    if ([...text].length > 200) { setError("Use 200 characters or fewer."); return; }
    if (!sendBetween && !settings.getState().chatAcknowledged) { setConfirming(true); return; }
    // A lost response must not duplicate a message when Enter is pressed again.
    if (pending.current?.text !== text) pending.current = { id: crypto.getRandomValues(new Uint32Array(1))[0]!, text };
    setBusy(true);
    setError("");
    try {
      if (sendBetween) await sendBetween(pending.current.id, text);
      else await client.sendRoomMessage!(roomId, pending.current.id, text, chatName || undefined);
      setLocal({ count: count + 1, refill: Math.max(refill, Date.now()) + REFILL_MS });
      pending.current = null;
      setDraft("");
      if (!sendBetween && game.getState().snapshot?.game_id === roomId) void game.getState().pollRoom();
    } catch (e) {
      if (e instanceof Error && e.message.startsWith("Too many requests")) {
        setLocal({ count, refill: Date.now() + 2 * REFILL_MS });
      }
      setError("Couldn’t confirm delivery. Wait a moment and try again.");
    } finally { setBusy(false); }
  }
  const cancel = () => setConfirming(false);
  return <>
    <form className="shrink-0 border-t border-line px-2 py-1 text-xs" onSubmit={e => { e.preventDefault(); void send(); }}>
      <div className="flex items-center gap-1">
        <input className="min-w-0 flex-1 rounded bg-transparent py-1 placeholder:text-muted" aria-label="Message"
          name="message" placeholder="Message" autoComplete="off" value={draft} readOnly={busy || confirming}
          onChange={e => { setDraft(e.target.value); setError(""); }} />
        <button type="submit" disabled={disabled} className="rounded px-1.5 py-1 font-medium text-muted enabled:hover:bg-surface2 disabled:opacity-50">Send</button>
      </div>
      {error && <p className="text-muted" role="status">{error}</p>}
    </form>
    {confirming && createPortal(<Sheet title="Chat is saved" onClose={cancel}
      actions={<>
        <Button onClick={cancel}>Not now</Button>
        <Button kind="primary" disabled={disabled} onClick={() => {
          settings.getState().set({ chatAcknowledged: true });
          setConfirming(false);
          void send();
        }}>Send</Button>
      </>}>
      <p>Messages are saved with the game and appear in replays. Other players and apps in the room can read them.</p>
    </Sheet>, document.body)}
  </>;
}
