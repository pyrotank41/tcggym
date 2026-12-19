import { useEffect, useState } from "react";
import { useServices } from "../../app/context.tsx";
import { AppHomepage } from "../../components/AppHomepage.tsx";
import type { Program } from "./usePrograms.ts";

export function ProgramLabel({ program, linkMaker }: { program: Program; linkMaker?: boolean }) {
  const byline = program.maker && `by ${program.maker}`;
  return <>
    <span aria-hidden="true" className="app-logo">{Array.from(program.name.trim())[0]?.toUpperCase()}</span>
    <span className="min-w-0 break-words">
      <strong>{program.name}</strong>
      {byline && <small>{linkMaker ? <AppHomepage app={{ ...program, program: program.id }} byline={byline} /> : byline}</small>}
    </span>
  </>;
}

/** A recent inbox poll is a hint only. Older referees can still accept invitations. */
export function ProgramAvailability({ id, beta }: { id: string; beta: boolean }) {
  const { client } = useServices();
  const [online, setOnline] = useState<boolean>();
  useEffect(() => {
    if (!client.onlinePrograms) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function check() {
      const ids = await client.onlinePrograms!(beta).catch(() => undefined);
      if (stopped) return;
      setOnline(ids?.includes(id));
      if (ids) timer = setTimeout(check, 15_000);
    }
    void check();
    return () => { stopped = true; clearTimeout(timer); };
  }, [client, id, beta]);
  return online === undefined ? null :
    <small role="status" className="ml-auto shrink-0">{online ? "Online" : "Offline right now"}</small>;
}
