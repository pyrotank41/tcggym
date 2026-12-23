import { useEffect, useState } from "react";
import type { DeckRulesInfo, FormatInfo, GameSnapshot, PackInfo } from "@tcggym/engine-client";

export const today = () => new Date().toISOString().slice(0, 10);

export function formatChoices(pack: PackInfo | null, day = today()) {
  // A beta flag keeps a format out of the official families (the Preview format may carry it).
  const dated = (prefix: string) => (pack?.formats ?? [])
    .filter(f => (!f.beta || prefix === "preview-") && f.effective_on && f.id.startsWith(prefix))
    .sort((a, b) => b.effective_on!.localeCompare(a.effective_on!));
  const standard = dated("standard-");
  const active = standard.filter(f => f.effective_on! <= day);
  const extra = dated("extra-").find(f => f.effective_on! <= day);
  // Beta rules only: the current Standard plus preview cards.
  const preview = dated("preview-").find(f => f.allow_preview && f.effective_on! <= day);
  const label = (name: string | undefined, detail: string) => name ? name + " · " + detail : detail;
  // Beta rules only: opt-in test formats (event variants), one per family (the id without its date): the newest in effect.
  const family = (f: FormatInfo) => f.id.replace(/-\d{4}-\d{2}-\d{2}$/, "");
  const beta = new Map<string, FormatInfo>();
  for (const f of pack?.formats ?? []) {
    if (!f.beta || f.id.startsWith("preview-") || (f.effective_on && f.effective_on > day)) continue;
    const seen = beta.get(family(f));
    if (!seen || (f.effective_on ?? "") > (seen.effective_on ?? "")) beta.set(family(f), f);
  }
  return [
    ...active.slice(0, 2).map((f, i) => ({
      id: f.id, label: label(f.name, i ? "Previous ban list" : "Current"),
    })),
    ...standard.filter(f => f.effective_on! > day).reverse().map(f => ({
      id: f.id, label: label(f.name, "Upcoming from " + f.effective_on),
    })),
    ...(extra ? [{ id: extra.id, label: extra.name ?? "Extra Regulation" }] : []),
    ...(preview ? [{ id: preview.id, label: (preview.name ?? "Preview") + " · Standard with preview cards" }] : []),
    ...[...beta.values()].map(f => ({ id: f.id, label: f.name ?? f.id })),
  ];
}

/** An opt-in test format: never a default, never ranked. */
export function isBetaFormat(pack: PackInfo | null | undefined, id: string | undefined) {
  return !!id && !!pack?.formats?.some(f => f.id === id && f.beta);
}

/** The format a game is played in: the hub's choice, or an online room's format. */
export function playedFormat(snapshot: Pick<GameSnapshot, "hub" | "online">): string | undefined {
  return snapshot.hub?.format ?? snapshot.online?.format ?? undefined;
}

/** The format's short notes for players (for example provisional readings). */
export function formatNotes(pack: PackInfo | null | undefined, id: string | undefined): string[] {
  return (id && pack?.formats?.find(f => f.id === id)?.notes) || [];
}

export function useFormat(pack: PackInfo | null) {
  const [day, setDay] = useState(today);
  const [selection, choose] = useState("");
  useEffect(() => {
    const timer = setInterval(() => setDay(today()), 60_000);
    return () => clearInterval(timer);
  }, []);
  const choices = formatChoices(pack, day);
  const current = choices.find(c => c.id.startsWith("standard-") && !isBetaFormat(pack, c.id) &&
    pack?.formats?.some(f => f.id === c.id && f.effective_on! <= day))?.id;
  const format = choices.find(c => c.id === selection)?.id ?? current;
  return { choices, format, current, choose: (id: string) => choose(id === current ? "" : id) };
}

export function formatRules(pack: PackInfo, rules: DeckRulesInfo, id?: string): DeckRulesInfo {
  const format = pack.formats?.find(f => f.id === id);
  if (!format) return rules;
  return { ...rules, block_errors: format.block_errors, banned: [...(rules.base_banned ?? []), ...format.banned],
    banned_pairs: format.banned_pairs ?? [], restricted: format.restricted ?? [] };
}

/** A choice's label as buttons show it: "Standard", "Extra". */
export const shortFormat = (label: string) => label.replace(/ · Current$/, "").replace(/ Regulation/, "");

/** "Long-running" formats first, then the rest behind "More formats", then special events (beta). */
export function formatGroups(pack: PackInfo | null, day = today()) {
  const choices = formatChoices(pack, day);
  const current = choices.find(c => c.id.startsWith("standard-") && !isBetaFormat(pack, c.id) &&
    pack?.formats?.some(f => f.id === c.id && (f.effective_on ?? "") <= day));
  const extra = choices.find(c => c.id.startsWith("extra-"));
  const main = [current, extra].filter((c): c is NonNullable<typeof c> => !!c);
  const events = choices.filter(c => isBetaFormat(pack, c.id) && !c.id.startsWith("preview-"));
  const more = choices.filter(c => !main.includes(c) && !events.includes(c));
  return { main, more, events, all: choices };
}

/** Pick one currently effective list per regulation and keep opted-in events.
 * Games without dated regulations continue to use their own catalogue. */
export function sessionFormatIds(pack: PackInfo, day = today()) {
  if (!pack.formats?.some(f => f.effective_on && /^(standard|extra)-/.test(f.id))) return undefined;
  const { main, events } = formatGroups(pack, day);
  return [...main, ...events].map(choice => choice.id);
}
