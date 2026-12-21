import { useEffect, useState } from "react";
import { includedGames } from "../lib/games.ts";
import { usesSharedPlaymat } from "../lib/shared-playmat.ts";
import { Link } from "@tanstack/react-router";
import type { PackInfo } from "@tcggym/engine-client";
import { useAccount, useArt, useProfile, useServices, useSettings } from "../app/context.tsx";
import { ArtCard } from "../components/ArtCard.tsx";
import { GymIcon } from "../components/GymIcon.tsx";
import { PictureSources } from "../components/PictureSources.tsx";
import "./game-settings.css";
import { BetaRulesSetting, ReleaseNotes } from "../components/BetaRulesSetting.tsx";
import { BoardLookSettings } from "../components/BoardLookSettings.tsx";
import { CardPrintSettings } from "../components/CardPrintSettings.tsx";
import { cardAccess, CardListNote, COMMUNITY, CommunityCards, isCommunity, OnePieceCards, PictureCredit } from "../components/OnePieceCards.tsx";
import { formatChoices } from "../lib/formats.ts";
import { field } from "./GameHub.tsx";

function GameUpdateCheck({ pack }: { pack: PackInfo }) {
  const { platform, updates } = useServices();
  const [checking, setChecking] = useState(false);
  const [result, setResult] = useState("");
  const source = includedGames.find(g => g.id === pack.pack_id);
  if (!platform.updater || !source || (source.feed && !platform.updater.checkGames)) return null;

  async function check() {
    setChecking(true);
    setResult("");
    try {
      if (source?.feed) {
        const notice = await updates.getState().checkGameFeeds();
        if (notice) updates.getState().gameUpdateFound(notice, false);
        setResult(notice && typeof notice !== "string"
          ? [notice.notice, `Card pictures ${notice.pictures.version} available`].filter(Boolean).join(" · ")
          : notice || "Up to date");
      } else {
        // Games distributed with the app follow the app release, never another game's feed.
        await updates.getState().check();
        const { status, info } = updates.getState();
        if (status === "current") setResult("Up to date");
        else if (info && status !== "error") setResult(`TCGgym ${info.version} available in App settings`);
        else setResult("Could not check for updates. Try again later.");
      }
    } catch {
      setResult("Could not check for updates. Try again later.");
    } finally {
      setChecking(false);
    }
  }

  return <div className="gym-sub flex flex-wrap items-baseline gap-2">
    <button type="button" className="underline underline-offset-2" disabled={checking} onClick={() => void check()}>
      {checking ? "Checking…" : "Check for updates"}
    </button>
    <span role="status">{result}</span>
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

function TableSettings({ onePiece, shared }: { onePiece: boolean; shared: boolean }) {
  const { settings } = useServices();
  const set = settings.getState().set;
  const confirmEffectSkip = useSettings(s => s.confirmEffectSkip);
  const showAllMoves = useSettings(s => s.showAllMoves);
  const showPhaseInTurn = useSettings(s => s.showPhaseInTurn);
  const logLayout = useSettings(s => s.logLayout);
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
    {shared && <fieldset className="grid gap-2 text-[13px]">
      <legend className="mb-2 font-semibold">Match log &amp; preview</legend>
      {([
        ["full", "A · Full log + overlay"],
        ["split", "B · Half log + preview spot"],
        ["adjustable", "C · Adjustable log + overlay"],
      ] as const).map(([layout, label]) => <label key={layout} className="flex items-center gap-2">
        <input type="radio" name="log-layout" checked={logLayout === layout}
          onChange={() => set({ logLayout: layout, splitLogExpanded: false })} />
        {label}
      </label>)}
    </fieldset>}
    <h3>Movement</h3>
    <label className="game-switch">
      <input type="checkbox" role="switch" checked={cardAnimations} onChange={e => set({ cardAnimations: e.target.checked })} />
      Card animations
    </label>
    <label className="game-switch">Animation speed
      <select className="rounded-md border border-line px-2 py-1" value={animSpeed} disabled={!cardAnimations}
        onChange={e => set({ animSpeed: e.target.value as typeof animSpeed })} aria-label="Animation speed">
        <option value="slow">Slow (1.2 s)</option>
        <option value="normal">Normal (0.8 s)</option>
        <option value="fast">Fast (0.4 s)</option>
      </select>
    </label>
    <p className="gym-sub">Cards glide between zones. You can use them while they move.</p>
  </>;
}

const pages = [
  ["General", "settings"], ["Rules & formats", "rules"], ["Card look", "cards"],
  ["Board", "board"], ["Card pictures", "picture"],
] as const;
type Page = typeof pages[number][0];

export function GameSettingsTab({ pack }: { pack: PackInfo | null }) {
  return pack ? <GameSettings key={pack.pack_id} pack={pack} /> : <p className="gym-page">Choose a game first.</p>;
}

function GameSettings({ pack }: { pack: PackInfo }) {
  const { settings, platform, art } = useServices();
  const account = useAccount(s => s.status);
  const requested = useArt(s => s.openPictures);
  const format = useProfile(s => s.picks[pack.game]?.format);
  const soloClock = useSettings(s => s.soloClock);
  const advanced = useSettings(s => s.advanced);
  const onePiece = pack.game === "onepiece";
  const included = includedGames.some(g => g.feed && g.id === pack.pack_id);
  const table = !pack.family && !!(onePiece || pack.layout);
  const clock = pack.life_tiebreaks && pack.players === 2;
  const available = pages.filter(([name]) => name === "General" ? table || clock :
    name === "Rules & formats" || (name === "Card pictures" ? !pack.family : table));
  const [page, setPage] = useState<Page>(available[0]![0]);
  const [links, setLinks] = useState<{ rules: string | null; cards: string | null } | null>(null);
  useEffect(() => {
    if (requested && !pack.family) {
      setPage("Card pictures");
      art.setState({ openPictures: false });
    }
  }, [requested, art, pack.family]);
  useEffect(() => {
    let live = true;
    setLinks(null);
    if (included && page === "Rules & formats") void platform.updater?.releasePages?.(pack.pack_id, pack.pack_version)
      .then(value => { if (live) setLinks(value); }, () => {});
    return () => { live = false; };
  }, [platform, page, included, pack.pack_id, pack.pack_version]);
  const choices = formatChoices(pack);
  const selected = choices.find(c => c.id === format) ?? choices.find(c => c.id === pack.official_format) ?? choices[0];
  const [rules, data] = pack.pack_version.split("+");
  const document = pack.formats?.find(f => f.id === selected?.id)?.rules_version ?? pack.formats?.find(f => f.rules_version)?.rules_version;
  return <section className="gym-page game-settings" aria-label="Game settings">
    <div className="settings-title">
      <h1>Game settings</h1>
      <Link className="gym-sub underline" to="/settings">App settings</Link>
    </div>
    <div className="game-settings-grid">
      <nav aria-label="Game settings pages">
        {available.map(([name, icon]) => <button key={name} type="button" aria-current={name === page ? "page" : undefined}
          onClick={() => setPage(name)}><GymIcon name={icon} />{name}</button>)}
      </nav>
      <div className="gym-panel game-settings-page">
        {page !== "Card pictures" && <div className="settings-title">
          <h2>{page}</h2>
          {page === "Rules & formats" && <GameUpdateCheck pack={pack} />}
        </div>}
        {included && platform.art?.cardData && page !== "Rules & formats" && <CardListNote missingOnly />}
        {page === "General" && <>
          {table && <TableSettings onePiece={onePiece} shared={usesSharedPlaymat(pack)} />}
          {clock && <>
            <h3>Solo practice</h3>
            <label className="game-switch"><input type="checkbox" role="switch" checked={soloClock}
              onChange={e => settings.getState().set({ soloClock: e.target.checked })} />Use the official clock in Solo practice too</label>
            <p className="gym-sub">Official clock · 30 min + 5 min extra time</p>
          </>}
        </>}
        {page === "Rules & formats" && <>
          <dl className="stats-rows">
            {selected && <div><dt>Default format</dt><dd>{selected.label.replace(/ · Current$/, "")}</dd></div>}
            {!pack.family && <div><dt>Card list</dt><dd>{data?.startsWith("cards.") && data.slice(6) + " · "}{pack.cards.length.toLocaleString()} cards{isCommunity(pack.pack_version) && ` · ${COMMUNITY}`}<ReleaseNotes url={links?.cards} /></dd></div>}
            <div><dt>Rules</dt><dd>{rules}{document && ` · CR ${document}`}<ReleaseNotes url={links?.rules} /></dd></div>
          </dl>
          {included && platform.art?.cardData && <CardListNote />}
          {included && platform.updater?.previewCards && <>
            <h3>Test formats</h3>
            <BetaRulesSetting packId={pack.pack_id} />
          </>}
          {!pack.family && advanced && !onePiece && <CasualFormat pack={pack} />}
          {included && advanced && platform.art?.cardData && <CommunityCards />}
        </>}
        {page === "Card look" && <CardPrintSettings onePiece={onePiece} />}
        {page === "Board" && <BoardLookSettings onePiece={onePiece} />}
        {page === "Card pictures" && (platform.art?.sources ?
          <PictureSources pack={pack} hosted={included && !!platform.art.pictures} credit={onePiece ? <PictureCredit /> : null} /> :
          <ArtCard credit={onePiece ? <PictureCredit /> : null} picturePack={included && platform.art?.pictures
            ? open => <OnePieceCards packId={pack.pack_id} checkUpdates={open} access={cardAccess(account)} noticed={account?.card_notice} />
            : null} />)}
      </div>
    </div>
  </section>;
}
