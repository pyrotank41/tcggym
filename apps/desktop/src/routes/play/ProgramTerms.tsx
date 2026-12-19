import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useAccount, useServices } from "../../app/context.tsx";
import { Sheet } from "../../components/Sheet.tsx";
import { Button } from "../../components/Ui.tsx";
import { listedProgramPage } from "../../lib/links.ts";
import type { Program } from "./usePrograms.ts";

export function useProgramTerms(program: Program | undefined) {
  const player = useAccount(s => s.status?.public_id);
  const [asking, setAsking] = useState(false);
  const accepted = useRef<string | null>(null);
  const key = `tcggym.programTerms.${player}.${program?.id}`;
  // An empty value records agreement to a listing without a terms page.
  const terms = program?.terms_url ?? "";
  // Keep retries in this lobby working even when local storage is disabled.
  const current = JSON.stringify([key, terms, program?.maker]);
  function check() {
    if (accepted.current === current) return true;
    try {
      if (program?.maker && localStorage.getItem(key) === terms) return true;
    } catch { /* Ask again when storage is unavailable. */ }
    setAsking(true);
    return false;
  }
  function dialog(play: () => void) {
    if (!asking || !program) return null;
    const cancel = () => setAsking(false);
    return <ProgramTerms program={program} cancel={cancel} agree={() => {
      accepted.current = current;
      // An unlisted ID in Advanced cannot accept a future directory entry's terms.
      if (program.maker) {
        try { localStorage.setItem(key, terms); } catch { /* This lobby only. */ }
      }
      cancel();
      play();
    }} />;
  }
  return { check, dialog };
}

function ProgramTerms({ program, cancel, agree }: { program: Program; cancel(): void; agree(): void }) {
  const { platform } = useServices();
  const [failed, setFailed] = useState(false);
  const { id, name, maker, terms_url } = program;
  return createPortal(<Sheet title={`Play ${name}`} onClose={cancel} className="break-words"
    actions={<>
      <Button onClick={cancel}>Not now</Button>
      <Button kind="primary" onClick={agree}>Agree and play</Button>
    </>}>
    <p>{maker && <>{name} is an app made by {maker}. To play it, you agree to {maker}'s terms. </>}During the game, TCGgym never shares anything an opponent isn't allowed to see. The complete game is shared with {name} only when it ends.</p>
    {terms_url && platform.openProgramLink && listedProgramPage(terms_url, program.link_domains) &&
      <button type="button" role="link" className="text-accent underline underline-offset-2"
        onClick={() => void platform.openProgramLink!(id, terms_url).catch(() => setFailed(true))}>Read the terms</button>}
    {failed && <p className="gym-sub" role="status">Couldn't open the link.</p>}
  </Sheet>, document.body);
}
