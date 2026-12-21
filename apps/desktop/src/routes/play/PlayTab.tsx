import { canPlayOnline } from "../../stores/account.ts";
import { useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { Button } from "../../components/Ui.tsx";
import { useAccount, useGame, useRoom, useServices, useSettings } from "../../app/context.tsx";
import type { PlayModeId } from "../../app/nav.ts";
import { GymIcon, type GymIconName } from "../../components/GymIcon.tsx";
import { ListingIcon } from "../../components/ListingIcon.tsx";
import { Sheet } from "../../components/Sheet.tsx";
import { appsSearch } from "../AppsScreen.tsx";
import { PlayExtras, useSelectedPack } from "../GameHub.tsx";
import { useProgramUpdate } from "./ProgramUpdate.tsx";
import { localOnly } from "../../lib/games.ts";
import { isIncluded, showsFor } from "../../lib/apps.ts";
import { useAppsDirectory, usePlayShortcuts } from "../../lib/usePlayShortcuts.ts";
import { usePrograms } from "./usePrograms.ts";
import "../../play.css";
import "../../play-discovery.css";

function ModeCard({ icon, title, detail, locked, soon, onOpen }: {
  icon: GymIconName; title: string; detail: string; locked?: string; soon?: boolean; onOpen?: () => void;
}) {
  return <button type="button" className="play-mode" disabled={!!locked || soon}
    aria-disabled={locked || soon ? true : undefined} onClick={onOpen}>
    <span className="mode-icon" aria-hidden="true"><GymIcon name={locked ? "lock" : icon} /></span>
    <span><strong>{title}</strong><small>{locked ?? detail}</small></span>
  </button>;
}

export function PlayTab() {
  const nav = useNavigate();
  const pack = useSelectedPack();
  const active = useGame(s => s.handover?.pack_id ?? (s.snapshot?.status !== "over" ? s.snapshot?.pack_id : undefined));
  const session = useRoom(s => s.lobby?.modern && !s.lobby.ended ? s.lobby.pack.pack_id : undefined);
  const { client, platform, account } = useServices();
  const advanced = useSettings(s => s.advanced);
  const signedIn = useAccount(s => canPlayOnline(s.status));
  const [friend, setFriend] = useState(false);
  const open = (mode: PlayModeId) => void nav({ to: "/play/$mode", params: { mode } });
  const onlineFor = pack?.online_rooms === true;
  const sessions = !!(onlineFor && signedIn && client.sessionCatalog && platform.native &&
    (import.meta.env.VITE_TCGGYM_ONLINE === "1" || (import.meta.env.DEV && advanced)));
  const update = useProgramUpdate();
  const shortcuts = usePlayShortcuts();
  const directory = useAppsDirectory();
  const saved = pack ? directory?.apps.filter(app =>
    !isIncluded(app) && shortcuts.listings?.includes(app.id) && showsFor(app, pack.game)) ?? [] : [];
  const programs = usePrograms(saved.some(app => app.program) ? pack ?? undefined : undefined);
  const local = onlineFor && platform.native && advanced && client.connectProgram;
  const browse = (listing?: string) => void nav({ to: "/apps", search: appsSearch({ from: "hub", game: pack?.game, listing }) });

  return <>
    <section className="play-tab play-discovery" aria-label="Ways to play">
      {pack && active === pack.pack_id ?
        <Button kind="primary" onClick={() => nav({ to: "/game" })}>Back to your game</Button> :
        pack && session === pack.pack_id && <Button kind="primary" onClick={() => nav({ to: "/room" })}>Back to session</Button>}
      <section className="play-discovery-group">
        <h2>Play with people</h2>
        <div className="play-modes">
          <ModeCard icon="friend" title="Play a friend" detail={sessions ? "Create or join a private session." : signedIn && onlineFor ? "Send a friend a room code, or play together on this computer." : onlineFor ? "Sign in for online rooms." : "Take turns on this computer."}
            onOpen={() => sessions ? open("friend-online") : setFriend(true)} />
          <ModeCard icon="quick" title="Find a player" detail="Public queue · Coming soon" soon />
        </div>
      </section>
      <section className="play-discovery-group">
        <h2>Practice offline</h2>
        <div className="play-modes">
          <ModeCard icon="local" title="Play the computer" detail="Basic practice opponent" onOpen={() => open("builtin")} />
          <ModeCard icon="solo" title="Play both sides" detail="Test your own plays." onOpen={() => open("solo")} />
        </div>
      </section>
      <section className="play-discovery-group">
        {saved.length ? <>
          <div className="play-discovery-heading">
            <h2>More ways to play</h2><Button onClick={() => browse()}>Browse</Button>
          </div>
          <ul className="play-shortcut-list">
            {saved.map(app => <li key={app.id}>
              <button className="play-mode play-shortcut" type="button" disabled={!!app.program && programs === null} onClick={() => {
                const program = programs?.find(candidate => candidate.id === app.program);
                if (!program || !canPlayOnline(account.getState().status)) {
                  browse(app.id);
                  return;
                }
                if (!update.check(program)) {
                  void nav({ to: "/play/$mode", params: { mode: "app" }, search: { program: program.id } });
                }
              }}>
                <ListingIcon app={app} />
                <span><strong>{app.name}</strong><small>by {app.maker}</small></span>
                <GymIcon name="next" />
              </button>
            </li>)}
          </ul>
        </> : <button type="button" className="play-mode play-shortcut" onClick={() => browse()}>
          <span className="mode-icon"><GymIcon name="apps" /></span>
          <span><strong>More ways to play</strong><small>Discover creators, clubs and community events.</small></span>
          <GymIcon name="next" />
        </button>}
        {shortcuts.error && <p role="status" className="gym-sub">Couldn’t load your Play shortcuts.{" "}
          <button className="underline" onClick={shortcuts.retry}>Retry</button></p>}
        {local && <ModeCard icon="apps" title="Play a program" detail={signedIn ? "Connect locally or with a room code" : "Connect on this computer"}
          onOpen={() => open("app")} />}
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
