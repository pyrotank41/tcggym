import { lazy, Suspense, type ReactNode } from "react";
import type { PackInfo } from "@tcggym/engine-client";
import { useServices } from "../app/context.tsx";
import { availableTab, HUB_TAB_LABEL, PLAY_MODE_INFO, type HubTab, type PlayModeId } from "../app/nav.ts";
import { GameSettingsTab } from "./GameSettingsTab.tsx";
import { OnePieceCards } from "../components/OnePieceCards.tsx";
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
    <main className="game-page-body play-body" data-tab={PLAY_MODE_INFO[mode].online || mode === "app" ? "play" : undefined}>
      <PlayFlow mode={mode} pack={pack} />
    </main>
  </div>;
}
