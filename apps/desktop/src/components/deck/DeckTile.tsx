import type { CardInfo, DeckRulesInfo, LocalDeck, PackInfo } from "@tcggym/engine-client";
import { deckProgress, deckWarnings, includedLabel, leaderOf, shortDeckName } from "../../lib/decks.ts";
import { showcaseCards } from "../../lib/showcase.ts";
import { CardBack, CardFace } from "../CardFace.tsx";
import "./deck-tile.css";

/** What a tile says under the deck's name, and what still stands in the way of playing it. */
export function deckSummary(pack: PackInfo, rules: DeckRulesInfo, deck: LocalDeck, byId: Map<string, CardInfo>, readyMade = false) {
  const name = readyMade ? shortDeckName(deck.name) : deck.name;
  const leader = leaderOf(deck, byId, rules);
  const { current, minimum, target } = deckProgress(pack, rules, deck, byId);
  const about = [readyMade ? includedLabel(deck) : undefined, leader && !name.includes(leader.name) ? leader.name : undefined].filter(Boolean).join(" · ")
    || (rules.leader_kind && !leader ? "No Leader yet" : `${current} cards`);
  // The count says it shorter than the size warning, and an unfinished deck naturally lacks things.
  const reasons = deckWarnings(pack, rules, deck).filter((w) => !/^Requires [\d–]+ cards · /.test(w));
  const other = reasons.find((w) => current >= minimum || !w.startsWith("Requires "));
  const parts = [current < minimum || current > target ? `${current} / ${target} cards` : undefined, other].filter(Boolean);
  const problem = parts.length ? [current < minimum ? "Unfinished" : "Not allowed", ...parts].join(" · ") : undefined;
  return { name, leader, about, problem, unfinished: current < minimum && !other, reasons };
}

/** The one way a deck looks wherever decks are listed for browsing. Its picture is the Leader, or a game without Leaders' first card. */
export function DeckTile({ pack, rules, deck, byId, readyMade, onOpen }: {
  pack: PackInfo;
  /** Format-applied rules. */
  rules: DeckRulesInfo;
  deck: LocalDeck;
  byId: Map<string, CardInfo>;
  readyMade?: boolean;
  onOpen(): void;
}) {
  const { name, leader, about, problem, unfinished, reasons } = deckSummary(pack, rules, deck, byId, readyMade);
  const face = leader ?? (rules.leader_kind ? undefined : showcaseCards(deck, byId, rules)[0]?.card);
  return <li>
    <button type="button" className="deck-tile" aria-haspopup="dialog" title={[deck.name, ...reasons].join("\n")}
      aria-label={["View " + name, about, problem].filter(Boolean).join(", ")} onClick={onOpen}>
      <span className="deck-tile-art" aria-hidden="true">{face ? <CardFace pack={pack} info={face} size="fill" hideText /> : <CardBack size="fill" />}</span>
      <strong>{name}</strong>
      <small>{about}</small>
      {problem && <small className="deck-tile-problem" data-unfinished={unfinished || undefined}>{problem}</small>}
    </button>
  </li>;
}
