import { type ReactNode, useState } from "react";
import type { LocalDeck, PackInfo } from "@tcggym/engine-client";
import { DeckShowcase } from "../../components/DeckShowcase.tsx";
import { Button } from "../../components/Ui.tsx";
import { formatRules } from "../../lib/formats.ts";
import { useDeckRules } from "../GameHub.tsx";

/** Only lists already available to this player. Opening the viewer never sends a deck or changes readiness. */
type PreviewProps = {
  pack: PackInfo; deck?: LocalDeck; format?: string | null; opponent?: boolean;
};

export function DeckPicker({ children, value, change, disabled, showLabel, ...preview }: PreviewProps & {
  children: ReactNode; value: string; change(value: string): void; disabled?: boolean; showLabel?: boolean;
}) {
  const label = preview.opponent ? "Opponent’s deck" : "Your deck";
  const select = <select className="hub-field" aria-label={label} value={value} disabled={disabled}
    onChange={e => change(e.target.value)}>{children}</select>;
  return <div className="deck-pick">
    {showLabel ? <label>{label}{select}</label> : select}
    <DeckPreview {...preview} />
  </div>;
}

function DeckPreview({ pack, deck, format, opponent = false }: PreviewProps) {
  const [open, setOpen] = useState(false);
  const loaded = useDeckRules(open ? pack : null);
  if (!deck) return null;
  return <>
    <Button className="preview-deck" aria-haspopup="dialog" aria-label={opponent ? "Preview opponent’s deck" : "Preview your deck"}
      onClick={() => setOpen(true)}>Preview</Button>
    {open && <DeckShowcase pack={pack} deck={deck} readyMade={pack.decks.some((d) => d === deck)}
      rules={loaded?.rules && formatRules(pack, loaded.rules, format ?? undefined)}
      formatLabel={pack.formats?.find(f => f.id === format)?.name}
      onClose={() => setOpen(false)} />}
  </>;
}
