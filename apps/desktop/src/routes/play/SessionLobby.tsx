import { useState } from "react";
import { roomFailure } from "../../lib/roomUpdates.ts";
import type { RoomStatus } from "@tcggym/engine-client";
import { useAccount, useLibrary, useProfile, useServices } from "../../app/context.tsx";
import { Button, ErrorNote } from "../../components/Ui.tsx";
import { Sheet } from "../../components/Sheet.tsx";
import { DeckMark } from "../../components/LeaderMark.tsx";
import { SessionScore } from "./SessionScore.tsx";
import type { Lobby } from "../../stores/room.ts";
import { Invitation, rewindCount, clockName } from "./FriendRoom.tsx";
import { SessionSetupForm, format } from "./SessionSetup.tsx";
import { ProgramMessage } from "./ProgramMessage.tsx";
import { PlayStatus } from "./PlayStatus.tsx";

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
  const inviting = canEdit && !!lobby.invitation && !error;
  const beta = !!pack.formats?.find(f => f.id === m?.format)?.beta;
  const summary = status && m && { manifest: m, timer: status.clock.timer, rewind: !!status.rewind,
    rewind_limit: status.rewind_limit === undefined ? status.rewind ? 2 : 0 : status.rewind_limit,
    post_game_reveal: status.post_game_reveal ?? true };
  const title = error ? (roomFailure(error) === "retry" || error === "Reconnecting…" ? "Reconnecting…" : "") : !status ? "Connecting…" : status.started ? "Starting the game…" :
    opponent ? replyText(reply, opponent.name) : !paired ? "Waiting for a friend…" : status.peer_away ? "Reconnecting…" :
      guest && !ready ? "Check your deck, then press Play" : ready ? "Waiting for " + peer + " to press Play" : "Friend joined · Ready to start";
  return <section className="friend-room session-room" aria-label="Session">
    <header className="play-flow-head"><h2>{opponent ? "Play " + opponent.name : "Play a friend"}</h2><span className="gym-sub">Session</span>
      <button className="friend-leave" onClick={leave}>Leave session</button></header>
    <div className="gym-panel friend-summary">
      {inviting ? <section className="session-invite" aria-label="Invite your friend">
        <h3>Send this code to your friend</h3>
        <Invitation key={lobby.invitation} value={lobby.invitation} copy session />
        <p>Ask them to open <strong>Play a friend</strong>, paste the code and click <strong>Join</strong>.</p>
        <p>Stay here. The game starts when they press <strong>Play</strong>.</p>
      </section> : <div className="friend-header">
        {!opponent && <Invitation value={lobby.invitation} copy={false} session />}
        <span className="friend-presence">{declined ? reply.reason === "unavailable" ? "Unavailable" : "Declined" : reply?.state === "queued" ? "Queued" : status?.peer_away ? "Reconnecting…" : paired ? "Both here" : "Waiting"}</span>
      </div>}
      {!inviting && <SessionScore own={username} peer={peer} vacant={!paired && !opponent} />}
      {title && <div className="friend-actions">
        <PlayStatus state={declined ? "unavailable" :
          error || !status || status.started || status.peer_away || !paired || ready || opponent ? "pending" : "idle"}>{title}</PlayStatus>
        {paired && !opponent && !ready && !status?.started && !editor && <Button kind="primary" disabled={busy || !!error} onClick={accept}>Play</Button>}
        {declined && <Button onClick={leave}>Back to Play</Button>}
      </div>}
      {status && !status.session_id && <PlayStatus state="unavailable">Both players need to update TCGgym for sessions</PlayStatus>}
      {!error && reply && opponent && <ProgramMessage program={opponent} reply={reply} />}
      {summary && <div className="agreed-setup">
        <div><strong>{format(pack, {manifest: summary.manifest, beta})} · {clockName(summary.timer)}</strong>
          <small>Game {summary.manifest.pack_version.replace("+cards.", " · Card list ")} · {summary.rewind ? "Practice · " + rewindCount(summary.rewind_limit) : "Rewind off"}</small>
          {summary.rewind && <small>Rewind needs both players’ OK. Cards may already have been seen. This game won’t count toward public stats.</small>}
        </div>
        {canEdit && <button type="button" onClick={() => setEdit(true)}>Edit setup</button>}
      </div>}
      {editor ?? <div className="friend-deck">
        <DeckMark pack={pack} deck={custom} />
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
    {edit && canEdit && summary && <Sheet title="Edit setup" className="setup-dialog" onClose={() => setEdit(false)}>
      {saving && <Button onClick={leave}>Leave session</Button>}
      <SessionSetupForm pack={pack} initial={summary} currentDeck={custom} beta={beta} action="Save setup" busy={saving} error={problem}
        cancel={() => setEdit(false)} submit={async choice => {
          setSaving(true);
          try {
            const updated = await client.editSession!(admission.game_id, status!.generation, choice.setup, choice.beta, choice.deck);
            if (room.getState().lobby?.admission.game_id !== admission.game_id) {
              await client.leaveLobby?.(updated.game_id).catch(() => {});
              void client.closeGame(updated.game_id);
              return false;
            }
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
