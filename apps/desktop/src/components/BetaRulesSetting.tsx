import gamePin from "../../../../crates/tcggym-app/onepiece.json";
import { useEffect, useState } from "react";
import type { PreviewChannel } from "../stores/updates.ts";
import { useServices } from "../app/context.tsx";
import { ErrorNote } from "./Ui.tsx";

/** "Beta rules (test formats)": follow the beta rules, which add test formats (for example event variants) and officially revealed
 * cards that are not released yet. The stored choice is the same as before (the rules channel). */
export function BetaRulesSetting() {
  const { platform, library } = useServices();
  const updater = platform.updater;
  const [channel, setChannel] = useState<PreviewChannel | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    updater?.previewCards?.().then(c => { if (live) setChannel(c); }, () => undefined);
    return () => { live = false; };
  }, [updater]);
  if (!gamePin.feed.startsWith("https://")) return <p className="gym-sub">One Piece updates are not available yet. You can play offline with the included rules.</p>;
  if (!updater?.previewCards) return null;
  const toggle = async (on: boolean) => {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      const next = await updater.previewCards!(on);
      setChannel(next);
      if (!next.waiting) {
        library.setState(s => ({ gameRevision: s.gameRevision + 1 }));
        if (library.getState().pack?.pack_id === "onepiece-ruleset") await library.getState().loadIncluded();
      }
      if (on && updater.checkGames) {
        const found = await updater.checkGames().catch(() => null);
        if (found) setNote(found + ". It applies at your next game.");
      }
    } catch (e) {
      setError(typeof e === "string" ? e : "Could not change Beta rules.");
    } finally {
      setBusy(false);
    }
  };
  return <div className="beta-rules">
    <label className="game-switch">
      <input type="checkbox" role="switch" disabled={!channel || busy} checked={!!channel?.beta} onChange={(e) => void toggle(e.target.checked)} />
      <span className="min-w-0 flex-1">Beta rules (test formats)</span>
    </label>
    <p className="gym-sub">Adds Red Bull Double DON!! and Preview cards to casual games. Never used for ranked.</p>
    <details className="gym-sub">
      <summary>About Beta rules</summary>
      <p>Preview includes One Piece cards the publisher has officially revealed but not released yet.
        Text and rules support may change. Preview cards are never legal in Standard or Extra Regulation.
        Turn off Beta rules to return new games to the latest official rules. Saved games and replays keep their own version.</p>
    </details>
    {channel?.version && <p className="gym-sub">One Piece game version {channel.version}{channel.waiting ? ". The change applies after the current match." : ""}</p>}
    {note && <p className="gym-sub">{note}</p>}
    <ErrorNote message={error} />
  </div>;
}
