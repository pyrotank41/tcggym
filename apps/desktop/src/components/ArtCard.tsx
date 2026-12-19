import { ArtLibrary } from "./ArtLibrary.tsx";
import { useEffect, useRef, useState } from "react";
import { useArt, useVisiblePack, useServices, useSettings } from "../app/context.tsx";
import { Button, ErrorNote } from "./Ui.tsx";

/** The question before anything is downloaded. Focus goes to "Cancel" (the safe answer); Escape cancels; Tab stays inside. */
function ConfirmBox({ title, source, notice, folder, again, count, onYes, onNo }: { title: string; source: string; notice: string | null; folder: string; again: boolean; count: number; onYes: () => void; onNo: () => void }) {
  const no = useRef<HTMLButtonElement>(null);
  const yes = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    no.current?.focus();
  }, []);
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="art-confirm-title"
        className="w-full max-w-md rounded-xl border border-line bg-surface p-4 text-ink shadow-lg"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            onNo();
          } else if (e.key === "Tab") {
            const first = e.shiftKey ? yes.current : no.current;
            const last = e.shiftKey ? no.current : yes.current;
            if (document.activeElement === last) {
              e.preventDefault();
              first?.focus();
            }
          }
        }}
      >
        <h2 id="art-confirm-title" className="mb-2 text-lg font-semibold">
          {title}
        </h2>
        <p className="text-sm">
          About {count} pictures will be downloaded from <strong>{source}</strong> and saved on your computer in {folder ? <code className="break-all">{folder}</code> : "a card art folder inside the app's data folder"}.
          {again ? " Pictures that are already there will be replaced." : " Pictures you already have are left alone."}
        </p>
        {notice && <p className="mt-2 rounded bg-surface2 px-2 py-1.5 text-sm">{notice}</p>}
        <p className="mt-2 text-xs text-muted">Only the picture addresses are visited. Nothing else is sent, and nothing is uploaded.</p>
        <div className="mt-4 flex justify-end gap-2">
          <Button ref={no} onClick={onNo}>
            Cancel
          </Button>
          <Button ref={yes} kind="primary" onClick={onYes}>
            {again ? "Download again" : "Download"}
          </Button>
        </div>
      </div>
    </div>
  );
}

/** Game settings > Card art: get the pictures with one click (when the pack names a source), or use your own folder. */
export function ArtCard() {
  const { settings, platform, art } = useServices();
  const pack = useVisiblePack();
  const folder = useSettings((s) => s.artFolder);
  const kind = useArt((s) => s.kind);
  const progress = useArt((s) => s.progress);
  const outcome = useArt((s) => s.outcome);
  const error = useArt((s) => s.error);
  const local = useArt((s) => s.local);
  const [asking, setAsking] = useState<null | { again: boolean }>(null);
  const set = settings.getState().set;
  const source = pack?.art_source ?? null;
  const canGet = !!platform.art && !!source && !!pack;

  useEffect(() => {
    void art.getState().refresh(pack);
  }, [art, pack, folder]);

  const running = kind === "running";
  const pct = progress && progress.total > 0 ? Math.min(100, Math.round((progress.done / progress.total) * 100)) : 0;
  const go = (again: boolean) => {
    setAsking(null);
    if (pack) void art.getState().start(pack, { again });
  };
  const ready = outcome ? outcome.downloaded + outcome.skipped : 0;

  return (
    <details className="game-options" open={!!source || undefined}>
      <summary>Card art <span className="gym-sub">{platform.art?.library ? "Library and personal folder" : "Personal folder"}</span></summary>
      {platform.art?.library && <ArtLibrary />}
      {!platform.art ? (
        <p className="mb-2 text-sm text-muted">Getting card art needs the desktop app.</p>
      ) : !source ? platform.art.library ? null : (
        <p className="mb-2 text-sm text-muted">This game pack does not name a place to get card pictures from. You can use pictures of your own (see below).</p>
      ) : (
        <div className="mb-3">
          <p className="text-sm">
            Pictures from <strong>{source.title}</strong>
          </p>
          {source.notice && <p className="mt-1 text-sm text-muted">{source.notice}</p>}
          {local && <p className="mt-1 text-sm" data-testid="art-have">{local.present === 0 ? "No card pictures on this computer yet." : `${local.present} of ${local.total} card pictures are on this computer.`}</p>}
          <div className="mt-2 flex flex-wrap items-center gap-2">
            <Button kind="primary" disabled={!canGet || running} onClick={() => setAsking({ again: false })}>
              Get card art
            </Button>
            {local && local.present > 0 && (
              <Button disabled={running} onClick={() => setAsking({ again: true })}>
                Download again
              </Button>
            )}
          </div>
          {running && progress && (
            <div className="mt-3" aria-live="polite">
              <div role="progressbar" aria-label="Card art download" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} className="h-2 w-full overflow-hidden rounded bg-surface2">
                <div className="h-full bg-accent" style={{ width: `${pct}%` }} />
              </div>
              <div className="mt-1 flex flex-wrap items-center gap-3 text-sm">
                <span>
                  {progress.done} of {progress.total} done{progress.failed > 0 ? `, ${progress.failed} failed` : ""}
                </span>
                <Button onClick={() => void art.getState().cancel()}>Cancel</Button>
              </div>
            </div>
          )}
          {kind === "done" && outcome && (
            <div className="mt-3 text-sm" role="status">
              {outcome.cancelled ? (
                <p>
                  Stopped. {ready} of {outcome.total} card pictures are ready.
                </p>
              ) : (
                <p>
                  {ready} of {outcome.total} downloaded, {outcome.failed} failed.
                </p>
              )}
              {outcome.failed > 0 && (
                <>
                  {outcome.first_error && <p className="mt-1 text-muted">The first problem: {outcome.first_error}.</p>}
                  <Button className="mt-2" onClick={() => pack && void art.getState().start(pack)}>
                    Retry
                  </Button>
                </>
              )}
            </div>
          )}
          {kind === "error" && (
            <div className="mt-3 flex flex-col gap-2">
              <ErrorNote message={error} />
              <div>
                <Button onClick={() => pack && void art.getState().start(pack)}>Try again</Button>
              </div>
            </div>
          )}
        </div>
      )}
      <details open={!platform.art?.library || undefined} className="art-folder">
      <summary>Personal folder</summary>
      <div className={source && platform.art ? "border-t border-line pt-3" : ""}>
        <p className="mb-2 text-sm text-muted">
          {platform.art?.library ? "Personal folder overrides use files named by card ID. Missing images fall back to your library." : <>Or use your own pictures: files named like the card id (for example <code>TC-R01.png</code>) are read from a folder on your computer. They are never uploaded. Where a picture is missing, the game draws the card itself.</>}
        </p>
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <span className="rounded bg-surface2 px-2 py-1">{folder || "Installed card art"}</span>
          <Button
            disabled={!platform.native || running}
            title={platform.native ? "" : "Needs the desktop app"}
            onClick={async () => {
              const d = await platform.pickFolder("Choose your card art folder", "art");
              if (d) set({ artFolder: d });
            }}
          >
            Use my own folder
          </Button>
          {folder && (
            <Button disabled={running} onClick={() => set({ artFolder: "" })}>
              Clear
            </Button>
          )}
        </div>
      </div>
      </details>
      {asking && source && <ConfirmBox title={asking.again ? "Download the card art again?" : "Get the card art?"} source={source.title} notice={source.notice ?? null} folder={folder} again={asking.again} count={pack?.cards.length ?? 0} onYes={() => go(asking.again)} onNo={() => setAsking(null)} />}
    </details>
  );
}
