import { useCallback, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { BrandMark } from "../components/BrandMark.tsx";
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
    <BrandMark large />
    <h1>Welcome to TCG<span>gym</span></h1>
    <p className="text-muted">A free practice table for trading card games.</p>
    <div className="welcome-actions">
      <Button kind="primary" className="discord-button" onClick={() => setSignIn(true)}>Sign in with Discord</Button>
      <Button onClick={go}>Play as a guest</Button>
    </div>
    <p className="text-muted">Play offline against the computer or a friend as a guest. Sign in now or later for online play and card pictures.</p>
    {signIn && <SignInSheet startDiscord onClose={closed} />}
  </main>;
}
