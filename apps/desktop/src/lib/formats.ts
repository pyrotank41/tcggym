import { useEffect, useState } from "react";
import type { DeckRulesInfo, PackInfo } from "@tcggym/engine-client";

export const today = () => new Date().toISOString().slice(0, 10);

export function formatChoices(pack: PackInfo | null, day = today()) {
  const dated = (prefix: string) => (pack?.formats ?? [])
    .filter(f => f.effective_on && f.id.startsWith(prefix))
    .sort((a, b) => b.effective_on!.localeCompare(a.effective_on!));
  const standard = dated("standard-");
  const active = standard.filter(f => f.effective_on! <= day);
  const extra = dated("extra-").find(f => f.effective_on! <= day);
  // Beta rules only: the current Standard plus preview cards.
  const preview = dated("preview-").find(f => f.allow_preview && f.effective_on! <= day);
  const label = (name: string | undefined, detail: string) => name ? name + " · " + detail : detail;
  return [
    ...active.slice(0, 2).map((f, i) => ({
      id: f.id, label: label(f.name, i ? "Previous ban list" : "Current"),
    })),
    ...standard.filter(f => f.effective_on! > day).reverse().map(f => ({
      id: f.id, label: label(f.name, "Upcoming from " + f.effective_on),
    })),
    ...(extra ? [{ id: extra.id, label: extra.name ?? "Extra Regulation" }] : []),
    ...(preview ? [{ id: preview.id, label: (preview.name ?? "Preview") + " · Standard with preview cards" }] : []),
  ];
}

export function useFormat(pack: PackInfo | null) {
  const [day, setDay] = useState(today);
  const [selection, choose] = useState("");
  useEffect(() => {
    const timer = setInterval(() => setDay(today()), 60_000);
    return () => clearInterval(timer);
  }, []);
  const choices = formatChoices(pack, day);
  const current = choices.find(c => c.id.startsWith("standard-") &&
    pack?.formats?.some(f => f.id === c.id && f.effective_on! <= day))?.id;
  const format = choices.find(c => c.id === selection)?.id ?? current;
  return { choices, format, choose: (id: string) => choose(id === current ? "" : id) };
}

export function formatRules(pack: PackInfo, rules: DeckRulesInfo, id?: string): DeckRulesInfo {
  const format = pack.formats?.find(f => f.id === id);
  if (!format) return rules;
  return { ...rules, block_errors: format.block_errors, banned: [...(rules.base_banned ?? []), ...format.banned],
    banned_pairs: format.banned_pairs ?? [], restricted: format.restricted ?? [] };
}
