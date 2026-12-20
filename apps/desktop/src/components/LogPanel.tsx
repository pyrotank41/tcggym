import { clockText } from "../lib/matchTimer.ts";
import { useLayoutEffect, useRef, useState } from "react";
import type { PackInfo, RoomAnnotation } from "@tcggym/engine-client";
import { infoOf } from "../lib/cards.ts";
import type { MatchEntry } from "../lib/matchLog.ts";
import { CardReader } from "./Preview.tsx";
import { ChatInput, ChatLine, chatLines, useChatApp } from "./RoomChat.tsx";
import { useGame, useServices, useSettings } from "../app/context.tsx";

/**
 * The shared board keeps the log and chat open alongside the card preview. Other layouts
 * can fold it down to one line and remember that setting across games.
 */
export function LogPanel({ log: moves, viewer, pack, collapsible = false, resizable = false, messages, roomId, chatSeat = viewer, over }: {
  log: MatchEntry[]; pack?: PackInfo; viewer: number; collapsible?: boolean; resizable?: boolean;
  messages?: RoomAnnotation[]; roomId?: number; chatSeat?: number; over?: boolean;
}) {
  const { settings, client, game } = useServices();
  const chat = useSettings(s => s.chat);
  const muted = useGame(s => roomId !== undefined && s.mutedRoom === roomId);
  const log = chatLines(moves, messages, chatSeat, !chat || muted);
  const app = useChatApp(log.find(l => l.annotation?.program_id)?.annotation?.program_id, pack?.game);
  const canSend = chat && !over && roomId !== undefined && !!client.sendRoomMessage;
  const expandedSetting = useSettings((s) => s.logExpanded);
  const layout = useSettings(s => s.logLayout);
  const height = useSettings(s => s.logLayout === "split" ? s.splitLogExpanded ? "full" : "half" :
    s.logLayout === "adjustable" ? s.logHeight : "full");
  function resize(next: typeof height) {
    settings.getState().set(layout === "split" ? { splitLogExpanded: next === "full" } : { logHeight: next });
  }
  const expanded = !collapsible || expandedSetting;
  const [reading, setReading] = useState<MatchEntry | null>(null);
  const list = useRef<HTMLOListElement>(null);
  const follow = useRef(true);
  const measured = useRef<{ width: number; height: number } | null>(null);
  useLayoutEffect(() => {
    if (!expanded || !log.length) follow.current = true;
    if (list.current && follow.current) list.current.scrollTop = list.current.scrollHeight;
  }, [log.length, expanded, height, viewer, app, canSend]);
  useLayoutEffect(() => {
    const el = list.current;
    if (!el || !resizable || typeof ResizeObserver === "undefined") return;
    // Reflow can move the newest entry when the window narrows. Leave readers
    // who deliberately scrolled up at their place in the history.
    const resize = new ResizeObserver(() => {
      measured.current = { width: el.clientWidth, height: el.clientHeight };
      if (follow.current) el.scrollTop = el.scrollHeight;
    });
    resize.observe(el);
    return () => { resize.disconnect(); measured.current = null; };
  }, [expanded, resizable]);
  const card = reading && log.includes(reading) ? reading.revealed : null;
  const last = log[log.length - 1];
  return (
    <section aria-label="Event log" className={`log-box ${expanded ? "log-open" : "log-closed"}`}>
      <h2 className="flex items-center justify-between border-b border-line px-2 py-1 text-[10px] font-semibold uppercase tracking-wide text-muted">
        <span>{collapsible ? "Log" : resizable ? <><span className="log-prefix">Match </span>log</> : "Recent events"}</span>
        {canSend && <button type="button" aria-pressed={muted} className="rounded px-1.5 text-xs font-medium normal-case hover:bg-surface2"
          onClick={() => game.setState({ mutedRoom: muted ? undefined : roomId })}>{muted ? "Unmute" : "Mute"}</button>}
        {resizable && layout !== "full" && <select className="log-resize rounded hover:bg-surface2" title="Match log height"
          aria-label="Match log height" value={height}
          onChange={e => resize(e.target.value as typeof height)}
          onKeyDown={e => {
            // On macOS the first arrow can open the picker without changing the height.
            if (e.altKey || e.metaKey || e.ctrlKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
            e.preventDefault();
            const { options, selectedIndex } = e.currentTarget;
            const next = options[selectedIndex + (e.key === "ArrowUp" ? -1 : 1)];
            if (next) resize(next.value as typeof height);
          }}>
          <option value="full">Full</option>
          {layout === "adjustable" && <option value="three-quarters">¾</option>}
          <option value="half">½</option>
        </select>}
        {collapsible && (
          <button
            type="button"
            aria-expanded={expanded}
            aria-label={expanded ? "Collapse the log" : "Expand the log"}
            onClick={() => settings.getState().set({ logExpanded: !expanded })}
            className="rounded px-1.5 text-xs normal-case hover:bg-surface2"
          >
            {expanded ? "Hide" : "Show"}
          </button>
        )}
      </h2>
      {expanded ? (
        <ol ref={list} onScroll={({ currentTarget: el }) => {
          // A resize can fire scroll before the observer sees the new dimensions.
          const size = measured.current;
          if (size && (size.width !== el.clientWidth || size.height !== el.clientHeight)) return;
          follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 12;
        }} className="min-h-0 flex-1 overflow-y-auto px-2 py-1 text-xs leading-snug" aria-live="polite">
          {log.length === 0 && <li className="text-muted">Nothing has happened yet.</li>}
          {log.map((l, i) => (
            <li key={l.annotation ? `chat-${l.seat}-${l.annotation.message.id}` : i} className={l.annotation || l.seat === viewer ? "text-ink" : "text-muted"}>
              {l.elapsed !== undefined && <time className="log-time" dateTime={"PT" + l.elapsed / 1000 + "S"}
                title={clockText(l.elapsed) + " elapsed"}>{clockText(l.elapsed)}</time>}
              {l.annotation ? <ChatLine entry={l.annotation} app={app} seat={chatSeat} /> : l.revealed && pack ? (
                <button type="button" className="log-reveal" onClick={() => setReading(l)}
                  aria-label={`${l.text} Enlarge card`}>
                  <span>Opponent revealed
                    <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true">
                      <circle cx="6.5" cy="6.5" r="5" /><path d="m10.5 10.5 4 4M4.5 6.5h4m-2-2v4" />
                    </svg>
                  </span>
                  <strong>{l.revealed.name}</strong>
                  {l.revealed.id !== l.revealed.name && <small>{l.revealed.id}</small>}
                </button>
              ) : l.text}
            </li>
          ))}
        </ol>
      ) : (
        <p className="truncate px-2 py-1 text-xs text-muted" aria-live="polite" data-newest="">
          {last?.annotation ? <ChatLine entry={last.annotation} app={app} seat={chatSeat} /> : last ? last.text : "Nothing has happened yet."}
        </p>
      )}
      {expanded && canSend && <ChatInput key={roomId} roomId={roomId} seat={chatSeat} messages={messages} />}
      {card && pack && <CardReader pack={pack} reading={{ id: card.id, info: infoOf(pack, card.id) }} onClose={() => setReading(null)} />}
    </section>
  );
}
