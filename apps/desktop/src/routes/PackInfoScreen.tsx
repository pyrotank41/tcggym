import { useMemo, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { SupportStatus } from "@tcggym/engine-client";
import { useArt, useGame, useLibrary, useProfile, useServices } from "../app/context.tsx";
import { useSelectedPack } from "./GameHub.tsx";
import { cardRules } from "../lib/cards.ts";
import { Sheet } from "../components/Sheet.tsx";
import { CardFace } from "../components/CardFace.tsx";
import { Button, Card, Page } from "../components/Ui.tsx";
import { GinChoices, GinRulesText } from "../components/gin/GinRules.tsx";
import { isGinPack } from "../components/gin/ginView.ts";

const LABEL: Record<SupportStatus, string> = { verified: "Verified", "needs-block": "Needs a building block", "not-started": "Not verified yet" };

export function PackInfoScreen({ compact = false, onBack }: { compact?: boolean; onBack?(): void } = {}) {
  const pack = useSelectedPack();
  const { library, platform } = useServices();
  const source = useProfile(s => s.lastGame);
  const loading = useLibrary(s => s.loading);
  const busy = useGame(s => s.busy || !!s.handover || (!!s.snapshot && s.snapshot.status !== "over"));
  const downloading = useArt(s => s.kind === "running");
  const [notice, setNotice] = useState("");
  async function refresh() {
    if (!source || busy || downloading || loading) return;
    setNotice("");
    const loaded = await library.getState().load(source);
    if (!loaded) {
      setNotice(library.getState().error ?? "Could not refresh this game.");
      return;
    }
    setOpen(null);
    setPage(0);
    setNotice("Reloaded local cards, images and deck lists.");
  }
  const [page, setPage] = useState(0);
  const nav = useNavigate();
  const [filter, setFilter] = useState<"all" | SupportStatus>("all");
  const [open, setOpen] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const cards = useMemo(() => {
    const term = query.trim().toLowerCase();
    return pack?.cards.filter(c => (filter === "all" || c.support.status === filter) &&
      (!term || c.name.toLowerCase().includes(term) || c.id.toLowerCase().includes(term))) ?? [];
  }, [pack, filter, query]);
  if (!pack) {
    return (
      <Page title={compact ? "Browse cards" : "Game info"}>
        {compact && onBack && <Button onClick={onBack}>Back to decks</Button>}
        <p>No game is loaded. Load one from Home.</p>
        <Button onClick={() => nav({ to: "/" })}>Home</Button>
      </Page>
    );
  }
  if (isGinPack(pack)) {
    return (
      <Page title={compact ? "Browse cards" : `${pack.title ?? pack.game} rules`}>
        {compact && onBack && <Button onClick={onBack}>Back to decks</Button>}
        <div className="gin-info">
          <article className="gin-info-rules" aria-label="How to play">
            <GinRulesText markdown={pack.rules_markdown} />
          </article>
          <aside className="gin-info-side">
            <div className="gin-info-card"><GinChoices title="Our rule choices" /></div>
            <section className="gin-info-card" aria-label="Details">
              <h2 className="gin-rules-head">Details</h2>
              <dl className="gin-info-facts">
                <dt>Players</dt>
                <dd>{pack.players}</dd>
                <dt>Cards</dt>
                <dd>{pack.deck_max} cards, our own generated faces</dd>
                <dt>Licence</dt>
                <dd>{pack.license}</dd>
              </dl>
            </section>
          </aside>
        </div>
      </Page>
    );
  }
  const counts = (["verified", "not-started", "needs-block"] as const).map((s) => [s, pack.cards.filter((c) => c.support.status === s).length] as const);
  const needs = pack.cards.filter((c) => c.support.status === "needs-block");
  const selected = pack.cards.find((c) => c.id === open);
  return (
    <Page title={compact ? "Browse cards" : "Game info"}>
      {compact && onBack && <div className="mb-3"><Button onClick={onBack}>Back to decks</Button></div>}
      {platform.native && (source?.kind === "private" || source?.kind === "folder") &&
        <div className="flex flex-wrap items-center gap-3">
          <Button disabled={loading || busy || downloading} onClick={refresh}>{loading ? "Refreshing…" : "Refresh local cards"}</Button>
          <span role="status" className="text-sm text-muted">{busy ? "Leave the table before refreshing." : downloading ? "Waiting for card images." :
            notice || "Read card data, images and decks from this Mac again."}</span>
        </div>}
      <Card title="Cards">
        <div className="catalog-tools">
          <input type="search" className="hub-field" placeholder="Search by name or card number…"
            aria-label="Search cards" value={query} onChange={e => { setQuery(e.target.value); setPage(0); }} />
          <label className="inline-flex items-center gap-2 text-sm">
            Show
            <select className="hub-field" value={filter} onChange={(e) => { setFilter(e.target.value as typeof filter); setPage(0); }}>
              <option value="all">all cards</option>
              <option value="verified">verified</option>
              <option value="not-started">not verified yet</option>
              <option value="needs-block">needs a building block</option>
            </select>
          </label>
        </div>
        <p role="status" className="gym-sub my-3">{cards.length.toLocaleString()} {cards.length === 1 ? "card" : "cards"}
          {cards.length === 0 && <> · <button className="underline" onClick={() => { setFilter("all"); setQuery(""); setPage(0); }}>Clear filters</button></>}
        </p>
        <ul className="catalog-cards">
          {cards.slice(page * 36, (page + 1) * 36).map((c) => (
            <li key={c.id}>
              <button type="button" onClick={() => setOpen(c.id)} aria-label={`${c.name}, ${c.kind}, ${LABEL[c.support.status]}`} aria-haspopup="dialog" className="rounded-lg text-left">
                <CardFace info={c} pack={pack} size="fill" />
              </button>
            </li>
          ))}
        </ul>
        {cards.length > 36 && <div className="mt-3 flex items-center gap-2">
          <Button disabled={page === 0} onClick={() => setPage(page - 1)}>Previous</Button>
          <span className="text-sm">{page + 1} / {Math.ceil(cards.length / 36)}</span>
          <Button disabled={(page + 1) * 36 >= cards.length} onClick={() => setPage(page + 1)}>Next</Button>
        </div>}
        {selected && <Sheet title={selected.name} onClose={() => setOpen(null)}>
          <div className="catalog-preview"><CardFace pack={pack} info={selected} size="fill" hideText /></div>
          {selected.text && <p className="mt-3">{cardRules(selected)}</p>}
          <p className="gym-sub mt-3">{selected.id} · {selected.kind} · {LABEL[selected.support.status]}
            {selected.response_only && " · Can only be played in a response window"}
          </p>
        </Sheet>}
      </Card>
      <details className="gym-panel catalog-info">
        <summary>Card support</summary>
        <p className="mb-2 text-sm text-muted">
          Every card carries a mark tied to the rules version. "Needs a building block" cards use an effect the engine does not have yet, so they cannot be played.
        </p>
        <ul className="mb-3 flex flex-wrap gap-3 text-sm">
          {counts.map(([s, n]) => (
            <li key={s} className="text-muted">
              {LABEL[s]}: <b>{n}</b>
            </li>
          ))}
        </ul>
        {needs.length > 0 && (
          <div className="mb-3 text-sm" aria-label="Cards that need a building block">
            <h3 className="font-semibold">Cannot be played yet</h3>
            <ul className="list-disc pl-5">
              {needs.map((c) => (
                <li key={c.id}>
                  {c.name} ({c.id}): missing {c.support.missing.join(", ")}
                </li>
              ))}
            </ul>
          </div>
        )}
      </details>
      <details className="gym-panel catalog-info">
        <summary>Game and rules</summary>
        <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1 text-sm">
          <dt className="text-muted">Pack</dt>
          <dd>
            {pack.pack_id} {pack.pack_version} {pack.bundled && "(included)"}
          </dd>
          <dt className="text-muted">Rules</dt>
          <dd>
            {pack.ruleset_id} {pack.ruleset_version}
          </dd>
          <dt className="text-muted">Rules source</dt>
          <dd>{pack.rules_source}</dd>
          <dt className="text-muted">Licence</dt>
          <dd>{pack.license}</dd>
          <dt className="text-muted">Card art</dt>
          <dd>{pack.art === "own-faces" ? "our own generated faces" : `${pack.art} (uses your own art folder from Game settings if you set one, otherwise our faces)`}</dd>
          <dt className="text-muted">Players</dt>
          <dd>{pack.players}</dd>
          <dt className="text-muted">Decks</dt>
          <dd>
            {pack.deck_min === pack.deck_max ? `${pack.deck_min} cards` : `${pack.deck_min} to ${pack.deck_max} cards`}, at most {pack.max_copies} copies of a card
          </dd>
          <dt className="text-muted">Turn limit</dt>
          <dd>{pack.turn_limit} turns</dd>
          <dt className="text-muted">Zones</dt>
          <dd>{pack.zones.map((z) => `${z.name} (${z.visibility}${z.capacity ? `, up to ${z.capacity}` : ""})`).join(", ")}</dd>
          <dt className="text-muted">Phases</dt>
          <dd>{pack.phases.join(" → ")}</dd>
        </dl>
      </details>
      <details className="gym-panel catalog-info">
        <summary>Decks</summary>
        <ul className="flex flex-col gap-2 text-sm">
          {pack.decks.map((d) => (
            <li key={d.id}>
              <b>{d.name}</b> ({d.size} cards): {d.cards.map(([id, n]) => `${n}x ${pack.cards.find((c) => c.id === id)?.name ?? id}`).join(", ")}
            </li>
          ))}
        </ul>
      </details>
    </Page>
  );
}
