import { useState } from "react";
import { Link } from "@tanstack/react-router";
import type { PackInfo } from "@tcggym/engine-client";
import { useAccount, useArt, useProfile, useServices, useSettings } from "../app/context.tsx";
import { ArtCard } from "../components/ArtCard.tsx";
import { BetaRulesSetting } from "../components/BetaRulesSetting.tsx";
import { BoardLookSettings } from "../components/BoardLookSettings.tsx";
import { CardPrintSettings } from "../components/CardPrintSettings.tsx";
import { cardAccess, COMMUNITY, CommunityCards, isCommunity, OnePieceCards } from "../components/OnePieceCards.tsx";
import { formatChoices } from "../lib/formats.ts";
import { field } from "./GameHub.tsx";

function PictureRow() {
  const account = useAccount(s => s.status);
  const pictures = useArt(s => s.pictureVersion);
  const [open, setOpen] = useState(false);
  const status = pictures === undefined ? "Checking…" : pictures ? "Installed" : account === null ? "Sign in to add" : "Not installed";
  return <div className="picture-row">
    <dt>Card pictures</dt>
    <dd><button type="button" aria-expanded={open} aria-controls="picture-tools" onClick={() => setOpen(!open)}>
      {status} · {open ? "Close" : "Manage"}
    </button></dd>
    <dd id="picture-tools" hidden={!open}>
      <OnePieceCards access={cardAccess(account)} noticed={account?.card_notice} />
    </dd>
  </div>;
}

function CasualFormat({ pack }: { pack: PackInfo }) {
  const { settings } = useServices();
  const formats = useSettings(s => s.casualFormats);
  const options = pack.formats?.filter(f => f.id !== pack.official_format);
  if (!options?.length) return null;
  return <>
    <label className="mt-3 block text-sm">Casual deck format
      <select className={field} value={formats[pack.pack_id] ?? ""}
        onChange={e => settings.getState().set({ casualFormats: { ...formats, [pack.pack_id]: e.target.value } })}>
        <option value="">Official rules default</option>
        {options.map(f => <option key={f.id} value={f.id}>{f.id} · {f.version}</option>)}
      </select>
    </label>
    <p className="gym-sub">Ranked games use the current format.</p>
  </>;
}

function TableSettings({ onePiece }: { onePiece: boolean }) {
  const { settings } = useServices();
  const set = settings.getState().set;
  const confirmEffectSkip = useSettings(s => s.confirmEffectSkip);
  const showAllMoves = useSettings(s => s.showAllMoves);
  const showPhaseInTurn = useSettings(s => s.showPhaseInTurn);
  const cardAnimations = useSettings(s => s.cardAnimations);
  const animSpeed = useSettings(s => s.animSpeed);
  return <>
    {onePiece && <label className="game-switch">
      <input type="checkbox" role="switch" checked={confirmEffectSkip} onChange={e => set({ confirmEffectSkip: e.target.checked })} />
      Confirm before skipping an effect
    </label>}
    <label className="game-switch">
      <input type="checkbox" role="switch" checked={showAllMoves} onChange={e => set({ showAllMoves: e.target.checked })} />
      Show all legal moves list
    </label>
    <label className="game-switch">
      <input type="checkbox" role="switch" checked={showPhaseInTurn} onChange={e => set({ showPhaseInTurn: e.target.checked })} />
      Show turn phases
    </label>
    <div className="flex flex-wrap items-center justify-between gap-2 mt-3">
      <label className="game-switch">
        <input type="checkbox" role="switch" checked={cardAnimations} onChange={e => set({ cardAnimations: e.target.checked })} />
        Card animations
      </label>
      <label className="flex items-center gap-2">Speed
        <select className="rounded-md border border-line px-2 py-1" value={animSpeed} disabled={!cardAnimations}
          onChange={e => set({ animSpeed: e.target.value as typeof animSpeed })} aria-label="Animation speed">
          <option value="slow">Slow (1.2 s)</option>
          <option value="normal">Normal (0.8 s)</option>
          <option value="fast">Fast (0.4 s)</option>
        </select>
      </label>
    </div>
    <p className="gym-sub">Cards glide between zones. You can use them while they move.</p>
    <details className="game-options">
      <summary>Card appearance <span className="gym-sub">Thickness, card back{onePiece && " and DON!! prints"}</span></summary>
      <CardPrintSettings onePiece={onePiece} />
    </details>
    <details className="game-options">
      <summary>Board <span className="gym-sub">Background, glass and opponent’s side</span></summary>
      <BoardLookSettings onePiece={onePiece} />
    </details>
  </>;
}

export function GameSettingsTab({ pack }: { pack: PackInfo | null }) {
  const { settings, platform } = useServices();
  const format = useProfile(s => pack && s.picks[pack.game]?.format);
  const soloClock = useSettings(s => s.soloClock);
  const advanced = useSettings(s => s.advanced);
  if (!pack) return <p className="gym-page">Choose a game first.</p>;
  const choices = formatChoices(pack);
  const selected = choices.find(c => c.id === format) ?? choices.find(c => c.id === pack.official_format) ?? choices[0];
  const [rules, data] = pack.pack_version.split("+");
  const document = pack.formats?.find(f => f.id === selected?.id)?.rules_version ?? pack.formats?.find(f => f.rules_version)?.rules_version;
  const onePiece = pack.game === "onepiece";
  const included = onePiece && pack.pack_id === "onepiece-ruleset";
  return <div className="gym-page">
    <section className="gym-panel game-settings" aria-label="Game settings">
      <h2>Game settings</h2>
      <dl className="stats-rows">
        {selected && <div><dt>Default format</dt><dd>{selected.label.replace(/ · Current$/, "")}</dd></div>}
        {!pack.family && <div><dt>Card list</dt><dd>{data?.startsWith("cards.") && data.slice(6) + " · "}{pack.cards.length.toLocaleString()} cards{isCommunity(pack.pack_version) && ` · ${COMMUNITY}`}</dd></div>}
        {included && platform.art?.pictures && <PictureRow />}
        <div><dt>Rules</dt><dd>{rules}{document && ` · CR ${document}`}</dd></div>
      </dl>
      {onePiece && pack.players === 2 && <>
        <label className="game-switch"><input type="checkbox" role="switch" checked={soloClock}
          onChange={e => settings.getState().set({ soloClock: e.target.checked })} />Use the official clock in Solo practice too</label>
        <p className="gym-sub">Official clock · 30 min + 5 min extra time</p>
      </>}
      {included && <BetaRulesSetting />}
      {!pack.family && <>
        {advanced && !onePiece && <CasualFormat pack={pack} />}
        {(onePiece || pack.layout) && <TableSettings onePiece={onePiece} />}
        <ArtCard />
        {included && advanced && platform.art?.cardData && <CommunityCards />}
      </>}
      <Link className="gym-sub underline" to="/settings">App settings</Link>
    </section>
  </div>;
}
