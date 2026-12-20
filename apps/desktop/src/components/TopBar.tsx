import { useCallback, useEffect, type ReactNode } from "react";
import { Link, useRouterState } from "@tanstack/react-router";
import { useAccount, useGame, useVisiblePack, useProfile, useServices } from "../app/context.tsx";
import { isGamePage } from "../app/nav.ts";
import { BOUNTY_PILL, gameBounty, pillValue } from "../lib/games.ts";
import { initials } from "../stores/account.ts";
import { ComingSoon } from "./ComingSoon.tsx";
import { SignInSheet } from "./SignInSheet.tsx";
import { RoomPill } from "./RoomPresence.tsx";
import { onlineTable } from "../stores/room.ts";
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
export function SignInButton({ className, label = "Sign in" }: { className?: string; label?: string }) {
  const { account } = useServices();
  return <button type="button" className={className} onClick={() => account.setState({ signInOpen: true })}>{label}</button>;
}

/** Draws the sign-in popup when a Sign in button asked for it. Lives in the shell, so it outlasts the button. */
export function SignInHost() {
  const { account } = useServices();
  const open = useAccount((s) => s.signInOpen);
  const close = useCallback(() => account.setState({ signInOpen: false }), [account]);
  return open ? <SignInSheet onClose={close} /> : null;
}

/** Avatar and name (→ Profile), or the Guest card with Sign in. */
export function UserCard() {
  const { platform, account } = useServices();
  const on = useAccountsOn();
  const status = useAccount((s) => s.status);
  useEffect(() => {
    if (on && platform.account && account.getState().status === undefined) void platform.account({ type: "status" }).catch(() => {});
  }, [on, platform, account]);
  if (on && status) {
    const name = status.username?.trim() || "Signed in";
    return <Link to="/profile" className="user-card" aria-label={`Profile: ${name}`}>
      <span className="avatar" aria-hidden="true">{status.username?.trim() ? initials(name) : "•"}</span><b>{name}</b>
    </Link>;
  }
  return <>
    <Link to="/profile" className="user-card" aria-label="Profile: Guest"><span className="avatar guest" aria-hidden="true">?</span><b>Guest</b></Link>
    {on && status === null && <SignInButton className="room-button sign-in-button" />}
  </>;
}

/**
 * The logo leads home. Game pages insert their name and tabs before the account controls.
 */
export function TopBar({ children }: { children?: ReactNode }) {
  const pathname = useRouterState({ select: (st) => st.location.pathname });
  const gameOpen = useGame((st) => !onlineTable(st) && (!!st.snapshot || !!st.handover));
  return <nav aria-label="Main" className="main-nav top-bar flex items-center">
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
  </nav>;
}
