import gamePin from "../../../../crates/tcggym-app/onepiece.json";
import { Link } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import type { PreviewChannel } from "../stores/updates.ts";
import { useArt, useGame, useServices, useSettings, useUpdates } from "../app/context.tsx";
import { Button, Card, ErrorNote } from "./Ui.tsx";

function megabytes(n: number) {
  return `${(n / 1_048_576).toFixed(1)} MB`;
}

/** "Beta rules (test formats)": follow the beta rules, which add test formats (for example event variants) and officially revealed
 * cards that are not released yet. The stored choice is the same as before (the rules channel). */
function PreviewCardsSetting() {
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
  return <div className="flex flex-col gap-1">
    <label className="flex items-center gap-2">
      <input type="checkbox" disabled={!channel || busy} checked={!!channel?.beta} onChange={(e) => void toggle(e.target.checked)} />
      <span className="min-w-0 flex-1">Beta rules (test formats)</span>
    </label>
    <p className="text-sm text-muted">Adds test formats such as Red Bull Double DON!! (beta) to casual games. Never used for ranked.</p>
    <p className="text-sm text-muted">
      Also adds One Piece cards the publisher has officially revealed but not released yet, with a Preview format to play them.
      Text and rules support may change. Preview cards are never legal in Standard or Extra Regulation.
      Turn it off to return new games to the latest official rules. Saved games and replays keep their own version.
    </p>
    {channel?.version && <p className="text-sm text-muted">One Piece game version {channel.version}{channel.waiting ? ". The change applies after the current match." : ""}</p>}
    {note && <p className="text-sm text-muted">{note}</p>}
    <ErrorNote message={error} />
  </div>;
}

/** Settings card for app updates. */
export function UpdatesCard() {
  const { platform, updates } = useServices();
  const status = useUpdates((s) => s.status);
  const version = useUpdates((s) => s.version);
  const info = useUpdates((s) => s.info);
  const downloaded = useUpdates((s) => s.downloaded);
  const total = useUpdates((s) => s.total);
  const error = useUpdates((s) => s.error);
  const server = useSettings((s) => s.updateServer);
  const auto = useSettings((s) => s.autoCheckUpdates);
  const install = useSettings((s) => s.autoInstallUpdates);
  const advanced = useSettings((s) => s.advanced);
  const matchOpen = useGame(s => !!s.handover || (!!s.snapshot && s.snapshot.status !== "over"));
  const roomActive = useUpdates(s => s.roomActive);
  const gameActive = useGame(s => s.busy) || matchOpen || roomActive;
  const artBusy = useArt((s) => s.kind === "running");
  const { settings } = useServices();
  const set = settings.getState().set;
  const st = updates.getState();

  useEffect(() => {
    void updates.getState().loadVersion();
  }, [updates]);

  if (!platform.updater) {
    return (
      <Card title="App updates">
        <p className="text-sm text-muted">Updates are only in the installed app.</p>
      </Card>
    );
  }

  const busy = ["checking", "downloading", "applying", "staged"].includes(status);
  const pct = total ? Math.min(100, Math.round((downloaded / total) * 100)) : null;
  return (
    <Card title="App updates">
      <p className="mb-2 text-sm">
        Current version <strong>{version ?? "..."}</strong> <span className="beta-chip beta-chip-light">Beta</span>
      </p>
      <p className="mb-2 text-xs text-muted">TCGgym is in beta: things may change, and we'd love to hear what breaks.</p>
      <ErrorNote message={status === "error" ? error : null} />
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={() => void st.check()} disabled={busy || status === "ready"}>
          {status === "checking" ? "Checking..." : "Check for updates"}
        </Button>
        {status === "available" && info && (
          <Button kind="primary" onClick={() => void st.download()}>
            Update to {info.version}
          </Button>
        )}
        {matchOpen && (status === "staged" || status === "downloading" || status === "ready") &&
          <Link to="/game" className="room-button rounded-md bg-accent px-3.5 py-2 text-sm font-semibold text-accent-ink">Return to match</Link>}
        {status === "staged" && !matchOpen && (
          <Button kind="primary" disabled={gameActive || artBusy} onClick={() => void st.apply()}>Apply update</Button>
        )}
        {status === "ready" && (
          <Button kind="primary" disabled={gameActive || artBusy} onClick={() => void st.restart()}>
            Restart to finish
          </Button>
        )}
      </div>
      {status === "staged" && <p className="mt-2 text-sm text-muted">{matchOpen
        ? "Update downloaded. Keep playing. It can install after the match when you return to Home or Game hub."
        : artBusy ? "Waiting for card images." : "Download complete."}</p>}
      {status === "current" && <p className="mt-2 text-sm text-muted">You are on the newest version.</p>}
      {(status === "available" || status === "downloading" || status === "ready") && info && (
        <div className="mt-3 text-sm">
          <p className="font-medium">Version {info.version}{info.date ? ` (${info.date})` : ""}</p>
          {info.notes && <p className="mt-1 whitespace-pre-wrap text-muted">{info.notes}</p>}
        </div>
      )}
      {status === "downloading" && (
        <div className="mt-3">
          <div role="progressbar" aria-label="Update download" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct ?? undefined} className="h-2 w-full overflow-hidden rounded bg-surface2">
            <div className="h-full bg-accent" style={{ width: `${pct ?? 5}%` }} />
          </div>
          <p className="mt-1 text-xs text-muted">{total ? `${megabytes(downloaded)} of ${megabytes(total)}` : `${megabytes(downloaded)} downloaded`}</p>
        </div>
      )}
      {status === "ready" && (
        <p className="mt-2 text-sm text-muted">
          The new version is installed. {gameActive ? "Finish your match before restarting." : "Restart when you’re ready."}
        </p>
      )}
      <div className="mt-4 flex flex-col gap-2 border-t border-line pt-3 text-sm">
        {!gamePin.feed.startsWith("https://") && <p className="text-muted">One Piece updates are not available yet. You can play offline with the included rules.</p>}
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={auto} onChange={(e) => set({ autoCheckUpdates: e.target.checked })} />
          {/* A text item that can shrink keeps a long label beside its box when the label wraps. */}
          <span className="min-w-0 flex-1">Look for updates on launch and every 10 minutes for the app, daily for games</span>
        </label>
        <label className="flex items-center gap-2">
          <input type="checkbox" disabled={!auto} checked={auto && install} onChange={(e) => set({ autoInstallUpdates: e.target.checked })} />
          <span className="min-w-0 flex-1">Install automatically between matches</span>
        </label>
        <p className="text-sm text-muted">{auto && install
          ? "Updates download while you play. At Home or in the game hub, the interface refreshes in place. Engine updates reopen the app automatically."
          : "Choose when to update. Interface changes refresh in place. Engine updates need a restart."} Updates are signed. Your games and saves stay on this computer.</p>
        <PreviewCardsSetting />
        {/* Only for developers and testers: players never see a server address. */}
        {advanced && <details className="mt-1">
        <summary>Update source</summary>
        <label className="mt-2 flex flex-wrap items-center gap-2">
          Update server
          <input
            disabled={busy || status === "ready"}
            className="w-full min-w-0 flex-auto rounded-md border border-line bg-surface px-2 py-1.5"
            value={server}
            onChange={(e) => {
              set({ updateServer: e.target.value });
              updates.setState({ status: "idle", info: null, error: null, startupOffer: false });
            }}
            aria-label="Update server"
            spellCheck={false}
          />
        </label>
        </details>}
      </div>
    </Card>
  );
}
