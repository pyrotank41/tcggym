import type { Choice, PackInfo, View } from "@tcggym/engine-client";
import { choiceKey, describeChoice, sortChoices } from "../lib/choices.ts";

/** The legal choices as a numbered list: the keyboard route to everything the table offers. */
export function MovesList({ view, pack, onChoose, disabled, open = false }: { view: View; pack: PackInfo; onChoose: (c: Choice) => void; disabled?: boolean; open?: boolean }) {
  const choices = sortChoices(view.legal_choices);
  return (
    <section aria-label="Your options" className="rounded-lg border border-line bg-surface">
      <details open={open}>
      <summary className="cursor-pointer px-3 py-1.5 text-sm font-semibold">All moves ({choices.length}): every legal move, in a list</summary>
      {choices.length === 0 ? (
        <p className="px-3 py-2 text-sm text-muted">No move to make right now.</p>
      ) : (
        <ol className="max-h-56 overflow-y-auto p-1">
          {choices.map((c, i) => (
            <li key={choiceKey(c)}>
              <button type="button" disabled={disabled} onClick={() => onChoose(c)} className="flex w-full items-baseline gap-2 rounded px-2 py-1 text-left text-sm hover:bg-accent-soft disabled:opacity-50">
                <kbd className="w-4 shrink-0 text-xs text-muted">{i < 9 ? i + 1 : ""}</kbd>
                <span>{describeChoice(c, view, pack)}</span>
              </button>
            </li>
          ))}
        </ol>
      )}
      {choices.length > 9 && <p className="border-t border-line px-3 py-1 text-xs text-muted">Only the first 9 options have a number key. Click the others, or Tab to them and press Enter.</p>}
      </details>
    </section>
  );
}

/** Number keys 1-9 choose the matching entry of the list above; entries after the 9th have no key (they are reached by clicking or Tab). */
export function choiceForKey(view: View, key: string): Choice | null {
  if (!/^[1-9]$/.test(key)) return null;
  return sortChoices(view.legal_choices)[Number(key) - 1] ?? null;
}
