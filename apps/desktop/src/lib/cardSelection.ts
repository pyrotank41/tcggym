import type { Handle, View } from "@tcggym/engine-client";
import { choiceKey, optionChoice } from "./choices.ts";

export function isCardSearch(purpose: string) {
  return purpose === "search" || purpose === "take-top" || purpose === "top-order" || purpose === "bottom-order";
}

export function privateCardPrompt(view: View) {
  const { prompt, legal_choices: legal } = view;
  if (!prompt || !isCardSearch(prompt.purpose) || view.decision_maker !== view.viewer || !legal.length) return false;
  const offered = new Set(prompt.options.map(optionChoice).filter(c => c !== null).map(choiceKey));
  return legal.every(c => (c.type === "select" || c.type === "answer" && !c.yes) && offered.has(choiceKey(c)));
}

/** The order can be submitted in one gesture only when every remaining
 * question is required and every displayed position is a legal choice. */
export function requiredOrder(view: View): Handle[] | null {
  const { prompt, legal_choices: legal } = view;
  if (!privateCardPrompt(view) || !prompt?.purpose.endsWith("-order")) return null;
  const cards = legal.filter(c => c.type === "select").map(c => c.card);
  return legal.length === cards.length && prompt.options.length === cards.length && new Set(cards).size === cards.length ? cards : null;
}
