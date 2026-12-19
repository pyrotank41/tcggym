import { useState } from "react";
import { useServices } from "../app/context.tsx";
import { listedProgramPage, type AppListing } from "../lib/links.ts";

type Homepage = Pick<AppListing, "homepage" | "link_domains" | "program">;

/** Keep the byline as plain text when there is no approved page. */
export function AppHomepage({ app, byline }: { app: Homepage; byline?: string }) {
  const { platform } = useServices();
  const [failed, setFailed] = useState(false);
  const { program, homepage, link_domains } = app;
  if (!homepage || !listedProgramPage(homepage, link_domains) ||
      !(program ? platform.openProgramLink : platform.openLink)) return byline ?? null;
  const open = async () => {
    setFailed(false);
    try {
      if (program) await platform.openProgramLink!(program, homepage);
      else await platform.openLink!(homepage);
    } catch { setFailed(true); }
  };
  return <>
    {!byline && " · "}
    <button type="button" role="link" className="text-accent hover:underline underline-offset-2" onClick={open}>
      {byline ?? "Website"}
    </button>
    {failed && <span role="status"> Couldn’t open the link.</span>}
  </>;
}
