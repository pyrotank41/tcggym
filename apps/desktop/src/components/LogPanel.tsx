import { clockText } from "../lib/matchTimer.ts";
import { useLayoutEffect, useRef, useState } from "react";
import type { PackInfo } from "@tcggym/engine-client";
import { infoOf } from "../lib/cards.ts";
import type { MatchEntry } from "../lib/matchLog.ts";
import { CardReader } from "./Preview.tsx";
import { useServices, useSettings } from "../app/context.tsx";

/**
 * The shared board swaps this list with the card preview. Other layouts
 * can fold it down to one line and remember that setting across games.
 */
export function LogPanel({ log, viewer, pack, collapsible = false }: { log: MatchEntry[]; pack?: PackInfo; viewer: number; collapsible?: boolean }) {
  const { settings } = useServices();
  const expandedSetting = useSettings((s) => s.logExpanded);
  const expanded = !collapsible || expandedSetting;
  const [reading, setReading] = useState<MatchEntry | null>(null);
  const list = useRef<HTMLOListElement>(null);
  const follow = useRef(true);
  useLayoutEffect(() => {
    if (!expanded || !log.length) follow.current = true;
    if (list.current && follow.current) list.current.scrollTop = list.current.scrollHeight;
  }, [log.length, expanded, viewer]);
  const card = reading && log.includes(reading) ? reading.revealed : null;
  const last = log[log.length - 1];
  return (
    <section aria-label="Event log" className={`log-box ${expanded ? "log-open" : "log-closed"}`}>
      <h2 className="flex items-center justify-between border-b border-line px-2 py-1 text-[10px] font-semibold uppercase tracking-wide text-muted">
        <span>{collapsible ? "Log" : pack?.game === "onepiece" ? "Match log" : "Recent events"}</span>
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
          follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 12;
        }} className="min-h-0 flex-1 overflow-y-auto px-2 py-1 text-xs leading-snug" aria-live="polite">
          {log.length === 0 && <li className="text-muted">Nothing has happened yet.</li>}
          {log.map((l, i) => (
            <li key={i} className={l.seat === viewer ? "text-ink" : "text-muted"}>
              {l.elapsed !== undefined && <time className="log-time" dateTime={"PT" + l.elapsed / 1000 + "S"}
                title={clockText(l.elapsed) + " elapsed"}>{clockText(l.elapsed)}</time>}
              {l.revealed && pack ? (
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
          {last ? last.text : "Nothing has happened yet."}
        </p>
      )}
      {card && pack && <CardReader pack={pack} reading={{ id: card.id, info: infoOf(pack, card.id) }} onClose={() => setReading(null)} />}
    </section>
  );
}
