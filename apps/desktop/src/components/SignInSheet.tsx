import { useEffect, useRef, useState } from "react";
import { useAccount, useServices } from "../app/context.tsx";
import { TERMS_VERSIONS } from "./AccountCard.tsx";
import { Sheet } from "./Sheet.tsx";
import { Button, ErrorNote } from "./Ui.tsx";

/**
 * Sign in with Discord, then the agreement step that online play needs. Closes by itself once the
 * account is signed in and has agreed; a blocked account sees why.
 */
export function SignInSheet({ onClose, reason = "Sign in with Discord to play online and add card pictures. You can still play offline as a guest." }: {
  onClose: (signedIn: boolean) => void;
  reason?: string;
}) {
  const { platform } = useServices();
  const status = useAccount((s) => s.status);
  const [busy, setBusy] = useState<"discord" | "accept" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const waiting = useRef(false);
  const account = platform.account;

  // Leaving mid-sign-in stops the browser wait.
  useEffect(() => () => { if (waiting.current) void account?.({ type: "cancel" }).catch(() => {}); }, [account]);
  useEffect(() => { if (status?.accepted && !status.blocked) onClose(true); }, [status, onClose]);

  const run = async (action: "discord" | "accept") => {
    if (!account) return;
    setError(null);
    setBusy(action);
    waiting.current = action === "discord";
    try {
      await account(action === "discord" ? { type: "discord" } : { type: "accept", ...TERMS_VERSIONS, confirmed });
    } catch (e) {
      setError(String(e));
    } finally {
      waiting.current = false;
      setBusy(null);
    }
  };

  const close = () => onClose(!!status?.accepted);
  return <Sheet className="sign-in-sheet" title={status ? "Before you go online" : "Sign in"} onClose={close}>
    <div className="flex flex-col gap-3">
      <ErrorNote message={error} />
      {!account ? <p>Accounts need the TCGgym app.</p> : !status ? <>
        <p className="gym-sub">{reason}</p>
        {busy === "discord" ? <>
          <p role="status">Continue in your browser, then come back here.</p>
          <Button onClick={() => void account({ type: "cancel" }).catch(() => setError("Couldn't cancel sign-in."))}>Cancel</Button>
        </> : <Button kind="primary" className="discord-button" onClick={() => void run("discord")}>Sign in with Discord</Button>}
        <button className="sheet-cancel" onClick={close}>Not now</button>
      </> : status.blocked ? <p>This account can't play online. Write to contact@tcggym.org if you think this is a mistake.</p> : <>
        <p>Play fairly and respect other players. We use Supabase to keep your sign-in details and agreement record.</p>
        <p className="gym-sub">Draft agreement · {TERMS_VERSIONS.terms} · {TERMS_VERSIONS.privacy}</p>
        <label className="agreement-check">
          <input type="checkbox" disabled={!!busy} checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} />
          I am 13 or older and agree to the terms and privacy policy.
        </label>
        <div className="flex flex-wrap gap-2">
          <Button kind="primary" disabled={!confirmed || !!busy} onClick={() => void run("accept")}>Accept and continue</Button>
          <Button onClick={close}>Not now</Button>
        </div>
      </>}
    </div>
  </Sheet>;
}
