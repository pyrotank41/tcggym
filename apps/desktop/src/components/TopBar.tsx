import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Link, useRouterState } from "@tanstack/react-router";
import { useAccount, useGame, useVisiblePack, useProfile, useServices } from "../app/context.tsx";
import { isGamePage } from "../app/nav.ts";
import { BOUNTY_PILL, gameBounty, pillValue } from "../lib/games.ts";
import { initials } from "../stores/account.ts";
import { ComingSoon } from "./ComingSoon.tsx";
import { SignInSheet } from "./SignInSheet.tsx";
import { RoomPill } from "./RoomPresence.tsx";
import { onlineTable } from "../stores/room.ts";
import "./match-shell.css";
import { BrandMark } from "./BrandMark.tsx";

export function Logo() {
  return <Link to="/" className="wordmark" aria-label="TCGgym home">
    <BrandMark />TCG<span>gym</span>
  </Link>;
}

/** Accounts are live where the Settings account card is: the installed app with card pictures. */
export function useAccountsOn(): boolean {
  const { platform } = useServices();
  return !!(platform.account && platform.art?.pictures);
}

/**
 * The bounty belongs to one game: only that game's pages show it, only for a signed-in player,
 * and only in a game that has one. `BOUNTY_PILL` in `lib/games.ts` picks the state.
 */
export function BountyPill() {
  const pathname = useRouterState({ select: (st) => st.location.pathname });
  const game = useVisiblePack()?.game;
  const signedIn = useAccount((s) => !!s.status);
  const bounty = gameBounty(game);
  const matches = useProfile((s) => s.matches);
  if (!bounty || !game || !signedIn || !isGamePage(pathname) || BOUNTY_PILL === "hidden") return null;
  const sign = <b className="bounty-sign" aria-hidden="true">{bounty.currency}</b>;
  if (BOUNTY_PILL === "soon") return <ComingSoon inline className="bounty-pill" label={`${bounty.label}: coming soon`}>
    {sign}<span>Coming soon</span>
  </ComingSoon>;
  const value = pillValue(matches, game);
  return <Link to="/hub" search={{ tab: "stats" }} className="bounty-pill" title={bounty.label}
    aria-label={`${bounty.label}: ${value.toLocaleString()}. Open Stats`}>
    {sign}<span>{value.toLocaleString()}</span>
  </Link>;
}

/** A Sign in button that opens the sign-in popup (Discord, then the agreement). */
export function SignInButton({ className, label = "Sign in", discord = false }: { className?: string; label?: string; discord?: boolean }) {
  const { account } = useServices();
  return <button type="button" className={className} onClick={() => account.setState({ signInOpen: discord ? "discord" : true })}>{discord ? "Sign in with Discord" : label}</button>;
}

/** Draws the sign-in popup when a Sign in button asked for it. Lives in the shell, so it outlasts the button. */
export function SignInHost() {
  const { account } = useServices();
  const open = useAccount((s) => s.signInOpen);
  const close = useCallback(() => account.setState({ signInOpen: false }), [account]);
  return open ? <SignInSheet startDiscord={open === "discord"} onClose={close} /> : null;
}

export function RetryAccount({ label, className }: { label: string; className: string }) {
  const { platform } = useServices();
  return <button type="button" className={className}
    onClick={() => void platform.account?.({ type: "status" }).catch(() => {})}>{label}</button>;
}

/** Avatar and name (→ Profile), or the Guest card with Sign in. */
export function UserCard() {
  const { platform, account } = useServices();
  const on = useAccountsOn();
  const failed = useAccount((s) => s.checkFailed);
  const status = useAccount((s) => s.status);
  useEffect(() => {
    if (on && platform.account && account.getState().status === undefined) void platform.account({ type: "status" }).catch(() => {});
  }, [on, platform, account]);
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const location = useRouterState({ select: s => s.location.href });
  useEffect(() => { setOpen(false); }, [location]);
  useEffect(() => {
    if (!open) return;
    const outside = (event: Event) => {
      if (event.target instanceof Node && !root.current?.contains(event.target)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); setOpen(false); trigger.current?.focus(); }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("focusin", outside, true);
    document.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("focusin", outside, true);
      document.removeEventListener("keydown", escape, true);
    };
  }, [open]);
  const name = on && status ? status.username?.trim() || "Signed in" : "Guest";
  return <>
    <div className="account-dropdown" ref={root}>
      <button type="button" ref={trigger} className="user-card" aria-label={`Profile: ${name}`}
        aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className={`avatar${name === "Guest" ? " guest" : ""}`} aria-hidden="true">{name === "Guest" ? "?" : initials(name)}</span><b>{name}</b>
      </button>
      {open && <nav className="account-dropdown-panel" aria-label="Account">
        <strong>{name}</strong>
        <Link to="/profile" onClick={() => setOpen(false)}>Your profile</Link>
        {on && status && <button type="button" onClick={() => {
          setOpen(false); void platform.account?.({ type: "sign_out" }).catch(() => {});
        }}>Sign out</button>}
        {on && failed && <RetryAccount className="room-button" label="Try again" />}
      </nav>}
    </div>
    {on && failed && <RetryAccount className="room-button sign-in-button" label="Retry account check" />}
    {on && status === null && <SignInButton className="room-button sign-in-button" />}
  </>;
}

/**
 * The logo leads home. Game pages insert their name and tabs before the account controls.
 */
export function TopBar({ children }: { children?: ReactNode }) {
  const pathname = useRouterState({ select: (st) => st.location.pathname });
  const gameOpen = useGame((st) => !onlineTable(st) && ((!!st.snapshot && st.snapshot.status !== "over") || !!st.handover));
  return <div className="match-top-bar">
    <nav aria-label="Main" className="main-nav top-bar flex items-center">
    <Logo />
    <span className="beta-chip">Beta</span>
    {pathname === "/" && <span className="home-notice">Unofficial; not affiliated with any card game publisher.</span>}
    {children}
    <div className="top-bar-end">
      {gameOpen && pathname !== "/game" && <Link to="/game" className="room-link back-to-game">Back to your game</Link>}
      <BountyPill />
      <RoomPill />
      <UserCard />
    </div>
    <SignInHost />
  </nav></div>;
}
