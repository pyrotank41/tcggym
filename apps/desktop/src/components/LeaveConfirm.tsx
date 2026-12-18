import { useNavigate } from "@tanstack/react-router";
import { useGame, useServices } from "../app/context.tsx";
import { Button } from "./Ui.tsx";

/** Asks before a table is left only when the position could not be stored and leaving would lose progress. */
export function LeaveConfirm() {
  const { game } = useServices();
  const open = useGame((s) => s.confirmLeave);
  const failed = useGame((s) => s.autosave === "failed");
  const to = useGame((s) => (!s.snapshot || s.snapshot.hub || s.snapshot.online ? "/hub" : "/"));
  const nav = useNavigate();
  if (!open) return null;
  return (
    <dialog open aria-label="Leave without saving?" className="fixed inset-0 z-50 m-auto w-[min(440px,92vw)] rounded-xl border-2 border-accent bg-surface p-4 text-ink shadow-lg">
      <h2 className="font-semibold">Leave without saving?</h2>
      <p className="mt-1 text-sm text-muted">
        {failed ? "This game could not be saved automatically." : "This game cannot be saved automatically here."} If you leave now, the moves since your last
        save are lost. You can keep playing and use Save game first.
      </p>
      <div className="mt-3 flex flex-wrap gap-2">
        <Button autoFocus onClick={() => game.getState().dismissLeave()}>Keep playing</Button>
        <Button kind="danger" onClick={async () => { await game.getState().leave(); void nav({ to }); }}>Leave without saving</Button>
      </div>
    </dialog>
  );
}
