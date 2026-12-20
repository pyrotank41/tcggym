import { useEffect, useState } from "react";
import type { PreviewChannel } from "../stores/updates.ts";
import { useLibrary, useServices, useSettings } from "../app/context.tsx";
import { ErrorNote } from "./Ui.tsx";

const fallback = "Try this game's test formats before they're final. Never used for ranked.";

export function ReleaseNotes({ url }: { url?: string | null }) {
  const { platform } = useServices();
  const [failed, setFailed] = useState(false);
  if (!url || !platform.openLink) return null;
  return <> · <button className="release-link underline underline-offset-2" type="button"
    onClick={() => { setFailed(false); void platform.openLink!(url).catch(() => setFailed(true)); }}>Release notes</button>
    {failed && <span role="alert"> Couldn’t open release notes.</span>}</>;
}

export function BetaRulesSetting({ packId }: { packId: string }) {
  const online = useSettings(s => s.autoCheckUpdates);
  const [description, setDescription] = useState<{ notes: string; url: string | null } | null>(null);
  const { platform, library, updates } = useServices();
  const updater = platform.updater;
  const version = useLibrary(s => s.pack?.pack_version);
  const [channel, setChannel] = useState<PreviewChannel | null>(null);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState<boolean | null>(null);
  const busy = loading !== null;
  useEffect(() => {
    let live = true;
    updater?.previewCards?.().then(c => { if (live) setChannel(c); }, () => undefined);
    return () => { live = false; };
  }, [updater, version]);
  useEffect(() => {
    let live = true;
    setDescription(null);
    updater?.betaDescription?.(packId, online).then(notes => {
      if (live) setDescription(notes);
    }, () => undefined);
    return () => { live = false; };
  }, [updater, packId, online, version]);
  if (!updater?.previewCards) return null;
  const toggle = async (on: boolean) => {
    setLoading(on);
    setError(null);
    setReady(false);
    try {
      const next = await updater.previewCards!(on);
      setChannel(next);
      // On a first opt-in there is no cached beta. Read the catalog after the
      // download, even if the check found nothing new or we are offline.
      if (on) await updater.checkGames?.().catch(() => null);
      if (next.waiting || updates.getState().roomActive) {
        setChannel({ ...next, waiting: true });
        return;
      }
      const pack = await library.getState().refreshIncluded();
      if (!pack) return;
      const active = await updater.previewCards!();
      setChannel(active);
      if (on && !active.waiting) {
        if (pack.formats?.some(f => f.beta || f.allow_preview)) setReady(true);
        else setError("Beta rules aren’t available yet. Check your connection and try again.");
      }
    } catch (e) {
      setError(typeof e === "string" ? e : "Could not change Beta rules.");
    } finally {
      setLoading(null);
    }
  };
  return <div className="beta-rules">
    <label className="game-switch">
      <input type="checkbox" role="switch" disabled={!channel || busy} checked={!!channel?.beta} onChange={(e) => void toggle(e.target.checked)} />
      <span className="min-w-0 flex-1">Beta rules (test formats)</span>
    </label>
    <p className="gym-sub">{description?.notes.trim() || fallback}<ReleaseNotes url={description?.url} /></p>
    <details className="gym-sub">
      <summary>About Beta rules</summary>
      <p>Beta rules can change. Beta rooms and records stay separate from standard play.
        Turn off Beta rules to use the latest stable rules for new games. Saves and replays keep their own version.</p>
    </details>
    {channel?.version && <p className="gym-sub">Game version {channel.version}{channel.waiting ? ". The change applies after the current match." : ""}</p>}
    {busy && <p role="status" className="gym-sub">{loading ? "Loading beta rules…" : "Loading stable rules…"}</p>}
    {ready && <p role="status" className="gym-sub">Beta formats are ready to play.</p>}
    <ErrorNote message={error} />
    {error && channel?.beta && <button type="button" className="gym-sub underline" onClick={() => void toggle(true)}>Try again</button>}
  </div>;
}
