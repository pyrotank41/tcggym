import { clockText } from "../lib/matchTimer.ts";
import { useLayoutEffect, useRef, useState } from "react";
import type { PackInfo, RoomAnnotation } from "@tcggym/engine-client";
import { infoOf } from "../lib/cards.ts";
import { logMentions } from "../lib/logCards.ts";
import { Sheet } from "./Sheet.tsx";
import { logReveal, type MatchEntry } from "../lib/matchLog.ts";
import { CardReader, usePreviewSetter } from "./Preview.tsx";
import { ChatInput, ChatLine, chatLines, useChatApp } from "./RoomChat.tsx";
import { useGame, useServices, useSettings } from "../app/context.tsx";
import "./rewind-log.css";

/**
 * The shared board keeps the log and chat open alongside the card preview. Other layouts
 * can fold it down to one line and remember that setting across games.
 */
interface LogNavigation {
  points: ReadonlySet<number>;
  target?: number;
  select(step: number): void;
}

export function LogPanel({ log: moves, viewer, pack, collapsible = false, resizable = false, messages, roomId, chatSeat = viewer, over, navigation }: {
  log: MatchEntry[]; pack?: PackInfo; viewer: number; collapsible?: boolean; resizable?: boolean;
  messages?: RoomAnnotation[]; roomId?: number; chatSeat?: number; over?: boolean; navigation?: LogNavigation;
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
  const preview = usePreviewSetter();
  const [reading, setReading] = useState<{ index: number; seat: number; text: string; revision?: number; id: string; versions?: string[] | undefined; viewer: number; pack: PackInfo }>();
  function read(entry: MatchEntry, index: number, id: string, versions?: string[]) {
    if (pack) setReading({ index, seat: entry.seat, text: entry.text, revision: entry.revision, id, versions, viewer, pack });
  }
  function showCard(id: string, element: HTMLElement) {
    if (pack) preview({ id, info: infoOf(pack, id) }, element);
  }
  function sentence(entry: MatchEntry, index: number, jump?: LogNavigation | false, caption?: string) {
    const parts = pack && !caption ? logMentions(pack, entry.text) : [caption ?? entry.text];
    const linked = parts.some(part => typeof part !== "string");
    const label = parts.map((part, i) => {
      if (typeof part === "string") return part;
      const id = part.cards[0]!.id;
      const versions = part.cards.length > 1 ? part.cards.map(c => c.id) : undefined;
      return <button type="button" key={i} className="rewind-log-card" aria-haspopup="dialog"
        aria-label={versions ? `View versions of ${part.text}` : `Read ${part.text} (${id})`}
        onMouseEnter={e => !versions && showCard(id, e.currentTarget)} onMouseLeave={() => preview(null)}
        onFocus={e => !versions && showCard(id, e.currentTarget)} onBlur={() => preview(null)}
        onClick={() => read(entry, index, id, versions)}>{part.text}</button>;
    });
    if (!jump || entry.revision === undefined) return label;
    const step = entry.revision;
    return <>{linked && label}<button type="button" className="rewind-log-jump"
      aria-current={step === jump.target || undefined} title="Preview position"
      aria-label={`Preview position: ${entry.text}`} onClick={() => jump.select(step)}>{linked ? " ↶" : label}</button></>;
  }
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
  const readEntry = reading && log[reading.index];
  const card = reading && reading.pack === pack && reading.viewer === viewer && readEntry &&
    readEntry.seat === reading.seat && readEntry.text === reading.text && readEntry.revision === reading.revision
    ? reading.id : undefined;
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
          {log.map((l, i) => {
            const reveal = !l.annotation && pack ? logReveal(pack, l) : undefined;
            const step = l.revision;
            const jump = step !== undefined && !l.annotation && navigation?.points.has(step) && navigation;
            return (
              <li key={l.annotation ? `chat-${l.seat}-${l.annotation.message.id}` : `${viewer}-${step ?? ""}-${i}-${l.text}`}
                className={l.annotation || l.seat === viewer ? "text-ink" : "text-muted"}>
                {l.elapsed !== undefined && <time className="log-time" dateTime={"PT" + l.elapsed / 1000 + "S"}
                  title={clockText(l.elapsed) + " elapsed"}>{clockText(l.elapsed)}</time>}
                {l.annotation ? <ChatLine entry={l.annotation} app={app} seat={chatSeat} /> :
                  sentence(l, i, jump, reveal?.label)}
                {reveal && <div className="rewind-log-cards">
                  {reveal.cards.map(({ id, name }, index) => <button key={`${id}-${index}`} type="button" className="rewind-log-card"
                    aria-label={`Read ${name}${name === id ? "" : ` (${id})`}`}
                    onMouseEnter={e => showCard(id, e.currentTarget)} onMouseLeave={() => preview(null)}
                    onFocus={e => showCard(id, e.currentTarget)} onBlur={() => preview(null)}
                    onClick={() => read(l, i, id)}>{name}{name !== id && <small> ({id})</small>}</button>)}
                </div>}
              </li>
            );
          })}
        </ol>
      ) : (
        <p className="truncate px-2 py-1 text-xs text-muted" aria-live="polite" data-newest="">
          {last?.annotation ? <ChatLine entry={last.annotation} app={app} seat={chatSeat} /> : last ? sentence(last, log.length - 1) : "Nothing has happened yet."}
        </p>
      )}
      {expanded && canSend && <ChatInput key={roomId} roomId={roomId} seat={chatSeat} messages={messages} />}
      {card && pack && reading?.versions ? <Sheet title={infoOf(pack, card)?.name ?? card} onClose={() => setReading(undefined)}>
        <p>This log only recorded the name. Choose a version to inspect.</p>
        {reading.versions.map(id => <button type="button" className="rewind-log-card block p-2" key={id}
          onClick={() => setReading({ ...reading, id, versions: undefined })}>{id}</button>)}
      </Sheet> : card && pack && <CardReader pack={pack} reading={{ id: card, info: infoOf(pack, card) }} onClose={() => setReading(undefined)} />}
    </section>
  );
}
