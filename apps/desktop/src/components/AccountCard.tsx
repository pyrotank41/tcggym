import { OnePieceCards, cardAccess } from "./OnePieceCards.tsx";
import { useEffect, useRef, useState } from "react";
import { Button, Card, ErrorNote } from "./Ui.tsx";

/**
 * The signed-in account. `username` (the Discord username, unique, read-only: the name the app shows) and
 * `email` are the player's own, for Profile. Either may be missing (an email-code account has no username).
 */
export type AccountStatus = { public_id: string; accepted: boolean; invited: boolean; blocked?: boolean; online: boolean; one_piece: boolean; card_notice?: boolean; community_stats: boolean; username?: string | null; email?: string | null };
type Status = AccountStatus;
type Action =
  | { type: "status" | "discord" | "cancel" | "sign_out" }
  | { type: "email"; email: string }
  | { type: "verify"; email: string; code: string }
  | { type: "community_stats"; enabled: boolean }
  | { type: "card_notice"; notice: string; confirmed: boolean }
  | { type: "accept"; terms: string; privacy: string; confirmed: boolean };
export type Account = (action: Action) => Promise<Status | null>;
type Methods = { email: boolean; discord: boolean };
export type SignInMethods = () => Promise<Methods>;
// A failed check must never lock anyone out.
const everyMethod: Methods = { email: true, discord: true };
// Only an explicit `false` hides a method.
const read = (m: unknown): Methods => {
  const o = (m && typeof m === "object" ? m : {}) as Partial<Record<keyof Methods, unknown>>;
  return { email: o.email !== false, discord: o.discord !== false };
};

/** The agreement shown before online play (also in the sign-in popup). */
export const TERMS_VERSIONS = { terms: "terms-draft-1", privacy: "privacy-draft-1" };
const versions = TERMS_VERSIONS;
const input = "rounded-md border border-line bg-surface px-2 py-1.5";

/** `email`: also offer email-code sign-in (developer account controls only; players sign in with Discord). */
export function AccountCard({ account, methods, email: emailSignIn = false }: { account: Account; methods?: SignInMethods; email?: boolean }) {
  const [status, setStatus] = useState<Status | null>();
  const [busy, setBusy] = useState<Action["type"] | null>("status");
  const [error, setError] = useState<string | null>(null);
  const [email, setEmail] = useState("");
  const [sent, setSent] = useState(false);
  const [code, setCode] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const only = (m: Methods): Methods => emailSignIn ? m : { ...m, email: false };
  const [ways, setWays] = useState<Methods | undefined>(methods ? undefined : only(everyMethod));
  const browser = useRef(false);

  useEffect(() => {
    let active = true;
    if (methods) methods().then(m => { if (active) setWays(only(read(m))); }, () => { if (active) setWays(only(everyMethod)); });
    return () => { active = false; };
  }, [methods]);

  useEffect(() => {
    let active = true;
    account({ type: "status" }).then(s => {
      if (active) setStatus(s);
    }, message => {
      if (active) setError(String(message));
    }).finally(() => { if (active) setBusy(null); });
    return () => {
      active = false;
      if (browser.current) void account({ type: "cancel" }).catch(() => {});
    };
  }, [account]);

  async function run(action: Action) {
    setError(null);
    setBusy(action.type);
    browser.current = action.type === "discord";
    try {
      const next = await account(action);
      setStatus(next);
      setSent(action.type === "email");
      if (action.type !== "email") setEmail("");
      if (action.type !== "community_stats") setConfirmed(false);
    } catch (message) {
      setError(String(message));
      // The session may already have changed even if the status check failed.
      if (action.type !== "email" && action.type !== "verify" && action.type !== "discord") setStatus(undefined);
      // A sign-in can fail because its method was just switched off; show what is on now.
      else if (methods) await methods().then(read).then(only).then(m => {
        setWays(m);
        if (!m.email) { setSent(false); setEmail(""); }
      }, () => {});
    } finally {
      browser.current = false;
      setCode("");
      setBusy(null);
    }
  }

  return <Card title="TCGgym account">
    <div className="flex flex-col gap-3 text-sm">
      <ErrorNote message={error} />
      <OnePieceCards access={busy ? "unknown" : cardAccess(status)} noticed={status?.card_notice} />
      {(busy || (status === null && !ways)) && <p role="status">{busy === "discord" ? "Continue in your browser, then return here." : "Checking your account…"}</p>}
      {busy === "discord" && <Button onClick={() => void account({ type: "cancel" }).catch(() => setError("Could not cancel sign-in."))}>Cancel</Button>}
      {status === null && !busy && ways && <>
        <p>{ways.email || ways.discord ? "Sign in or create an account. Offline play is always available." :
          "Sign-in is paused right now. Offline play still works."}</p>
        {ways.discord && <Button onClick={() => void run({ type: "discord" })}>Sign in with Discord</Button>}
        {emailSignIn && !ways.email && ways.discord && <p className="text-xs text-muted">Email sign-in is paused right now. Use Discord to sign in.</p>}
        {ways.email && <form className="flex flex-wrap items-end gap-2" autoComplete="off" onSubmit={e => {
          e.preventDefault();
          void run(sent ? { type: "verify", email, code } : { type: "email", email });
        }}>
          {sent ? <>
            <label className="flex flex-col gap-1">Code sent to {email}
              <input className={input} aria-label="Email code" inputMode="numeric" autoComplete="one-time-code" required pattern="[0-9]{6}" maxLength={6} value={code} onChange={e => setCode(e.target.value)} />
            </label>
            <Button kind="primary" type="submit">Sign in</Button>
            <Button onClick={() => { setSent(false); setCode(""); setError(null); }}>Start over</Button>
          </> : <>
            <label className="flex flex-col gap-1">Email
              <input className={input} type="email" required value={email} onChange={e => setEmail(e.target.value)} />
            </label>
            <Button type="submit">Send code</Button>
          </>}
        </form>}
      </>}
      {status && <>
        <p className="break-all">Signed in · Player ID <code>{status.public_id}</code></p>
        <label className="flex items-center gap-2">
          <input type="checkbox" disabled={!!busy} checked={status.community_stats}
            onChange={e => void run({ type: "community_stats", enabled: e.target.checked })} />
          Include my games against people in anonymous community statistics
        </label>
        <p className="text-xs text-muted">Turning this off removes past games from community statistics. Turning it back on includes only new games. Your own history stays available.</p>
        {!status.accepted ? <>
          <h3 className="font-semibold">Before you go online</h3>
          <p>Play fairly and respect other players. We use Supabase to keep your sign-in details and agreement record. Other players see only your player ID.</p>
          <p className="text-xs text-muted">Draft agreement · {versions.terms} · {versions.privacy}</p>
          <label className="flex items-center gap-2">
            <input type="checkbox" required disabled={!!busy} checked={confirmed} onChange={e => setConfirmed(e.target.checked)} />
            I am 13 or older and agree to the terms and privacy policy.
          </label>
          <Button kind="primary" disabled={!confirmed || !!busy} onClick={() => void run({ type: "accept", ...versions, confirmed })}>Accept and continue</Button>
        </> : <p>{status.online ? "Online access enabled." : status.blocked ?
          "This account can't play online. Write to contact@tcggym.org if you think this is a mistake." :
          "Online play isn't available right now. Use Refresh account to check again."}{status.one_piece && " One Piece card pictures available."}</p>}
      </>}
      {!busy && (status !== null || error) && <div className="flex flex-wrap gap-2">
        <Button onClick={() => void run({ type: "status" })}>Refresh account</Button>
        <Button onClick={() => void run({ type: "sign_out" })}>Sign out</Button>
      </div>}
    </div>
  </Card>;
}
