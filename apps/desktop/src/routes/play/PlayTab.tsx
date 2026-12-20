import { useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useAccount, useServices, useSettings } from "../../app/context.tsx";
import { PLAY_MODE_INFO, type PlayModeId } from "../../app/nav.ts";
import { GymIcon, type GymIconName } from "../../components/GymIcon.tsx";
import { Sheet } from "../../components/Sheet.tsx";
import { BUILTIN_OPPONENT } from "../../stores/profile.ts";
import { appsSearch } from "../AppsScreen.tsx";
import { PlayExtras, useSelectedPack } from "../GameHub.tsx";
import { ProgramLabel } from "./ProgramLabel.tsx";
import { useProgramUpdate } from "./ProgramUpdate.tsx";
import { localOnly } from "../../lib/games.ts";
import { usePrograms } from "./usePrograms.ts";
import "../../play.css";

function ModeCard({ icon, title, detail, locked, soon, onOpen }: {
  icon: GymIconName; title: string; detail: string; locked?: string; soon?: boolean; onOpen?: () => void;
}) {
  return <button type="button" className="play-mode" disabled={!!locked} aria-disabled={locked || soon ? true : undefined}
    onClick={() => { if (!locked && !soon) onOpen?.(); }}>
    <span className="mode-icon" aria-hidden="true"><GymIcon name={locked ? "lock" : icon} /></span>
    <span><strong>{title}{soon && <><span className="app-tag">Online</span><span className="mode-soon">Coming soon</span></>}</strong>
      <small>{locked ?? detail}</small></span>
  </button>;
}

/**
 * The game page's Play tab: the ways to play (Bounty, Quick match, Play a friend, Solo practice),
 * then "Your apps". Each opens `/play/$mode`.
 */
export function PlayTab() {
  const nav = useNavigate();
  const pack = useSelectedPack();
  const { client, platform } = useServices();
  const advanced = useSettings(s => s.advanced);
  const signedIn = useAccount((s) => !!s.status);
  const [friend, setFriend] = useState(false);
  const open = (mode: PlayModeId) => void nav({ to: "/play/$mode", params: { mode } });
  const onlineFor = pack?.online_rooms === true;
  const sessions = !!(onlineFor && signedIn && client.sessionCatalog && platform.native && (import.meta.env.VITE_TCGGYM_ONLINE === "1" || (import.meta.env.DEV && advanced)));
  const update = useProgramUpdate();
  const programs = usePrograms(pack ?? undefined);
  const local = onlineFor && platform.native && advanced && client.connectProgram;
  return <>
    <section className="play-tab" aria-label="Ways to play">
      <h2 className="sr-only">Ways to play</h2>
      <div className="play-modes">
        <ModeCard icon="bounty" title="Bounty" detail="Get matched with players in the queue. Win to raise your bounty."
          locked={signedIn ? undefined : "Sign in to play online"} soon />
        <ModeCard icon="quick" title="Quick match" detail="See who is ready, pick an opponent, or get paired at random. No bounty."
          locked={signedIn ? undefined : "Sign in to play online"} soon />
        <ModeCard icon="friend" title="Play a friend" detail={sessions ? "Share a session code, join a friend or play on this computer." : signedIn && onlineFor ? "Send a friend a room code, or play together on this computer." : onlineFor ? "On this computer (sign in for online rooms)" : "Take turns on this computer."} onOpen={() => sessions ? open("friend-online") : setFriend(true)} />
        <ModeCard icon="solo" title={PLAY_MODE_INFO.solo.title} detail="Play both sides yourself to test lines and how your deck draws." onOpen={() => open("solo")} />
      </div>
      <section className="gym-panel">
        <h3>Your apps</h3>
        <p className="gym-sub">Choose an opponent to play the other side.</p>
        <div className="play-apps">
          <button type="button" onClick={() => open("builtin")}>
            <span aria-hidden="true" className="app-logo included">T</span>
            <span><strong>{BUILTIN_OPPONENT.name}</strong><small>{BUILTIN_OPPONENT.tag}</small></span>
          </button>
          {programs?.map(program => <button type="button" key={program.id}
            onClick={() => {
              if (!update.check(program)) void nav({ to: "/play/$mode", params: { mode: "app" }, search: { program: program.id } });
            }}>
            <ProgramLabel program={program} />
          </button>)}
          {local && <button type="button" onClick={() => open("app")}>
            <span aria-hidden="true" className="app-logo"><GymIcon name="apps" /></span>
            <span><strong>Play a program</strong><small>{signedIn ? "Connect locally or with a room code" : "Connect on this computer"}</small></span>
          </button>}
          <button type="button" onClick={() => void nav({ to: "/apps", search: appsSearch({ from: "hub", game: pack?.game }) })}>
            <span aria-hidden="true" className="app-logo more">+</span>
            <span><strong>Get apps</strong><small>Browse Apps</small></span>
          </button>
        </div>
      </section>
    </section>
    {friend && <Sheet title="Play a friend" onClose={() => setFriend(false)}>
      <div className="play-friend-choices">
        <ModeCard icon="online" title="Online room" detail="Make a room and share its code"
          locked={!onlineFor ? localOnly : signedIn ? undefined : "Sign in to play online"}
          onOpen={() => open("friend-online")} />
        <ModeCard icon="local" title="On this computer" detail="Take turns on this computer" onOpen={() => open("friend-local")} />
      </div>
      <button className="sheet-cancel" onClick={() => setFriend(false)}>Cancel</button>
    </Sheet>}
    {update.dialog}
    <PlayExtras />
  </>;
}
