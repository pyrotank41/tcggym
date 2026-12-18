import { lazy, Suspense, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import type { PackInfo } from "@tcggym/engine-client";
import { useServices } from "../app/context.tsx";
import { HUB_TAB_LABEL, type HubTab, type PlayModeId } from "../app/nav.ts";
import { ComingSoon } from "../components/ComingSoon.tsx";
import { GameBar } from "../components/GameBar.tsx";
import { OnePieceCards } from "../components/OnePieceCards.tsx";
import { InTab } from "../components/Ui.tsx";
import { useSelectedPack } from "./GameHub.tsx";
import { displayName } from "./Home.tsx";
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
    {pack?.pack_id === "onepiece-ruleset" && platform.art?.cardData && <div className="mx-auto w-full max-w-6xl px-4"><OnePieceCards /></div>}
    <PackInfoScreen />
  </>;
}

/** Game settings: the designed rows come with U1b; app-wide settings stay one click away. */
function GameSettingsTab() {
  return <section className="mx-auto flex w-full max-w-6xl flex-col gap-4 p-4" aria-label="Game settings">
    <h2 className="sr-only">Game settings</h2>
    <ComingSoon label="Game settings: coming soon" />
    <p className="text-sm text-muted">Formats, card pictures and the board look are in <Link to="/settings" className="underline">Settings</Link> for now.</p>
  </section>;
}

/** `/hub?tab=…`: one game's page, with the game bar and the chosen tab. */
export function GamePage({ tab: asked }: { tab: HubTab }) {
  const pack = useSelectedPack();
  const name = pack ? displayName(pack) : "Game";
  // A game with a built-in rules family (Gin Rummy) has one fixed deck and no Decks tab.
  const decks = !pack?.family;
  const tab = asked === "decks" && !decks ? "play" : asked;
  // Each screen explains what to do when no game is chosen yet.
  const body = tab === "play" ? <PlayTab /> :
    tab === "decks" ? <Suspense fallback={<p role="status" className="p-4 text-muted">Loading decks…</p>}><DecksScreen /></Suspense> :
    tab === "stats" ? <StatsTab pack={pack} /> :
    tab === "replays" ? <ReplaysScreen perGame /> :
    tab === "cards" ? <CardsTab pack={pack} /> :
    <GameSettingsTab />;
  return <div className="game-page">
    <GameBar name={name} tab={tab} decks={decks} />
    <Body tab={tab}>{body}</Body>
  </div>;
}

/** `/play/$mode`: one way to play, inside the game page (Play tab). */
export function PlayPage({ mode }: { mode: PlayModeId }) {
  const pack = useSelectedPack();
  return <div className="game-page">
    <GameBar name={pack ? displayName(pack) : "Game"} tab="play" decks={!pack?.family} />
    <main className="game-page-body mx-auto w-full max-w-6xl p-4"><PlayFlow mode={mode} pack={pack} /></main>
  </div>;
}
