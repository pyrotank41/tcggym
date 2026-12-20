import { useState } from "react";
import { includedGames } from "../lib/games.ts";
import type { PackInfo } from "@tcggym/engine-client";
import { version } from "../../package.json";
import { useProfile, useServices, useUpdates, useVisiblePack } from "../app/context.tsx";
import { formatChoices } from "../lib/formats.ts";

function osName(platform: string) {
  if (/^Mac/.test(platform)) return "macOS";
  if (/^Win/.test(platform)) return "Windows";
  if (/^Linux/.test(platform)) return "Linux";
  return "Other";
}

// Build a draft only. Never copy a profile, room, log, file path or user-supplied game name.
export function problemLink(app: string, platform: string, pack: PackInfo | null, format?: string) {
  // Online boards have a reserved ID even though their exact version is not bundled.
  const known = includedGames.find(g => g.id === pack?.pack_id);
  const game = !pack ? "None selected" : known?.title ?? "Local game";
  const release = known && pack && /^\d+\.\d+\.\d+(?:-beta\.\d+)?(?:\+cards\.\d+\.\d+\.\d+(?:-beta\.\d+)?)?$/.test(pack.pack_version)
    ? pack.pack_version : pack ? "Custom" : "—";
  const selected = known && format && /^[a-z0-9-]{1,80}$/.test(format) && pack?.formats?.some(f => f.id === format)
    ? format : known && pack?.formats?.length ? "Open" : "—";
  const url = new URL("https://github.com/pyrotank41/tcggym/issues/new");
  url.searchParams.set("template", "bug.yml");
  url.searchParams.set("title", "[Bug] Short description");
  url.searchParams.set("body", [
    "What were you trying to do?", "", "What happened instead?", "", "How can we reproduce it?", "",
    "TCGgym " + app, "OS · " + osName(platform), "Game · " + game, "Pack · " + release, "Format · " + selected,
  ].join("\n"));
  return url.href;
}

export function ReportProblem({ match }: { match?: { pack: PackInfo; format?: string } }) {
  const { platform } = useServices();
  const [failed, setFailed] = useState(false);
  const selected = useVisiblePack();
  const pack = match?.pack ?? selected;
  const picked = useProfile(s => pack && s.picks[pack.game]?.format);
  const app = useUpdates(s => s.version);
  const choices = formatChoices(pack);
  const format = match ? match.format : choices.find(f => f.id === picked)?.id ?? pack?.official_format ?? choices[0]?.id;
  const href = problemLink(app ?? version, navigator.platform, pack, format);
  return <>
    <a className={`gym-sub underline hover:text-ink${match ? " px-3.5 py-2" : ""}`} href={href} target="_blank" rel="noopener noreferrer"
      onClick={event => {
        if (!platform.openLink) return;
        event.preventDefault();
        setFailed(false);
        void platform.openLink(href).catch(() => setFailed(true));
      }}>Report a problem</a>
    {failed && <span className="gym-sub block" role="alert">Couldn’t open GitHub. Try again.</span>}
  </>;
}
