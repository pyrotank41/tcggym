import { useEffect, useRef } from "react";
import { UnofficialBadge } from "./Ui.tsx";
import { Link } from "@tanstack/react-router";
import { HUB_TABS, HUB_TAB_LABEL, type HubTab } from "../app/nav.ts";

export function GameBar({ name, unofficial, tab, decks = true }: { name: string; unofficial: boolean | undefined; tab: HubTab; decks?: boolean }) {
  const tabs = useRef<HTMLElement>(null);
  useEffect(() => {
    tabs.current?.querySelector('[aria-current="page"]')?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }, [tab]);

  return <>
    <span className="game-divider" aria-hidden="true" />
    <div className="game-identity">
      <h1 className="game-bar-name">{name}</h1>
      <UnofficialBadge unofficial={unofficial} />
    </div>
    <nav ref={tabs} aria-label="Game" className="game-tabs">
      {HUB_TABS.filter((id) => decks ? id !== "cards" : id !== "decks").map((id) => <Link key={id} to="/hub" search={id === "play" ? {} : { tab: id }}
        activeOptions={{ exact: true }} className="game-tab" aria-current={id === (decks && tab === "cards" ? "decks" : tab) ? "page" : undefined}>
        {HUB_TAB_LABEL[id]}
      </Link>)}
    </nav>
  </>;
}
