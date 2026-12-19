import { interrupted } from "../lib/recovery.ts";
import { Sheet } from "../components/Sheet.tsx";
import { listingParts, listingText } from "../lib/listing.ts";
import { reviewSave } from "../lib/matchTimer.ts";
import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useGame, useLibrary, usePackVisible, useServices } from "../app/context.tsx";
import { Button, ErrorNote, Page } from "../components/Ui.tsx";

/** The dock count, list and mode shortcuts all exclude the current recovery slot. */
export function useSavedGames() {
  const { library } = useServices();
  const visible = usePackVisible();
  const saves = useLibrary(s => s.saves);
  const active = useGame(s => !!s.handover || (!!s.snapshot && s.snapshot.status !== "over"));
  const current = active ? interrupted() : null;
  const [pending, setPending] = useState(true);
  useEffect(() => {
    void library.getState().refresh().then(() => setPending(false));
  }, [library]);
  return { saves: saves.filter(save => save.id !== current && visible(save.pack_id)), active, pending };
}

export function ResumeGame({ id, active, compact = false }: { id: string; active: boolean; compact?: boolean }) {
  const { game } = useServices();
  const busy = useGame(s => s.busy);
  const nav = useNavigate();
  const resume = async () => {
    if (await game.getState().resume(id)) void nav({ to: "/game" });
  };
  return compact
    ? <button type="button" className="play-continue-action" disabled={active || busy} onClick={resume}>Continue</button>
    : <Button disabled={active || busy} onClick={resume}>Resume</Button>;
}

export function SavedGames() {
  const { library, game } = useServices();
  const { saves, active, pending } = useSavedGames();
  const error = useGame(s => s.error);
  const listError = useLibrary(s => s.error);
  const busy = useGame(s => s.busy);
  const nav = useNavigate();
  const [deleting, setDeleting] = useState<string | null>(null);
  const target = saves.find(save => save.id === deleting);
  return (
    <Page title="Saved games" actions={<Button onClick={() => nav({ to: "/" })}>Home</Button>}>
      <ErrorNote message={listError} onClose={library.getState().clearError} />
      <ErrorNote message={error} onClose={game.getState().clearError} />
      {active && saves.length > 0 && <p className="gym-sub">Leave your current game to resume another one.</p>}
      {!saves.length && !listError && <p role="status" className="text-muted">{pending ? "Finding saved games…" : "No saved games yet."}</p>}
      {saves.length > 0 && <ul className="saved-list">
        {saves.map((save) => {
          const parts = listingParts(save);
          const title = parts.slice(0, 2).join(" · ") || "Saved match";
          return <li key={save.id} className="saved-row">
            <span className="min-w-0 flex-1 wrap-anywhere">
              <strong>{title}</strong>
              <small>{[save.id.startsWith("auto-hub-") && "Autosave", reviewSave(save.id, save.pack_id) && "Undo enabled",
                ...parts.slice(2)].filter(Boolean).join(" · ")}</small>
            </span>
            <ResumeGame id={save.id} active={active} />
            <Button disabled={busy} onClick={() => setDeleting(save.id)} aria-label={`Delete ${listingText(save)}`}>Delete</Button>
          </li>;
        })}
      </ul>}
      {target && <Sheet title="Delete saved game?" onClose={() => setDeleting(null)} actions={<>
        <Button onClick={() => setDeleting(null)}>Cancel</Button>
        <Button kind="danger" disabled={busy} onClick={() => {
          setDeleting(null);
          void library.getState().deleteSave(target.id);
        }}>Delete saved game</Button>
      </>}>
        <p className="wrap-anywhere">{listingText(target)}</p>
        <p className="mt-2 text-muted">This can’t be undone.</p>
      </Sheet>}
    </Page>
  );
}
