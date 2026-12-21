import { useEffect, useState } from "react";
import type { RoomStatus } from "@tcggym/engine-client";
import { Button } from "../../components/Ui.tsx";
import { ProgramMessage } from "./ProgramMessage.tsx";
import type { Program } from "./usePrograms.ts";
import { PlayStatus } from "./PlayStatus.tsx";

export function ProgramWait({ program, reply, busy, cancel, retry, joined }: {
  program: Program; joined?: boolean; reply: RoomStatus["invite_status"]; busy: boolean; cancel(): void; retry(): void;
}) {
  const [delayed, setDelayed] = useState(false);
  useEffect(() => {
    if (reply || joined) return;
    const timer = setTimeout(() => setDelayed(true), 30_000);
    return () => clearTimeout(timer);
  }, [reply, joined]);
  const unavailable = reply ? reply.state === "declined" && reply.reason === "unavailable" : !joined && delayed;
  const close = <Button disabled={busy} onClick={cancel}>{unavailable || reply?.state === "declined" ? "Close" : "Cancel"}</Button>;
  if (reply && !unavailable) return <>
    {reply.state === "declined" && <PlayStatus state="unavailable">{program.name} declined the invitation</PlayStatus>}
    <ProgramMessage program={program} reply={reply}>{close}</ProgramMessage>
  </>;
  return <div className="space-y-2">
    <PlayStatus immediate state={unavailable ? "unavailable" : "pending"}>{unavailable ? `${program.name} isn't available right now. Try again later.` : `Waiting for ${program.name}…`}</PlayStatus>
    <div className="flex flex-wrap gap-2">
      {unavailable && <Button kind="primary" disabled={busy} onClick={retry}>Try again</Button>}
      {close}
    </div>
  </div>;
}
