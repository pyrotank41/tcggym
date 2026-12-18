import { useNavigate } from "@tanstack/react-router";
import { useAccount, useServices } from "../app/context.tsx";
import { ComingSoon } from "../components/ComingSoon.tsx";
import { SignInButton, useAccountsOn } from "../components/TopBar.tsx";
import { Button, Card, Page } from "../components/Ui.tsx";
import { initials } from "../stores/account.ts";

/** Profile, from the user card: who you are to other players. Guests see a sign-in card. */
export function Profile() {
  const { platform } = useServices();
  const on = useAccountsOn();
  const status = useAccount((s) => s.status);
  const nav = useNavigate();
  const name = status?.username?.trim();
  const signOut = async () => {
    await platform.account?.({ type: "sign_out" }).catch(() => {});
  };
  return <Page title="Profile" actions={<Button onClick={() => nav({ to: "/" })}>Home</Button>}>
    {!on ? <Card><p className="text-muted">Accounts need the TCGgym app. You can play as a guest here.</p></Card> :
      !status ? <Card title="Play as a guest">
        <p className="mb-3 text-sm text-muted">Guests play offline against the computer or a friend on this computer. Sign in to play online, get card pictures and keep your bounty.</p>
        {status === null ? <SignInButton className="room-button rounded-md bg-accent px-3.5 py-2 text-sm font-semibold text-accent-ink" label="Sign in with Discord" /> :
          <p role="status" className="text-sm text-muted">Checking your account…</p>}
      </Card> :
      <Card>
        <div className="profile-head">
          <span className="profile-avatar" aria-hidden="true">{name ? initials(name) : "•"}</span>
          <ComingSoon inline label="Change picture: coming soon"><span>Change picture</span></ComingSoon>
        </div>
        <dl className="profile-fields">
          <dt>Username</dt>
          <dd>{name ?? "Not set"}<small className="block text-muted">Your Discord username. Other players will see it.</small></dd>
          <dt>Name</dt>
          <dd><ComingSoon inline label="Coming soon" /></dd>
          <dt>Email</dt>
          <dd>{status.email ?? "—"}<small className="block text-muted">From Discord. Only you see it.</small></dd>
          <dt>Online play</dt>
          <dd>{status.blocked ? "This account can't play online." : !status.accepted ? <SignInButton className="underline" label="Agree to the terms to play online" /> : status.online ? "On" : "Not available right now"}</dd>
        </dl>
        <div className="mt-4 flex flex-wrap gap-2">
          <ComingSoon inline label="Save: coming soon"><span>Save</span></ComingSoon>
          <Button onClick={() => void signOut()}>Sign out</Button>
          <ComingSoon inline label="Delete account: coming soon"><span>Delete account</span></ComingSoon>
        </div>
      </Card>}
  </Page>;
}
