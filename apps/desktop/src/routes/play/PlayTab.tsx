import { useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useAccount } from "../../app/context.tsx";
import { PLAY_MODE_INFO, type PlayModeId } from "../../app/nav.ts";
import { ComingSoon } from "../../components/ComingSoon.tsx";
import { Sheet } from "../../components/Sheet.tsx";
import { BUILTIN_OPPONENT } from "../../stores/profile.ts";
import { appsSearch } from "../AppsScreen.tsx";
import { PlayExtras, useSelectedPack } from "../GameHub.tsx";
import "../../play.css";

function ModeCard({ title, detail, locked, soon, onOpen }: { title: string; detail: string; locked?: string; soon?: boolean; onOpen?: () => void }) {
  const card = <button type="button" className="play-mode" aria-disabled={locked || soon ? true : undefined}
    onClick={() => { if (!locked && !soon) onOpen?.(); }}>
    <strong>{title}</strong>
    <span>{locked ?? detail}</span>
  </button>;
  return soon ? <ComingSoon>{card}</ComingSoon> : card;
}

/**
 * The game page's Play tab: the ways to play (Bounty, Quick match, Play a friend, Solo practice),
 * then "Your apps" (the built-in opponent and Get apps). Each opens `/play/$mode`.
 */
export function PlayTab() {
  const nav = useNavigate();
  const pack = useSelectedPack();
  const signedIn = useAccount((s) => !!s.status);
  const [friend, setFriend] = useState(false);
  const open = (mode: PlayModeId) => void nav({ to: "/play/$mode", params: { mode } });
  const onlineFor = !!pack && !pack.family;
  return <>
    <section className="play-tab mx-auto w-full max-w-6xl px-4 pt-4" aria-label="Ways to play">
      <h2 className="sr-only">Ways to play</h2>
      <div className="play-modes">
        <ModeCard title="Bounty" detail="Online · players near your bounty" soon />
        <ModeCard title="Quick match" detail="Online · challenge someone ready now" soon />
        <ModeCard title="Play a friend" detail="Online room or on this computer" onOpen={() => setFriend(true)} />
        <ModeCard title={PLAY_MODE_INFO.solo.title} detail={PLAY_MODE_INFO.solo.subtitle} onOpen={() => open("solo")} />
      </div>
      <h3 className="text-base font-bold">Your apps</h3>
      <div className="play-apps">
        <ModeCard title={BUILTIN_OPPONENT.name} detail={BUILTIN_OPPONENT.tag} onOpen={() => open("builtin")} />
        <ModeCard title="Get apps" detail="Find opponents made by others" onOpen={() => void nav({ to: "/apps", search: appsSearch({ from: "hub", game: pack?.game }) })} />
      </div>
    </section>
    {friend && <Sheet title="Play a friend" onClose={() => setFriend(false)}>
      <div className="play-friend-choices">
        {onlineFor ? <ModeCard title="Online room" detail="Make a room and share its code" locked={signedIn ? undefined : "Sign in to play online"}
          onOpen={() => open("friend-online")} /> : <ModeCard title="Online room" detail="Make a room and share its code" soon />}
        <ModeCard title="On this computer" detail="Take turns on this computer" onOpen={() => open("friend-local")} />
      </div>
    </Sheet>}
    <PlayExtras />
  </>;
}
