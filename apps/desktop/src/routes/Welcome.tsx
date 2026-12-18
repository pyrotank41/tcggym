import { useCallback, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { SignInSheet } from "../components/SignInSheet.tsx";
import { Button } from "../components/Ui.tsx";
import { markWelcomeSeen } from "../lib/welcome.ts";

/** First launch, with no top bar: sign in with Discord or play as a guest. Shown once. */
export function Welcome() {
  const nav = useNavigate();
  const [signIn, setSignIn] = useState(false);
  const go = useCallback(() => { markWelcomeSeen(); void nav({ to: "/", replace: true }); }, [nav]);
  const closed = useCallback((signedIn: boolean) => { setSignIn(false); if (signedIn) go(); }, [go]);
  return <main className="welcome-page">
    <svg className="welcome-mark" width="64" height="62" viewBox="0 0 34 34" aria-hidden="true">
      <rect x="3" y="6" width="18" height="24" rx="3" fill="#ed92cc" transform="rotate(-14 12 18)" />
      <rect x="11" y="4" width="19" height="26" rx="3" fill="#b6a2ff" stroke="#201932" strokeWidth="2" transform="rotate(9 21 17)" />
      <path d="M21 8Q21 16 28 17Q21 17 20 25Q20 17 13 16Q20 16 21 8" fill="#201932" />
    </svg>
    <h1>Welcome to <span>TCGgym</span></h1>
    <div className="welcome-actions">
      <Button kind="primary" className="discord-button" onClick={() => setSignIn(true)}>Sign in with Discord</Button>
      <Button onClick={go}>Play as a guest</Button>
    </div>
    <p className="text-muted">Guests can play offline against the computer or a friend on this computer. Signing in adds online play, card pictures and your bounty. You can sign in later.</p>
    {signIn && <SignInSheet onClose={closed} />}
  </main>;
}
