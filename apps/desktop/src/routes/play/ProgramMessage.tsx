import { type ReactNode, useState } from "react";
import type { RoomStatus } from "@tcggym/engine-client";
import { useServices } from "../../app/context.tsx";
import { Button } from "../../components/Ui.tsx";
import type { Program } from "./usePrograms.ts";
import { listedProgramPage } from "../../lib/links.ts";
import { PlayStatus } from "./PlayStatus.tsx";

/** The native opener checks the same program's reviewed domains again. Never render supplied markup. */
export function ProgramMessage({ program, reply, children }: { program: Program; reply: RoomStatus["invite_status"]; children?: ReactNode }) {
  const { platform } = useServices();
  const [failed, setFailed] = useState(false);
  const fallback = reply?.state === "declined" && reply.reason === "not_invited" && program.action;
  const action = reply?.state === "declined" && reply.reason === "unsupported" ? undefined : reply?.action ?? (fallback ? { label: fallback.label, url: fallback.link } : undefined);
  const allowed = action && platform.openProgramLink && listedProgramPage(action.url, program.link_domains);
  if (!reply) return null;
  const inLine = reply.state === "queued";
  const position = inLine && reply.position && reply.position > 0 ? reply.position : undefined;
  return <div className="space-y-2">
    {inLine && <PlayStatus immediate className="program-queue">
      {position && <strong>#{position}</strong>}
      <div><b>{position ? "Your place in line" : "You’re in line"}</b>
        <p>{!position ? "Waiting for a position update" : position === 1 ? "You’re next" :
          position === 2 ? "1 player ahead of you" : (position - 1) + " players ahead of you"}</p>
      </div>
    </PlayStatus>}
    {(reply.message || allowed) && <p className="gym-sub">From {program.name}</p>}
    {reply.message && <p className="break-words" role="status">{reply.message}</p>}
    {(allowed || children) && <div className="flex flex-wrap gap-2">
      {allowed && <Button kind="primary" onClick={() => void platform.openProgramLink!(program.id, action.url)
        .catch(() => setFailed(true))}>{action.label}</Button>}
      {children}
    </div>}
    {failed && <p className="gym-sub" role="status">Couldn't open the link.</p>}
  </div>;
}
