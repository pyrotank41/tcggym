import { useEffect, useRef } from "react";
import { Link } from "@tanstack/react-router";
import { HUB_TABS, HUB_TAB_LABEL, type HubTab } from "../app/nav.ts";

export function GameBar({ name, tab, decks = true }: { name: string; tab: HubTab; decks?: boolean }) {
  const tabs = useRef<HTMLElement>(null);
  useEffect(() => {
    tabs.current?.querySelector('[aria-current="page"]')?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }, [tab]);

  return <>
    <span className="game-divider" aria-hidden="true" />
    <h1 className="game-bar-name">{name}</h1>
    <nav ref={tabs} aria-label="Game" className="game-tabs">
      {HUB_TABS.filter((id) => decks || id !== "decks").map((id) => <Link key={id} to="/hub" search={id === "play" ? {} : { tab: id }}
        activeOptions={{ exact: true }} className="game-tab" aria-current={id === tab ? "page" : undefined}>
        {HUB_TAB_LABEL[id]}
      </Link>)}
    </nav>
  </>;
}
