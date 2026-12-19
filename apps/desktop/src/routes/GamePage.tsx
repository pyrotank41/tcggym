import { lazy, Suspense, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import type { PackInfo } from "@tcggym/engine-client";
import { useArt, useProfile, useServices, useSettings } from "../app/context.tsx";
import { availableTab, HUB_TAB_LABEL, type HubTab, type PlayModeId } from "../app/nav.ts";
import { formatChoices } from "../lib/formats.ts";
import { COMMUNITY, isCommunity, OnePieceCards } from "../components/OnePieceCards.tsx";
import { InTab } from "../components/Ui.tsx";
import { useSelectedPack } from "./GameHub.tsx";
import { PackInfoScreen } from "./PackInfoScreen.tsx";
import { PlayFlow } from "./play/PlayFlow.tsx";
import { PlayTab } from "./play/PlayTab.tsx";
import { ReplaysScreen } from "./ReplaysScreen.tsx";
import { StatsTab } from "./stats/StatsTab.tsx";

const DecksScreen = lazy(() => import("./DecksScreen.tsx").then((m) => ({ default: m.DecksScreen })));

function Body({ tab, children }: { tab: HubTab; children: ReactNode }) {
  return <main className="game-page-body" aria-label={HUB_TAB_LABEL[tab]} data-tab={tab}>
    <InTab.Provider value={tab === "play" ? "plain" : "named"}>{children}</InTab.Provider>
  </main>;
}

/** Cards: the card pictures panel and Game info, as they are today. */
function CardsTab({ pack }: { pack: PackInfo | null }) {
  const { platform } = useServices();
  return <>
    {pack?.pack_id === "onepiece-ruleset" && platform.art?.cardData && <div className="card-install"><OnePieceCards /></div>}
    <PackInfoScreen />
  </>;
}

function GameSettingsTab({ pack }: { pack: PackInfo | null }) {
  const { settings } = useServices();
  const format = useProfile(s => pack && s.picks[pack.game]?.format);
  const soloClock = useSettings(s => s.soloClock);
  const pictures = useArt(s => s.pictureVersion);
  if (!pack) return <p className="gym-page">Choose a game first.</p>;
  const choices = formatChoices(pack);
  const selected = choices.find(c => c.id === format) ?? choices.find(c => c.id === pack.official_format) ?? choices[0];
  const [rules, data] = pack.pack_version.split("+");
  const document = pack.formats?.find(f => f.id === selected?.id)?.rules_version ?? pack.formats?.find(f => f.rules_version)?.rules_version;
  return <div className="gym-page">
    <section className="gym-panel game-settings" aria-label="Game settings">
      <h2>Game settings</h2>
      <dl className="stats-rows">
        {selected && <div><dt>Default format</dt><dd>{selected.label.replace(/ · Current$/, "")}</dd></div>}
        {!pack.family && <div><dt>Card list</dt><dd>{data?.startsWith("cards.") && data.slice(6) + " · "}{pack.cards.length.toLocaleString()} cards{isCommunity(pack.pack_version) && ` · ${COMMUNITY}`}</dd></div>}
        {pack.pack_id === "onepiece-ruleset" && <div><dt>Card pictures</dt><dd><Link to="/hub" search={{ tab: "cards" }}>
          {pictures ? "Installed" : "Manage in Cards"}</Link></dd></div>}
        <div><dt>Rules</dt><dd>{rules}{document && ` · CR ${document}`}</dd></div>
      </dl>
      {pack.game === "onepiece" && pack.players === 2 && <>
        <label><input type="checkbox" role="switch" checked={soloClock}
          onChange={e => settings.getState().set({ soloClock: e.target.checked })} />Use the official clock in Solo practice too</label>
        <p className="gym-sub">Official clock · 30 min + 5 min extra time</p>
      </>}
      <Link className="gym-sub underline" to="/settings">App settings</Link>
    </section>
  </div>;
}

/** `/hub?tab=…`: one game's page, with the game bar and the chosen tab. */
export function GamePage({ tab: asked }: { tab: HubTab }) {
  const pack = useSelectedPack();
  const tab = availableTab(asked, !!pack?.family);
  // Each screen explains what to do when no game is chosen yet.
  const body = tab === "play" ? <PlayTab /> :
    tab === "decks" ? <Suspense fallback={<p role="status" className="p-4 text-muted">Loading decks…</p>}><DecksScreen /></Suspense> :
    tab === "stats" ? <StatsTab pack={pack} /> :
    tab === "replays" ? <ReplaysScreen /> :
    tab === "cards" ? <CardsTab pack={pack} /> :
    <GameSettingsTab pack={pack} />;
  return <div className="game-page">
    <Body tab={tab}>{body}</Body>
  </div>;
}

/** `/play/$mode`: one way to play, inside the game page (Play tab). */
export function PlayPage({ mode }: { mode: PlayModeId }) {
  const pack = useSelectedPack();
  return <div className="game-page">
    <main className="game-page-body play-body"><PlayFlow mode={mode} pack={pack} /></main>
  </div>;
}
