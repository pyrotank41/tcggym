import { useState, type ReactNode } from "react";
import type { RoomAdmission, RoomStatus, RoomTimer } from "@tcggym/engine-client";
import { useAccount } from "../../app/context.tsx";
import { BrandMark } from "../../components/BrandMark.tsx";
import { Button, ErrorNote } from "../../components/Ui.tsx";
import { copyText } from "../../lib/clipboard.ts";
import { initials } from "../../stores/account.ts";

export function clockName(timer: RoomTimer) {
  switch (timer.preset) {
    case "off": return "Clock off";
    case "store": return "Store (35 min)";
    case "championship": return "Championship (30 min)";
    case "custom": return `Custom (${timer.minutes} min)`;
  }
}

export function rewindCount(limit: number | null = 2) {
  return limit === null ? "Unlimited accepted rewinds per game" : limit + " accepted rewinds per game";
}

export function RewindLimit({ value, change, disabled }: { value: number | null; change(value: number | null): void; disabled?: boolean }) {
  return <label className="session-limit">Accepted rewinds per game
    <select className="hub-field" disabled={disabled} value={value ?? "unlimited"} onChange={e => change(e.target.value === "unlimited" ? null : Number(e.target.value))}>
      <option>2</option><option>5</option><option value="unlimited">Unlimited</option>
    </select>
    <span className="gym-sub">Shared by both players</span>
  </label>;
}

export function Invitation({ value, copy }: { value: string; copy: boolean }) {
  const [copied, setCopied] = useState<boolean | null>(null);
  return <div className="friend-invite">
    <strong aria-label={`Room code ${value}`}>{value.match(/.{1,4}/g)?.join(" ")}</strong>
    {copy && <Button onClick={async () => setCopied(await copyText(value))}>{copied ? "Copied" : "Copy"}</Button>}
    {copy && copied === false && <span role="status">Select the code to copy it.</span>}
  </div>;
}

function Unavailable({ children }: { children: string }) {
  const hint = "Available after your first game";
  return <span className="friend-unavailable" title={hint}>
    <button type="button" disabled title={hint} aria-description={hint}>{children}</button>
  </span>;
}

type Props = {
  room: RoomAdmission; status: RoomStatus | null; invitation: string; formatName: string; deckName: string;
  busy: boolean; automatic: boolean; canEditClock: boolean; error: string | null;
  mismatch: ReactNode; editor: ReactNode; details: ReactNode;
  stay(): void; edit(): void; cancel(): void; apply(): void; ready(): void; reconnect(): void; leave(): void;
};


export function FriendRoom({ room, status, invitation, formatName, deckName, busy, automatic, canEditClock,
  error, mismatch, editor, details, edit, cancel, apply, ready, reconnect, leave, stay }: Props) {
  const own = useAccount(s => s.status?.username);
  const paired = status?.joined.every(Boolean);
  const started = status?.started;
  // Never use the private sign-in profile for the opponent.
  const shared = status?.messages?.find(m => m.seat === 1 - room.seat && !m.program_id && m.message.name)?.message.name;
  const opponent = paired ? status?.names?.[1 - room.seat] || shared || "Friend" : "Waiting…";
  const confirmed = automatic || status?.ready[room.seat];
  const canReady = status && !started && !editor && !mismatch && !confirmed;
  const gameStatus = !status ? "Connecting…" : started ? "Starting match…" : editor ? "Not ready" :
    mismatch ? "Choose another deck" : !paired ? (confirmed ? "You’re ready" : "Not ready") :
    confirmed ? "Ready · Waiting for your opponent…" :
    status.ready[1 - room.seat] ? "Opponent ready · Confirm within 90 seconds" : "Review the match settings";
  return <section className="friend-room" aria-label="Online room">
    <header className="play-flow-head">
      <h2>Play a friend</h2>
      <nav className="gym-sub" aria-label="Steps"><span aria-current="step">{status?.session_id ? "In a session" : "In a room"}</span></nav>
      <button className="friend-leave" type="button" disabled={busy || (started && !error)} onClick={leave}>{status?.session_id ? "Leave session" : "Leave room"}</button>
    </header>
    <div className="gym-panel friend-summary">
      <div className="friend-header">
        {invitation && <Invitation key={invitation} value={invitation} copy={!paired && !!status?.invite} />}
        {status && <span className="friend-format">{formatName} · {clockName(status.clock.timer)}{status.rewind && " · Practice · " + rewindCount(status.rewind_limit)}
          {canEditClock && !editor && <button type="button" disabled={busy || !!error} onClick={edit}>Change clock</button>}
        </span>}
        <span className="friend-presence">{!status ? "" : status.session_id && (status.peer_away || error) ? "Reconnecting…" : paired ? status.session_id ? "Both here" : "Both in room" : "Waiting for your friend…"}</span>
      </div>
      <div className="friend-score">
        <div><span className="friend-avatar" aria-hidden="true">{own ? initials(own) : "Y"}</span>You</div>
        <strong>0 – 0</strong>
        <div className={!paired ? "friend-vacant" : ""}>{opponent}<span className="friend-avatar" aria-hidden="true">{paired ? initials(opponent) : "?"}</span></div>
      </div>
      <div className="friend-actions">
        <h3 role="status">{gameStatus}</h3>
        {canReady && <Button kind="primary" disabled={busy || !!error} onClick={ready}>Ready</Button>}
        <Unavailable>Offer rematch</Unavailable>
      </div>
      {status?.lobby_ms !== undefined && status.lobby_ms <= 120000 && <p role="status" className="gym-sub">
        This session closes in {Math.ceil(status.lobby_ms / 1000)} seconds. <Button disabled={busy} onClick={stay}>Stay in session</Button>
      </p>}
      {mismatch}
      {editor ? <div className="friend-editor hub-form">
        {editor}
        <Button disabled={busy} onClick={cancel}>Cancel</Button>
        <Button kind="primary" disabled={busy || !!error} onClick={apply}>Apply settings</Button>
      </div> : <div className="friend-deck">
        <span className="friend-sleeve"><BrandMark /></span>
        <div><span className="gym-sub">Your deck</span><strong>{deckName}</strong></div>
        <Button disabled={!status || busy || !!error || started || !!mismatch} onClick={edit}>Change deck</Button>
      </div>}
      <ErrorNote message={error} />
      {error && <Button onClick={reconnect}>Reconnect to match</Button>}
    </div>
    <section className="gym-panel friend-history">
      <h3>{status?.session_id ? "Games in this session" : "Games in this room"}</h3>
      <div><span>Your games will appear here.</span>
        <Unavailable>Watch replay</Unavailable><Unavailable>Watch together</Unavailable>
      </div>
    </section>
    <div className="friend-foot">{details}<span>Keep this window open to reconnect.</span></div>
  </section>;
}
