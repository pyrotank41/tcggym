import { type ReactNode, useState } from "react";
import type { RoomStatus } from "@tcggym/engine-client";
import { useServices } from "../../app/context.tsx";
import { Button } from "../../components/Ui.tsx";
import type { Program } from "./usePrograms.ts";
import { listedProgramPage } from "../../lib/links.ts";

/** The native opener checks the same program's reviewed domains again. Never render supplied markup. */
export function ProgramMessage({ program, reply, children }: { program: Program; reply: RoomStatus["invite_status"]; children?: ReactNode }) {
  const { platform } = useServices();
  const [failed, setFailed] = useState(false);
  const fallback = reply?.state === "declined" && reply.reason === "not_invited" && program.action;
  const action = reply?.state === "declined" && reply.reason === "unsupported" ? undefined : reply?.action ?? (fallback ? { label: fallback.label, url: fallback.link } : undefined);
  const allowed = action && platform.openProgramLink && listedProgramPage(action.url, program.link_domains);
  if (!reply) return null;
  return <div className="space-y-2">
    <p className="gym-sub">From {program.name}</p>
    {reply.message && <p className="break-words" role="status">{reply.message}</p>}
    {reply.state === "queued" && reply.position != null && <p className="gym-sub" role="status">Number {reply.position} in line</p>}
    {(allowed || children) && <div className="flex flex-wrap gap-2">
      {allowed && <Button kind="primary" onClick={() => void platform.openProgramLink!(program.id, action.url)
        .catch(() => setFailed(true))}>{action.label}</Button>}
      {children}
    </div>}
    {failed && <p className="gym-sub" role="status">Couldn't open the link.</p>}
  </div>;
}
