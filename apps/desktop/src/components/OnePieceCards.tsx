import { useEffect, useState, type ReactNode } from "react";
import { useAccount, useArt, useGame, useLibrary, useServices, useSettings, useUpdates } from "../app/context.tsx";
import type { Account } from "./AccountCard.tsx";
import type { CardDataStatus, Transfer } from "../stores/art.ts";
import { GymIcon } from "./GymIcon.tsx";
import { Button, ErrorNote } from "./Ui.tsx";

// The card list is public. Pictures follow the online-play rule:
// signed in, current agreement accepted, not blocked or banned. No invitation is needed.
export type CardAccess = "ready" | "signed_out" | "agreement" | "unavailable" | "unknown";
type AccountFlags = { accepted: boolean; one_piece: boolean } | null | undefined;
export function cardAccess(status: AccountFlags): CardAccess {
  if (status === undefined) return "unknown";
  if (status === null) return "signed_out";
  if (!status.accepted) return "agreement";
  return status.one_piece ? "ready" : "unavailable";
}
// Older servers only return an acceptance flag and keep their original wording.
export const SOURCE_NOTICE = "card-notice-2";
export const CARD_NOTICE = "card-notice-1";
// The download refusal for an account without the current notice. It reopens the notice.
export const NOTICE_REQUIRED = "Accept the One Piece card notice to add the card pictures.";
export const NOT_INSTALLED = "Download the One Piece card list to build and import decks. Card pictures are separate.";
export const COMMUNITY = "Community card source, not verified by TCGgym";
const notes: Record<Exclude<CardAccess, "ready">, string> = {
  signed_out: "Sign in to add One Piece card pictures.",
  agreement: "Accept the agreement in Settings to add One Piece card pictures.",
  unavailable: "One Piece card pictures aren't available for this account.",
  unknown: "",
};

/** `0.1.1+community.abc…` names a community card source. */
export const isCommunity = (packVersion?: string | null) => !!packVersion?.includes("+community.");

/** The installed card list, read once per library change. */
function useCardData(enabled = true): CardDataStatus | null | undefined {
  const { art, platform } = useServices();
  const revision = useLibrary(s => s.gameRevision);
  const data = useArt(s => s.cardData);
  const load = platform.art?.cardData;
  useEffect(() => {
    if (!enabled || !load) return;
    let active = true;
    void load({ type: "status" }).then(d => { if (active) art.setState({ cardData: d }); }, () => { if (active) art.setState({ cardData: null }); });
    return () => { active = false; };
  }, [art, enabled, load, revision]);
  return data;
}

export function CardListNote({ missingOnly = false } = {}) {
  const data = useCardData();
  if (missingOnly && (data?.version || data?.community)) return null;
  if (data === null) return <CardListDownload />;
  return data ? <CardListLine data={data} /> : null;
}

function CardListLine({ data }: { data: CardDataStatus }) {
  if (data.community && data.problem) return <p role="status">{data.problem} New games use the official card list{data.version ? ` ${data.version}` : ""}.</p>;
  if (data.community) return <p role="status"><strong>{COMMUNITY}</strong> · version {data.community.version}, {data.community.count.toLocaleString()} cards. Enable the advanced panel in app Settings, then remove it under Game settings → Rules & formats → Community card source to return to the official card list.</p>;
  if (data.version) return null;
  return <CardListDownload />;
}

function CardListDownload() {
  const { updates, platform, art } = useServices();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function download() {
    const status = platform.art?.cardData;
    if (!status || busy) return;
    setBusy(true);
    setError("");
    try {
      // Use the same verified download and idle refresh as automatic updates.
      const result = await updates.getState().checkGameFeeds();
      if (result) updates.getState().gameUpdateFound(result, false);
      const next = await status({ type: "status" });
      art.setState({ cardData: next });
      if (!next.version) {
        const note = typeof result === "string" ? result : result?.notice;
        setError(note?.startsWith("Update TCGgym") ? note : "The card list is still missing. Check your connection and try again.");
      }
    } catch {
      setError("Couldn’t download the card list. Check your connection and try again.");
    } finally {
      setBusy(false);
    }
  }
  return <div className="my-3 flex flex-wrap items-center gap-3 rounded-lg border border-line bg-surface p-3">
    <p className="min-w-48 flex-1 text-sm">{NOT_INSTALLED}</p>
    {platform.updater?.checkGames && <Button kind="primary" disabled={busy} onClick={() => void download()}>
      {busy ? "Downloading…" : "Download card list"}
    </Button>}
    {error && <p className="text-bad text-sm" role="alert">{error}</p>}
  </div>;
}

export function PictureCredit() {
  return <>
    <strong>TCGgym is unofficial and does not own the artwork.</strong>
    <p>ONE PIECE CARD GAME is published by Bandai. Artwork belongs to its respective rights holders. © Eiichiro Oda/Shueisha, Toei Animation.</p>
  </>;
}

export function OnePieceCards({ access, noticed, checkUpdates, packId, compact, picker }: { picker?: (controls: ReactNode) => ReactNode; compact?: boolean; packId?: string; access?: CardAccess; noticed?: boolean; checkUpdates?: boolean }) {
  const { art, platform, settings, updates } = useServices();
  const preferences = useSettings(s => s.pictureUpdates);
  const pending = useArt(s => s.pendingPictures);
  const [checked, setChecked] = useState<CardAccess>("unknown");
  const [confirm, setConfirm] = useState(false);
  // undefined: not known yet; the server decides and the notice opens on its refusal.
  const accountStatus = useAccount(s => s.status);
  const [accepted, setAccepted] = useState<boolean>();
  useEffect(() => setAccepted(undefined), [accountStatus?.public_id, accountStatus?.card_notice_version]);
  const [checkedNotice, setCheckedNotice] = useState<boolean>();
  const [notice, setNotice] = useState(false);
  const { pictureVersion, pictureProgress, pictureMessage } = useArt(s => s);
  const inHub = access === undefined;
  const data = useCardData(inHub);
  const pictures = platform.art?.pictures;
  const busy = useArt(s => s.kind === "running");
  useEffect(() => {
    if (!pictures) return;
    let active = true;
    if (pictureVersion === undefined && !pictureProgress && !pending) {
      void pictures("status", () => {}).then(v => {
        if (active && !art.getState().pictureProgress) art.setState({ pictureVersion: v });
      }, () => { if (active) art.setState({ pictureMessage: "Could not check installed card pictures." }); });
    }
    if (inHub && !pictureVersion) {
      void platform.account?.({ type: "status" }).then(s => {
        if (active) { setChecked(cardAccess(s)); setCheckedNotice(s?.card_notice); }
      }, () => { if (active) setChecked("unknown"); });
    }
    return () => { active = false; };
  }, [art, pictures, pictureVersion, platform, inHub, pending]);
  const pictureCheck = useUpdates(s => s.pictureCheck);
  const [update, setUpdate] = useState<"current" | "available" | "failed">();
  useEffect(() => {
    setUpdate(undefined);
    if (!checkUpdates || pending || access !== "ready" || !pictures || !pictureVersion) return;
    let active = true;
    void pictures("check", () => {}).then(
      newer => { if (active) setUpdate(newer ? "available" : "current"); },
      () => { if (active) setUpdate("failed"); },
    );
    return () => { active = false; };
  }, [checkUpdates, access, pictures, pictureVersion, pictureCheck, pending]);
  // The hub only speaks up when something is missing: no card list, a community source, or no pictures.
  const listNeedsNote = !!data && (!data.version || !!data.community);
  const showPictures = !!pictures && !(inHub && pictureVersion && !pictureProgress);
  if (inHub && !listNeedsNote && !showPictures) return null;
  const state = access ?? checked;
  const ready = state === "ready";
  const canDownload = ready && (pictureVersion === null || update === "available");
  const note = ready ? "Add the card pictures for offline play." : notes[state];
  const noticeAccepted = accepted ?? noticed ?? checkedNotice;
  function add() {
    if (busy) return;
    if (noticeAccepted) void run("install");
    else { art.setState({ pictureMessage: null }); setNotice(true); }
  }
  async function run(action: "install" | "remove") {
    if (!pictures || busy || pending) return;
    setConfirm(false);
    try {
      await art.getState().changePictures(action === "install" && pictureVersion ? "stage" : action);
      updates.setState({ pictureOffer: null });
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      if (message === NOTICE_REQUIRED) {
        // Not accepted on the server, or the notice changed since: ask again.
        await platform.account?.({ type: "status" }).catch(() => {});
        setAccepted(false);
        setNotice(true);
      } else art.setState({ pictureMessage: message });
    }
  }
  const dialog = notice && <CardNotice account={platform.account} onCancel={() => setNotice(false)} onAccepted={() => {
    setAccepted(true);
    setNotice(false);
    void run("install");
  }} />;
  // Replace the source chooser while asking for consent. Only one dialog
  // should be visible and receiving keyboard input.
  if (picker && dialog) return dialog;
  const controls = <div className={compact ? "hosted-actions" : "picture-settings my-3 flex flex-col gap-2 rounded-lg border border-line bg-surface p-3 text-sm"}>
    {!compact && <strong>{inHub ? "One Piece cards" : "Picture pack"}</strong>}
    {inHub && data && <CardListLine data={data} />}
    {showPictures && <>
      {!compact && pictureVersion && <p role="status">Pictures {pictureVersion} installed. They work offline.</p>}
      {!compact && !inHub && packId && pictureVersion && <label className="game-switch">
        <input type="checkbox" role="switch" checked={preferences[packId]?.automatic === true}
          onChange={e => settings.getState().set({ pictureUpdates: {
            ...preferences, [packId]: { automatic: e.target.checked },
          } })} />
        Update pictures automatically
      </label>}
      {pictureProgress ? <PictureProgress progress={pictureProgress} /> : pending ?
        <p role="status">Opening pictures…</p> : confirm ? <>
        <p>Remove the card pictures? Your card list, decks, saves and your own art stay here.</p>
        <div className="flex gap-2">
          <Button disabled={busy} kind="danger" onClick={() => void run("remove")}>Confirm removal</Button>
          <Button onClick={() => setConfirm(false)}>Cancel</Button>
        </div>
      </> : <>
        {!pictureVersion && note && !(picker && ready) && <p>{note}</p>}
        <div className="flex flex-wrap items-center gap-2">
          {ready && pictureVersion && update !== "available" && <span role="status" className="gym-sub">
            {update === "current" ? "Up to date" : update === "failed" ? "Couldn’t check for updates." : "Checking for updates…"}
          </span>}
          {canDownload && <Button disabled={busy || notice} kind="primary" onClick={add}>
            {pictureVersion ? "Update" : picker ? <>
              <GymIcon name="download" />Download from TCGgym <span className="picture-size">About 400&nbsp;MB</span>
            </> : compact ? "Add pictures" : "Add One Piece pictures"}
          </Button>}
          {pictureVersion && <Button disabled={busy} onClick={() => setConfirm(true)}>{compact ? "Remove" : "Remove pictures"}</Button>}
        </div>
        {canDownload && !picker && (!compact || !pictureVersion) && <p className="text-xs text-muted">The download is about 400 MB.</p>}
      </>}
    </>}
    {dialog}
    <ErrorNote message={pictureMessage} />
    {inHub && <p className="text-xs text-muted">Card pictures and names belong to their respective owners. TCGgym is unofficial and is not affiliated with Bandai or the rights holders.</p>}
  </div>;
  return picker ? picker(controls) : controls;
}

export function PictureProgress({ progress }: { progress: Transfer }) {
  return <div role="status">
    {progress.phase}… {progress.total > 0 && Math.floor(100 * progress.done / progress.total) + "%"}
    <progress className="w-full" aria-label={progress.phase} max={progress.total || 1}
      value={progress.total ? progress.done : undefined} />
  </div>;
}

/** Shown before the first picture download of each notice version. Cancel downloads nothing. */
export function CardNotice({ account, local, onCancel, onAccepted }: { local?: boolean; account?: Account; onCancel(): void; onAccepted(): void }) {
  const current = useAccount(s => s.status?.card_notice_version);
  const revised = local || current === SOURCE_NOTICE;
  const [ticked, setTicked] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function accept() {
    setSaving(true);
    setError(null);
    try {
      if (local) { onAccepted(); return; }
      if (!account) throw new Error(notes.signed_out);
      // The server records the version and time. Downloads stay closed until it does.
      await account({ type: "card_notice", notice: revised ? SOURCE_NOTICE : CARD_NOTICE, confirmed: true });
      onAccepted();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setSaving(false);
    }
  }
  return <div className="fixed inset-0 z-50 bg-black/50"><dialog open aria-labelledby="card-notice-title" aria-describedby="card-notice-text"
    onKeyDown={e => { if (e.key === "Escape" && !saving) onCancel(); }}
    className="fixed inset-0 z-50 m-auto w-[min(440px,92vw)] rounded-xl border-2 border-accent bg-surface p-4 text-ink shadow-lg">
    <h2 id="card-notice-title" className="font-semibold">{revised ? "Before you add pictures" : "Before you add the One Piece card pictures"}</h2>
    <div id="card-notice-text" className="mt-1 flex flex-col gap-2 text-sm">
      {revised ? <>
        <p>TCGgym is unofficial. All card artwork belongs to its respective rights holders.</p>
        <p>Picture sources may change or become unavailable at any time, including at the request of rights holders.</p>
        <p>Pictures are stored locally on your computer for personal practice only. Do not sell or redistribute them.</p>
      </> : <>
      <p>TCGgym is an unofficial practice tool. It is not affiliated with, endorsed or sponsored by Bandai or the One Piece rights holders.</p>
      <p>Card pictures belong to their respective owners. They’re provided for personal practice only. Don’t sell or redistribute them.</p>
      </>}
    </div>
    <label className="mt-3 flex items-center gap-2 text-sm">
      <input type="checkbox" autoFocus disabled={saving} checked={ticked} onChange={e => setTicked(e.target.checked)} />
      I understand
    </label>
    <ErrorNote message={error} />
    <div className="mt-3 flex flex-wrap gap-2">
      {revised && <Button className="ml-auto" disabled={saving} onClick={onCancel}>Cancel</Button>}
      <Button kind="primary" disabled={!ticked || saving} onClick={() => void accept()}>{revised ? "Confirm" : "Add pictures"}</Button>
      {!revised && <Button disabled={saving} onClick={onCancel}>Cancel</Button>}
    </div>
  </dialog></div>;
}

/** Game settings (advanced panel): play with a card package from someone else. Loaded once, never updated, never verified. */
export function CommunityCards() {
  const { art, platform, library } = useServices();
  const data = useArt(s => s.cardData);
  const [link, setLink] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const live = useGame(s => !!s.handover || (!!s.snapshot && s.snapshot.status !== "over"));
  const room = useUpdates(s => s.roomActive);
  const tool = platform.art?.cardData;
  if (!tool) return null;
  async function change(action: Parameters<NonNullable<typeof tool>>[0]) {
    if (!tool) return;
    setBusy(true);
    setError(null);
    try {
      const next = await tool(action);
      art.setState({ cardData: next });
      if (!next.waiting) await library.getState().refreshIncluded();
      if (action.type === "community_link") setLink("");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }
  const blocked = busy || live || room;
  return <details className="game-options">
    <summary>Community card source</summary>
    <div className="flex flex-col gap-2 text-sm">
      <p>Play One Piece with a card package from someone else, instead of the official card list. TCGgym doesn’t check or update it, and online rooms don’t have it.</p>
      {data?.community ? <>
        <p role="status"><strong>{COMMUNITY}</strong> · version {data.community.version}, {data.community.count.toLocaleString()} cards{data.waiting && ". It applies at your next game"}.</p>
        {data.problem && <p role="alert">{data.problem}</p>}
        <Button disabled={blocked} onClick={() => void change({ type: "community_remove" })}>Remove community source</Button>
      </> : <>
        <Button disabled={blocked} onClick={() => void change({ type: "community_file" })}>Choose a card package file…</Button>
        <form className="flex flex-wrap items-end gap-2" onSubmit={e => { e.preventDefault(); if (link.trim()) void change({ type: "community_link", link: link.trim() }); }}>
          <label className="flex flex-col gap-1">Or a direct HTTPS link to a .tar file
            <input className="rounded-md border border-line bg-surface px-2 py-1.5" type="url" value={link} disabled={blocked} onChange={e => setLink(e.target.value)} />
          </label>
          <Button disabled={blocked || !link.trim()} type="submit">Load from link</Button>
        </form>
      </>}
      {(live || room) && <p>Finish your match before changing the card source.</p>}
      <ErrorNote message={error} />
    </div>
  </details>;
}
