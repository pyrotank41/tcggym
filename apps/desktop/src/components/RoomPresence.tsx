import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { leaveSeat, lostSeat, nextRoomRead, onRoomWake, retryMs, roomFailure, type SeatUpdate } from "../lib/roomUpdates.ts";
import { copyText } from "../lib/clipboard.ts";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useAccount, useGame, useRoom, useServices } from "../app/context.tsx";
import { onlineTable, type RoomState } from "../stores/room.ts";
import { SessionRoom } from "../routes/play/SessionRoom.tsx";
import { OnlineRoom } from "../routes/OnlineRoom.tsx";
import { displayName } from "../routes/Home.tsx";
import { Sheet } from "./Sheet.tsx";
import { Button, UnofficialBadge } from "./Ui.tsx";

function useRoomPhase() {
  const playing = useGame(onlineTable);
  const proposal = useGame(s => !!s.snapshot?.online?.take_back?.pending);
  const error = useGame(s => !!s.error || (!proposal && !!s.snapshot?.online?.clock?.paused));
  const lost = useGame(s => lostSeat(s.error));
  const phase = useRoom(({ lobby, failed }) => {
    if (!lobby || lobby.ended) return null;
    if (lobby.between) return failed || lobby.away ? "Reconnecting" : "Waiting";
    const { status } = lobby;
    if (failed || status?.clock.paused || status?.peer_away) return "Reconnecting";
    if (status?.started) return "Playing";
    if (status?.invite_status?.state === "declined") return status.invite_status.reason === "unavailable" ? "Unavailable" : "Declined";
    if (status?.invite_status?.state === "queued") return "Queued";
    if (status?.session_id) return "Waiting";
    if (status?.joined.every(Boolean)) return "Waiting to start";
    return lobby.opponent || lobby.programCode || lobby.onDevice ? "Waiting for app" : "Waiting for friend";
  });
  if (playing && lost) return "Ended";
  if (playing) return error ? "Reconnecting" : proposal ? "Rewind" : "Playing";
  return phase;
}

function useReturn() {
  const { room, library, game, settings, client } = useServices();
  const nav = useNavigate();
  return async () => {
    const { lobby, attached } = room.getState();
    if (attached && !onlineTable(game.getState())) return;
    const pack = lobby?.pack ?? game.getState().pack;
    if (pack) {
      // The admitted board may be pinned to an older version or a single format.
      // Only select the installed catalog in the library.
      if (library.getState().pack?.pack_id !== pack.pack_id) {
        const installed = await client.packInfo(pack.pack_id).catch(() => null);
        if (installed?.pack_id === pack.pack_id) library.getState().select(installed);
      }
      settings.getState().selectPack(pack.pack_id);
    }
    void nav({ to: onlineTable(game.getState()) ? "/game" : "/room" });
  };
}

export function RoomPill() {
  const phase = useRoomPhase();
  const notice = useRoom(s => s.notice);
  const { room } = useServices();
  const atGame = useRouterState({ select: s => s.location.pathname === "/game" });
  const lobby = useRoom(s => s.lobby?.pack);
  const table = useGame(s => onlineTable(s) ? s.pack : null);
  const pack = table ?? lobby;
  if (notice && !phase && typeof notice !== "string") return <RestoreNotice {...notice} />;
  if (typeof notice === "string" && !phase) return <button type="button" className="room-presence" title="Dismiss" onClick={() => room.setState({ notice: undefined })}>{notice}</button>;
  return phase && !(atGame && phase === "Ended") ? <RoomControl phase={phase} unofficial={pack?.unofficial} name={pack ? displayName(pack) : ""} /> : null;
}

function RestoreNotice({ unavailable, owner, retry }: Exclude<RoomState["notice"], string | undefined>) {
  const { room, client, account } = useServices();
  const [open, setOpen] = useState(false);
  const act = (run: () => void) => {
    setOpen(false);
    if (account.getState().status?.public_id !== owner) return;
    room.setState({ notice: undefined });
    run();
  };
  const title = "Couldn’t reopen your room";
  return <>
    <button type="button" className="room-presence" onClick={() => setOpen(true)}>{title}</button>
    {open && createPortal(<Sheet title={title} onClose={() => setOpen(false)} actions={<>
      {unavailable !== undefined && <Button kind="danger" onClick={() => act(() => void leaveSeat(client.leaveLobby?.(unavailable)))}>Leave room</Button>}
      <Button kind="primary" onClick={() => act(retry)}>Try again</Button>
    </>}>
      <p>{unavailable === undefined ? "Your seat may still be open." :
        "Your seat may still be open. Leaving ends the session and concedes any game in progress."}</p>
    </Sheet>, document.body)}
  </>;
}

function RoomControl({ name, phase, unofficial }: { name: string; phase: string; unofficial: boolean | undefined }) {
  const back = useReturn();
  const path = useRouterState({ select: s => s.location.pathname });
  const playing = useGame(onlineTable);
  const attached = useRoom(s => s.attached);
  const session = useRoom(s => !!(s.lobby?.between || s.lobby?.status?.session_id));
  const liveSession = useGame(s => !!s.snapshot?.online?.session_id && onlineTable(s));
  const between = useRoom(s => !!s.lobby?.between);
  const guest = useRoom(s => s.lobby?.admission.seat === 1);
  const label = session || liveSession ? "session" : "room";
  const starting = useRoom(s => !!s.lobby?.status?.started && !s.failed);
  const localStart = useRoom(s => !!s.lobby?.onDevice) && starting && !playing;
  const here = playing ? path === "/game" : attached || path === "/room";
  const code = useRoom(({ lobby }) => {
    const status = lobby?.status;
    return lobby?.admission.seat === 0 && !lobby.programCode && !lobby.onDevice && !lobby.opponent &&
      status && !status.started && !status.joined[1] && !status.program_id && !status.programs.some(Boolean)
      ? status.invite : null;
  });
  const trigger = useRef<HTMLButtonElement>(null);
  const dot = useRef<HTMLSpanElement>(null);
  const previous = useRef(phase);
  useEffect(() => {
    const changed = previous.current !== phase;
    previous.current = phase;
    if (!changed || !window.matchMedia?.("(prefers-reduced-motion: no-preference)").matches) return;
    const timing = { duration: 1500, easing: "ease-out" };
    const outline = trigger.current?.animate?.([{ borderColor: "#b79cff" }, { borderColor: "rgb(183 156 255 / 28%)" }], timing);
    const signal = dot.current?.animate?.([{ backgroundColor: "#ffd3ed", offset: 0 }], timing);
    return () => { outline?.cancel(); signal?.cancel(); };
  }, [phase]);

  const { room, game, client } = useServices();
  const nav = useNavigate();
  const id = useId();
  const menu = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState<"first" | "last" | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [copied, setCopied] = useState<boolean | null>(null);
  // Ask again if the game starts while the confirmation is open.
  useLayoutEffect(() => {
    setOpen(null);
    setConfirming(false);
  }, [here, starting, playing]);
  const dismiss = () => {
    setOpen(null);
    trigger.current?.focus();
  };
  useLayoutEffect(() => {
    if (!open) return;
    const list = menu.current!;
    const items = list.querySelectorAll("button");
    items[open === "last" ? items.length - 1 : 0]?.focus();
    const outside = (e: Event) => {
      if (e.target instanceof Node && !list.contains(e.target) && !trigger.current?.contains(e.target)) setOpen(null);
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("focusin", outside);
    };
  }, [open, code, trigger]);
  const leave = async () => {
    setConfirming(false);
    if (liveSession) {
      if (await game.getState().abandonSession()) void nav({ to: "/hub" });
      return;
    }
    if (room.getState().lobby?.between) {
      const id = room.getState().lobby!.admission.game_id;
      room.getState().clear(id);
      await leaveSeat(client.sessionAct!(id, { kind: "leave" }, false));
      if (game.getState().snapshot?.game_id === id) void game.getState().leave();
      else void client.closeGame(id).catch(() => {});
      void nav({ to: "/hub" });
      return;
    }
    if (playing && onlineTable(game.getState())) {
      if (game.getState().busy || game.getState().error) await game.getState().abandonSession();
      else await game.getState().concede();
      if (!game.getState().snapshot) void nav({ to: "/hub" });
    } else if (!playing && !localStart) room.getState().lobby?.leave?.();
  };
  return <div className="room-control">
    <button type="button" className="room-presence" ref={trigger} data-reconnecting={phase === "Reconnecting" || undefined}
      aria-haspopup={here ? "menu" : undefined} aria-expanded={here ? !!open : undefined}
      aria-controls={open ? id : undefined} title={here ? session || liveSession ? "Session menu" : "Room menu" : `Return to ${label}`}
      onClick={() => {
        if (!here) return back();
        setCopied(null);
        setOpen(open ? null : "first");
      }}
      onKeyDown={e => {
        if (!here || !["ArrowDown", "ArrowUp"].includes(e.key)) return;
        e.preventDefault();
        setCopied(null);
        setOpen(e.key === "ArrowUp" ? "last" : "first");
      }}>
      <span ref={dot} aria-hidden="true" className="room-dot" />
      {name && <span className="room-name">{name}</span>} {name ? label : `In a ${label}`} <span className="room-phase">· {phase}</span>
      <UnofficialBadge unofficial={unofficial} />
    </button>
    {open && <div ref={menu} id={id} className="room-popover" role="menu" aria-label="Room actions"
      onKeyDown={e => {
        e.stopPropagation();
        if (e.key === "Escape") { e.preventDefault(); dismiss(); return; }
        if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
        e.preventDefault();
        const items = Array.from(e.currentTarget.querySelectorAll("button"));
        const current = items.indexOf(document.activeElement as HTMLButtonElement);
        const index = e.key === "Home" ? 0 : e.key === "End" ? items.length - 1 :
          (current + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
        items[index]?.focus();
      }}>
      {code && <button type="button" role="menuitem" tabIndex={-1} onClick={async () => setCopied(await copyText(code))}>
        {copied ? "Code copied" : "Copy room code"}
      </button>}
      {code && copied === false && <span role="status">Select the code to copy it.</span>}
      <button type="button" role="menuitem" tabIndex={-1} aria-disabled={localStart}
        onClick={() => { if (!localStart) { dismiss(); setConfirming(true); } }}>Leave {label}…</button>
    </div>}
    {confirming && createPortal(<Sheet className="room-conflict leave-room-confirm" title={`Leave ${label}?`}
      onClose={() => setConfirming(false)}
      actions={<>
        <Button onClick={() => setConfirming(false)}>Cancel</Button>
        <Button kind="primary" onClick={leave}>Leave {label}</Button>
      </>}>
      <p>{liveSession ? "Leaving concedes this game and ends the session for both players." :
        between ? "Leaving ends the session for both players. If the next game has started, you concede it." :
        starting ? "Leaving concedes this game." :
        session ? guest ? "Your seat will reopen under the same code." : "Leaving closes the session and its invitation." :
        playing ? "Leaving concedes this game." : "You’ll give up your seat in this room."}</p>
    </Sheet>, document.body)}
  </div>;
}

export function RoomConflict({ local }: { local: boolean }) {
  const { room, client, game } = useServices();
  const nav = useNavigate();
  const back = useReturn();
  const live = useGame(s => !!s.snapshot?.online?.session_id && onlineTable(s));
  const waiting = useRoom(s => !!(s.lobby?.between || s.lobby?.status?.session_id));
  const label = live || waiting ? "session" : "room";
  const [error, setError] = useState("");
  const leave = async () => {
    if (live) {
      if (!await game.getState().abandonSession()) setError(game.getState().error ?? "Couldn’t leave the session.");
      return;
    }
    const seat = room.getState().lobby?.admission;
    if (seat) {
      const held = room.getState().lobby;
      if (held?.between && !held.ended) await leaveSeat(client.sessionAct!(seat.game_id, { kind: "leave" }, false));
      else if (!held?.between && !held?.onDevice) await leaveSeat(held?.status?.started
        ? client.abandonRoom?.(seat.game_id, 0) : client.leaveLobby?.(seat.game_id));
      room.getState().clear(seat.game_id);
      if (game.getState().snapshot?.game_id === seat.game_id) void game.getState().leave();
      else void client.closeGame(seat.game_id).catch(() => {});
    } else if (onlineTable(game.getState())) await game.getState().abandonSession();
  };
  return <Sheet className="room-conflict" title={"You're already in a " + label}
    onClose={() => void nav({ to: "/hub", replace: true })}
    actions={<>
      <Button onClick={() => void leave().catch(e => setError(String(e)))}>Leave {label}</Button>
      <Button kind="primary" onClick={back}>Return to {label}</Button>
    </>}>
    {error && <p role="alert">{error}</p>}
    <p>{live ? "Leaving concedes this game and ends the session for both players." : local ? "Leave the online match before starting a local game." :
      "Return to it, or leave it before making or joining another one."}</p>
  </Sheet>;
}

// Keep the same live seat while browsing.
export function RoomHost() {
  const { client, room, game, account, platform } = useServices();
  const user = useAccount(s => s.status?.public_id);
  const attempted = useRef<string | undefined>(undefined);
  const path = useRouterState({ select: s => s.location.pathname });
  const atRoom = path === "/room";
  const lobby = useRoom(s => s.attached ? null : s.lobby);
  const active = useGame(s => onlineTable(s) ? s.snapshot!.game_id : null);
  const every = useGame(s => s.snapshot?.status === "your-move" && !s.snapshot.online?.rewind ? 2000 : 750);
  const nav = useNavigate();
  useEffect(() => {
    if (active === null) return;
    let generation = 0;
    const poll = async (update?: SeatUpdate) => {
      const current = ++generation;
      const { error } = game.getState();
      if (lostSeat(error)) return;
      if (roomFailure(error) === "retry") await game.getState().reconnect();
      else await game.getState().pollRoom(update?.board);
      if (current === generation) cancel = schedule();
    };
    const schedule = () => {
      const retry = !!game.getState().error;
      return nextRoomRead(client, active, retry ? retryMs : every, poll, retry);
    };
    let cancel = schedule();
    const unsubscribe = onRoomWake(() => { cancel(); void poll(); });
    return () => { generation++; cancel(); unsubscribe(); };
  }, [client, game, active, every]);
  useEffect(() => {
    const notice = room.getState().notice;
    if (typeof notice === "object" && notice.owner !== user) room.setState({ notice: undefined });
    if (!user) {
      attempted.current = undefined;
      if (room.getState().notice) room.setState({ notice: undefined });
      return;
    }
    if (!client.restoreRoom) return;
    let retry: ReturnType<typeof setTimeout>;
    let stopped = false;
    const restore = async () => {
      const held = room.getState();
      if (attempted.current === user || held.lobby || held.connecting || held.restoring || onlineTable(game.getState())) return;
      attempted.current = user;
      room.setState({ restoring: true });
      try {
        const admission = await client.restoreRoom!();
        if (!admission) return;
        if ("unavailable" in admission) {
          if (stopped || account.getState().status?.public_id !== user) return;
          if (roomFailure(admission.error) === "retry") throw new Error(admission.error);
          room.setState({ notice: { unavailable: admission.unavailable, owner: user, retry: again } });
          return;
        }
        if (!admission.board || account.getState().status?.public_id !== user) {
          await client.closeGame(admission.game_id);
          return;
        }
        const { status, board } = admission;
        room.setState({ lobby: {
          admission, status, pack: board, modern: !!status.session_id,
          opponent: status.session_id && status.program_id ? { id: status.program_id, name: status.program_id } : undefined, format: status.manifest.format ?? undefined,
          deck: typeof status.own_deck === "string" ? status.own_deck : "",
          invitation: status.invite ?? "", automatic: !!status.session_id && admission.seat === 0,
          programCode: !status.session_id && !!(status.program_id || status.programs.some(Boolean) || status.invite_status),
        } });
      } catch (e) {
        if (stopped || account.getState().status?.public_id !== user) return;
        const reason = lostSeat(e);
        if (reason) { room.setState({ notice: reason }); return; }
        if (roomFailure(e) !== "retry") { room.setState({ notice: { owner: user, retry: again } }); return; }
        attempted.current = undefined;
        retry = setTimeout(restore, retryMs);
      } finally { room.setState({ restoring: false }); client.flushLeaves?.(); }
    };
    // A locked credential store may prompt, so only the player repeats an unknown failure.
    const again = () => { attempted.current = undefined; void restore(); };
    void restore();
    const unsubscribe = onRoomWake(() => { clearTimeout(retry); void restore(); });
    return () => { stopped = true; clearTimeout(retry); unsubscribe(); };
  }, [client, user, room, game, account]);
  const failed = useAccount(s => s.checkFailed);
  useEffect(() => {
    if (!failed || !platform.account) return;
    const check = () => void platform.account!({ type: "status" }).catch(() => {});
    const retry = setInterval(check, retryMs);
    const unsubscribe = onRoomWake(check);
    return () => { clearInterval(retry); unsubscribe(); };
  }, [failed, platform]);
  useEffect(() => {
    if (atRoom && !lobby) void nav({ to: active === null ? "/hub" : "/game", replace: true });
  }, [atRoom, lobby, active, nav]);
  useEffect(() => {
    if (!lobby?.ended || atRoom || path === "/game" || path === "/replay") return;
    const id = lobby.admission.game_id;
    if (!lobby.onDevice) room.setState({ notice: lobby.endReason ?? "This session has ended." });
    room.getState().clear(id);
    if (game.getState().snapshot?.game_id === id) void game.getState().leave();
    else void client.closeGame(id);
  }, [atRoom, path, lobby?.ended, lobby?.admission.game_id, client, room, game]);
  useEffect(() => {
    if ((active !== null || lobby) && room.getState().notice) room.setState({ notice: undefined });
  }, [active, !!lobby, room]);
  if (!lobby) return null;
  return <div style={atRoom ? undefined : { display: "none" }} className="game-page">
    <main className="game-page-body play-body" data-tab="play">
      <section className="play-flow" data-mode="friend-online">
        {lobby.between ? <SessionRoom key={lobby.admission.game_id} lobby={lobby} visible={atRoom} /> :
        <OnlineRoom key={lobby.admission.game_id} resumed={lobby} background={!atRoom} pack={lobby.pack}
          initialDeck={lobby.deck} format={lobby.format} programCode={lobby.programCode} onDevice={lobby.onDevice}
          opponent={lobby.opponent} deckAllowed={lobby.deckAllowed} initialCode={lobby.invitation}
          onDeckNotAllowed={() => void nav({ to: "/play/$mode", params: { mode: "friend-online" } })} />}
      </section>
    </main>
  </div>;
}
