import { useNavigate, useRouter } from "@tanstack/react-router";
import { useAccount, useServices } from "../app/context.tsx";
import { ComingSoon } from "../components/ComingSoon.tsx";
import { RetryAccount, SignInButton, useAccountsOn } from "../components/TopBar.tsx";
import { Button, Card } from "../components/Ui.tsx";
import { initials } from "../stores/account.ts";

/** Profile, from the user card: who you are to other players. Guests see a sign-in card. */
export function Profile() {
  const { platform } = useServices();
  const on = useAccountsOn();
  const failed = useAccount((s) => s.checkFailed);
  const status = useAccount((s) => s.status);
  const nav = useNavigate();
  const router = useRouter();
  const name = status?.username?.trim();
  const signOut = async () => {
    await platform.account?.({ type: "sign_out" }).catch(() => {});
  };
  return <main className="gym-page profile-page">
    <button className="gym-back" onClick={() => router.history.canGoBack() ? router.history.back() : void nav({ to: "/" })}>← Back</button>
    {!on ? <Card><p className="text-muted">Accounts need the TCGgym app. You can play as a guest here.</p></Card> :
      !status ? <Card title="You’re playing as a guest">
        <p className="mb-3 gym-sub">Sign in to play online and get card pictures.</p>
        {status === null ? <SignInButton className="room-button discord-button" discord /> :
          failed ? <>
            <p role="alert">We couldn’t check your account. You can still play offline.</p>
            <RetryAccount label="Try again" className="room-button discord-button" />
          </> : <p role="status" className="text-sm text-muted">Checking your account…</p>}
      </Card> :
      <section className="gym-panel profile-layout">
        <div className="profile-head">
          <span className="profile-avatar" aria-hidden="true">{name ? initials(name) : "•"}</span>
          <span className="gym-sub">Change picture</span><ComingSoon inline />
        </div>
        <div>
          <h1>Your profile</h1>
          <dl className="profile-fields">
            <dt>Username · from Discord, shown to other players</dt>
            <dd>{name ?? "Not set"}</dd>
            <dt>Name · optional</dt>
            <dd><ComingSoon inline label="Coming soon" /></dd>
            <dt>Email · from Discord, only you see it</dt>
            <dd>{status.email ?? "—"}</dd>
            <dt>Online play</dt>
            <dd>{status.blocked ? "This account can't play online." : !status.accepted ? <SignInButton className="underline" label="Agree to the terms to play online" /> : status.online ? "On" : "Not available right now"}</dd>
          </dl>
          <div className="profile-actions">
            <button className="room-button bg-surface" disabled>Save · Coming soon</button>
            <Button onClick={() => void signOut()}>Sign out</Button>
            <ComingSoon inline className="ml-auto" label="Delete account: coming soon" />
          </div>
        </div>
      </section>}
  </main>;
}
