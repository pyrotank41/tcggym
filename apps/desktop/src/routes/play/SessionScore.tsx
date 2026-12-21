import { initials } from "../../stores/account.ts";

export function SessionScore({ own, peer, vacant, wins = 0, losses = 0 }: {
  own?: string | null; peer: string; vacant?: boolean; wins?: number; losses?: number;
}) {
  return <div className="friend-score">
    <div><span className="friend-avatar" aria-hidden="true">{initials(own || "You")}</span>You</div>
    <strong>{wins} – {losses}</strong>
    <div className={vacant ? "friend-vacant" : ""}>{peer}<span className="friend-avatar" aria-hidden="true">{vacant ? "?" : initials(peer)}</span></div>
  </div>;
}
