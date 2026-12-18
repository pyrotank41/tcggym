import { Markdown } from "../Markdown.tsx";
import "./rules.css";

/** Our rule choices at a glance, ahead of the full text. */
export const GIN_CHOICES: readonly (readonly [string, string])[] = [
  ["Knock", "with 10 or less deadwood"],
  ["Gin", "no deadwood: 25 plus the other player's deadwood"],
  ["Undercut", "equal or less deadwood than the knocker: the difference plus 25, and ties go to the defender"],
  ["Line bonus", "25 for every hand you won"],
  ["Game", "first to 100 points; 100 bonus, or 200 for a shutout"],
  ["No big gin", "going out with eleven melded cards is not played"],
  ["Void hand", "when only two cards are left in the stock, nobody scores and the same dealer deals again"],
];

/** The summary of our rule choices. */
export function GinChoices({ title = "Our choices" }: { title?: string }) {
  return (
    <section className="gin-rules-glance" aria-label="Our rule choices">
      <h2 className="gin-rules-head">{title}</h2>
      <dl className="gin-rules-choices">
        {GIN_CHOICES.map(([k, v]) => (
          <div key={k}>
            <dt>{k}</dt>
            <dd>{v}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

/** The pack's rules text without its top title (the page or panel already names the game). */
export function GinRulesText({ markdown }: { markdown?: string }) {
  if (!markdown) return <p className="gin-rules-none">The full rules text is not available for this game.</p>;
  return <Markdown source={markdown.replace(/^\s*#\s[^\n]*\n/, "")} headingOffset={1} className="gin-rules-text" />;
}

/** The rules of a knock-rummy game: a short summary of our choices, then the pack's own rules text. */
export function GinRules({ markdown }: { markdown?: string }) {
  return (
    <div className="gin-rules">
      <GinChoices />
      <GinRulesText markdown={markdown} />
    </div>
  );
}
