import { Link } from "@tanstack/react-router";
import { HUB_TABS, HUB_TAB_LABEL, type HubTab } from "../app/nav.ts";

const HOME = <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
  <path d="M3 11.5 12 4l9 7.5" /><path d="M5.5 9.5V20h13V9.5" />
</svg>;

/** The bar under the top bar on a game's pages: home icon, the game's name and its tabs. A game with one
 * fixed deck (no deck building, such as Gin Rummy) has no Decks tab. */
export function GameBar({ name, tab, decks = true }: { name: string; tab: HubTab; decks?: boolean }) {
  return <div className="game-bar">
    <Link to="/" className="game-bar-home" aria-label="Home" title="Home">{HOME}</Link>
    <h1 className="game-bar-name">{name}</h1>
    <nav aria-label="Game" className="game-tabs">
      {HUB_TABS.filter((id) => decks || id !== "decks").map((id) => <Link key={id} to="/hub" search={id === "play" ? {} : { tab: id }}
        className={id === tab ? "game-tab active" : "game-tab"} aria-current={id === tab ? "page" : undefined}>
        {HUB_TAB_LABEL[id]}
      </Link>)}
    </nav>
  </div>;
}
