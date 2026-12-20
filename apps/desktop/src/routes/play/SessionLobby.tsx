import { useState } from "react";
import type { RoomStatus } from "@tcggym/engine-client";
import { useAccount, useLibrary, useProfile, useServices } from "../../app/context.tsx";
import { Button, ErrorNote } from "../../components/Ui.tsx";
import { Sheet } from "../../components/Sheet.tsx";
import { BrandMark } from "../../components/BrandMark.tsx";
import { initials } from "../../stores/account.ts";
import type { Lobby } from "../../stores/room.ts";
import { Invitation, rewindCount, clockName } from "./FriendRoom.tsx";
import { SessionSetupForm, format } from "./SessionSetup.tsx";
import { ProgramMessage } from "./ProgramMessage.tsx";

export function replyText(reply: RoomStatus["invite_status"], name: string) {
  if (!reply) return "Waiting for " + name + "…";
  if (reply.state === "queued") return "";
  switch (reply.reason) {
    case "not_invited": return "You need an invitation to play " + name;
    case "at_capacity": return name + " is at capacity";
    case "daily_limit": return "Daily game limit reached";
    case "unsupported": return name + " doesn’t support this setup";
    case "update_required": return "Update " + (reply.component === "card_list" ? "your card list" : reply.component === "rules" ? "your game rules" : "TCGgym") + " to play";
    default: return name + " is unavailable";
  }
}

export function SessionLobby({ lobby, status, busy, error, leave, accept, editDeck, editor, stay, refresh }: {
  lobby: Lobby; status: RoomStatus | null; busy: boolean; error: string | null; leave(): void; accept(): void;
  editDeck(): void; editor?: React.ReactNode; stay(): void; refresh(): void;
}) {
  const { client, room } = useServices();
  const [edit, setEdit] = useState(false);
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState("");
  const { admission, opponent } = lobby;
  const library = useLibrary(s => s.pack);
  const pack = library?.pack_id === lobby.pack.pack_id ? library : lobby.pack;
  const local = useProfile(s => s.decks[pack.game]) ?? [];
  const username = useAccount(s => s.status?.username);
  const paired = status?.joined.every(Boolean);
  const guest = admission.seat === 1;
  const peer = opponent?.name ?? status?.names?.[1 - admission.seat] ?? (paired ? "Friend" : "Waiting…");
  const m = status?.manifest;
  const reply = status?.invite_status;
  const ready = status?.ready[admission.seat];
  const custom = status?.own_deck;
  const selected = typeof custom === "string" ? pack.decks.find(d => d.id === custom) :
    local.find(d => JSON.stringify(d.cards) === JSON.stringify(custom?.cards));
  const declined = reply?.state === "declined";
  const canEdit = !paired && !guest && !opponent && !status?.started && !!status?.session_id;
  const beta = !!pack.formats?.find(f => f.id === m?.format)?.beta;
  const summary = status && m && { manifest: m, timer: status.clock.timer, rewind: !!status.rewind,
    rewind_limit: status.rewind_limit === undefined ? status.rewind ? 2 : 0 : status.rewind_limit,
    post_game_reveal: status.post_game_reveal ?? true };
  const title = error ? "Reconnecting…" : !status ? "Connecting…" : status.started ? "Starting the game…" :
    opponent ? replyText(reply, opponent.name) : !paired ? "Waiting for a friend…" : status.peer_away ? "Reconnecting…" :
      guest && !ready ? "Review the setup" : ready ? "Waiting for " + peer + " to accept" : "Friend joined · Ready to start";
  return <section className="friend-room session-room" aria-label="Session">
    <header className="play-flow-head"><h2>{opponent ? "Play " + opponent.name : "Play a friend"}</h2><span className="gym-sub">Session</span>
      <button className="friend-leave" disabled={busy || status?.started} onClick={leave}>Leave session</button></header>
    <div className="gym-panel friend-summary">
      <div className="friend-header">
        {!opponent && <Invitation value={lobby.invitation} copy={!paired && !guest && !!status?.invite} />}
        <span className="friend-presence">{declined ? "Declined" : reply?.state === "queued" ? "Queued" : status?.peer_away ? "Reconnecting…" : paired ? "Both here" : "Waiting"}</span>
      </div>
      <div className="friend-score">
        <div><span className="friend-avatar" aria-hidden="true">{initials(username ?? "You")}</span>You</div>
        <strong>0 – 0</strong>
        <div className={paired || opponent ? "" : "friend-vacant"}>{peer}<span className="friend-avatar" aria-hidden="true">{paired || opponent ? initials(peer) : "?"}</span></div>
      </div>
      {title && <div className="friend-actions">
        <h3 role="status">{title}</h3>
        {paired && !opponent && !ready && !status?.started && !editor && <Button kind="primary" disabled={busy || !!error} onClick={accept}>{guest ? "Accept" : "Start"}</Button>}
        {declined && <Button onClick={leave}>Back to Play</Button>}
      </div>}
      {status && !status.session_id && <p role="status" className="gym-sub">Both players need to update TCGgym for sessions</p>}
      {reply && opponent && <ProgramMessage program={opponent} reply={reply} />}
      {summary && <div className="agreed-setup">
        <div><strong>{format(pack, {manifest: summary.manifest, beta})} · {clockName(summary.timer)}</strong>
          <small>Game {summary.manifest.pack_version.replace("+cards.", " · Card list ")} · {summary.rewind ? "Practice · " + rewindCount(summary.rewind_limit) : "Rewind off"}</small>
          {summary.rewind && <small>Rewind needs both players’ OK. Cards may already have been seen. This game won’t count toward public stats.</small>}
        </div>
        {canEdit && <button type="button" onClick={() => setEdit(true)}>Edit setup</button>}
      </div>}
      {editor ?? <div className="friend-deck">
        <span className="friend-sleeve"><BrandMark /></span>
        <div><span className="gym-sub">Your deck</span><strong>{selected?.name ?? (custom ? "Submitted list" : "Loading…")}</strong></div>
        {!opponent && paired && !ready && !status?.started && <Button disabled={busy} onClick={editDeck}>Change deck</Button>}
      </div>}
      {status?.lobby_ms !== undefined && status.lobby_ms <= 120000 && !declined && <div className="session-warning" role="status">
        Session closes in {Math.ceil(status.lobby_ms / 1000)} seconds <Button onClick={stay} disabled={busy}>Stay in session</Button>
      </div>}
      <ErrorNote message={error} />
      {error && <Button onClick={refresh}>Try again</Button>}
    </div>
    <section className="gym-panel friend-history"><h3>Games in this session</h3><div><span>Your games will appear here.</span></div></section>
    {edit && canEdit && summary && <Sheet title="Edit setup" className="setup-dialog" onClose={() => !saving && setEdit(false)}>
      <SessionSetupForm pack={pack} initial={summary} currentDeck={custom} beta={beta} action="Save setup" busy={saving} error={problem}
        cancel={() => setEdit(false)} submit={async choice => {
          setSaving(true);
          try {
            const updated = await client.editSession!(admission.game_id, status!.generation, choice.setup, choice.beta, choice.deck);
            if (room.getState().lobby?.admission.game_id !== admission.game_id) return false;
            room.setState({ lobby: { ...lobby, admission: updated, deck: choice.deckId, format: choice.setup.manifest.format ?? undefined,
              invitation: updated.code, status: null, automatic: true } });
            setEdit(false);
            return true;
          } catch (e) { setProblem(String(e)); return false; }
          finally { setSaving(false); }
        }} />
    </Sheet>}
  </section>;
}
