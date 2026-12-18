import { interrupted } from "../lib/recovery.ts";
import { listingText } from "../lib/listing.ts";
import { reviewSave } from "../lib/matchTimer.ts";
import { useEffect } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useGame, useLibrary, useServices } from "../app/context.tsx";
import { Button, Card, ErrorNote } from "../components/Ui.tsx";

export function SavedGames({ packId }: { packId?: string }) {
  const { library, game } = useServices();
  const saves = useLibrary((s) => s.saves);
  const error = useGame((s) => s.error);
  const busy = useGame((s) => s.busy);
  const nav = useNavigate();
  useEffect(() => { void library.getState().refresh(); }, [library]);
  const active = useGame(s => !!s.handover || (!!s.snapshot && s.snapshot.status !== "over"));
  const current = active ? interrupted() : null;
  const shown = saves.filter(s => s.id !== current && (!packId || s.pack_id === packId));
  if (!shown.length) return error ? <ErrorNote message={error} onClose={game.getState().clearError} /> : null;
  return (
    <Card title="Saved games">
      <ErrorNote message={error} onClose={game.getState().clearError} />
      <ul className="flex flex-col gap-2">
        {shown.map((save) => (
          <li key={save.id} className="flex flex-wrap items-center gap-2 text-sm">
            <span className="min-w-0 flex-1 wrap-anywhere">{save.id.startsWith("auto-hub-") && "Autosave · "}{reviewSave(save.id, save.pack_id) && "Undo enabled · "}{listingText(save)}</span>
            <Button disabled={active || busy} onClick={async () => { if (await game.getState().resume(save.id)) void nav({ to: "/game" }); }}>Resume</Button>
            <Button disabled={busy} onClick={() => library.getState().deleteSave(save.id)} aria-label={`Delete ${listingText(save)}`}>Delete</Button>
          </li>
        ))}
      </ul>
    </Card>
  );
}
