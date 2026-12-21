import { useState } from "react";
import type { AppListing } from "../lib/apps.ts";

export function ListingIcon({ app }: { app: Pick<AppListing, "name" | "icon_url"> }) {
  const [failed, setFailed] = useState<string>();
  const icon = app.icon_url;
  return <span className="app-logo listing-icon" aria-hidden="true">
    {icon && failed !== icon ?
      <img src={icon} alt="" referrerPolicy="no-referrer" onError={() => setFailed(icon)} /> :
      Array.from(app.name.trim())[0]?.toUpperCase()}
  </span>;
}
