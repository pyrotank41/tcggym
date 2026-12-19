import { useEffect, useState } from "react";
import { useArt, useGame, useLibrary, useServices, useUpdates } from "../app/context.tsx";
import type { Account } from "./AccountCard.tsx";
import type { CardDataStatus } from "../stores/art.ts";
import { Button, ErrorNote } from "./Ui.tsx";

// The card list comes with the app (public, no sign-in). Pictures follow the online-play rule:
// signed in, current agreement accepted, not blocked or banned. No invitation is needed.
export type CardAccess = "ready" | "signed_out" | "agreement" | "unavailable" | "unknown";
type AccountFlags = { accepted: boolean; one_piece: boolean } | null | undefined;
export function cardAccess(status: AccountFlags): CardAccess {
  if (status === undefined) return "unknown";
  if (status === null) return "signed_out";
  if (!status.accepted) return "agreement";
  return status.one_piece ? "ready" : "unavailable";
}
// Bump together with tcggym_private.current_card_notice in the database. A new
// version shows the notice again, including before an update.
export const CARD_NOTICE = "card-notice-1";
// The download refusal for an account without the current notice. It reopens the notice.
export const NOTICE_REQUIRED = "Accept the One Piece card notice to add the card pictures.";
export const NOT_INSTALLED = "The One Piece card list isn't installed yet. You can play the practice decks. It's added automatically when you're online.";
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
function useCardData(): CardDataStatus | null | undefined {
  const { art, platform } = useServices();
  const revision = useLibrary(s => s.gameRevision);
  const data = useArt(s => s.cardData);
  const load = platform.art?.cardData;
  useEffect(() => {
    if (!load) return;
    let active = true;
    void load({ type: "status" }).then(d => { if (active) art.setState({ cardData: d }); }, () => { if (active) art.setState({ cardData: null }); });
    return () => { active = false; };
  }, [art, load, revision]);
  return data;
}

function CardListLine({ data }: { data: CardDataStatus }) {
  if (data.community && data.problem) return <p role="status">{data.problem} New games use the official card list{data.version ? ` ${data.version}` : ""}.</p>;
  if (data.community) return <p role="status"><strong>{COMMUNITY}</strong> · version {data.community.version}, {data.community.count.toLocaleString()} cards. Enable the advanced panel in app Settings, then remove it under Game settings → Community card source to return to the official card list.</p>;
  if (data.version) return <p role="status">One Piece card list {data.version} comes with the app. No sign-in needed. It updates automatically and works offline.</p>;
  return <p role="status">{NOT_INSTALLED}</p>;
}

export function OnePieceCards({ access, noticed }: { access?: CardAccess; noticed?: boolean }) {
  const { art, platform } = useServices();
  const [checked, setChecked] = useState<CardAccess>("unknown");
  const [confirm, setConfirm] = useState(false);
  // undefined: not known yet; the server decides and the notice opens on its refusal.
  const [accepted, setAccepted] = useState<boolean>();
  const [checkedNotice, setCheckedNotice] = useState<boolean>();
  const [notice, setNotice] = useState(false);
  const { pictureVersion, pictureProgress, pictureMessage } = useArt(s => s);
  const data = useCardData();
  const pictures = platform.art?.pictures;
  const busy = useArt(s => s.kind === "running");
  const inHub = access === undefined;
  useEffect(() => {
    if (!pictures) return;
    let active = true;
    if (pictureVersion === undefined && !pictureProgress) {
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
  }, [art, pictures, pictureVersion, platform, inHub]);
  // The hub only speaks up when something is missing: no card list, a community source, or no pictures.
  const listNeedsNote = !!data && (!data.version || !!data.community);
  const showPictures = !!pictures && !(inHub && pictureVersion && !pictureProgress);
  if (inHub && !listNeedsNote && !showPictures) return null;
  const state = access ?? checked;
  const ready = state === "ready";
  const note = ready ? "Add the card pictures for offline play." : notes[state];
  const noticeAccepted = accepted ?? noticed ?? checkedNotice;
  function add() {
    if (busy) return;
    if (noticeAccepted) void run("install");
    else { art.setState({ pictureMessage: null }); setNotice(true); }
  }
  async function run(action: "install" | "remove") {
    if (!pictures || busy) return;
    setConfirm(false);
    art.setState({ kind: "running", pictureMessage: null, pictureProgress: {
      phase: action === "remove" ? "Removing" : "Connecting", done: 0, total: 0,
    } });
    try {
      const version = await pictures(action, pictureProgress => art.setState({ pictureProgress }));
      art.setState(s => ({ pictureVersion: version, revision: s.revision + 1 }));
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      if (message === NOTICE_REQUIRED) {
        // Not accepted on the server, or the notice changed since: ask again.
        setAccepted(false);
        setNotice(true);
      } else art.setState({ pictureMessage: message });
    } finally {
      art.setState({ kind: "idle", pictureProgress: null });
    }
  }
  return <div className="picture-settings my-3 flex flex-col gap-2 rounded-lg border border-line bg-surface p-3 text-sm">
    <strong>One Piece cards</strong>
    {data && (!inHub || listNeedsNote) && <CardListLine data={data} />}
    {showPictures && <>
      {pictureVersion && <p role="status">Pictures {pictureVersion} installed. They work offline.</p>}
      {pictureProgress ? <div role="status">
        {pictureProgress.phase}… {pictureProgress.total > 0 && Math.floor(100 * pictureProgress.done / pictureProgress.total) + "%"}
        <progress className="w-full" aria-label={pictureProgress.phase} max={pictureProgress.total || 1}
          value={pictureProgress.total ? pictureProgress.done : undefined} />
      </div> : confirm ? <>
        <p>Remove the card pictures? Your card list, decks, saves and your own art stay here.</p>
        <div className="flex gap-2">
          <Button disabled={busy} kind="danger" onClick={() => void run("remove")}>Confirm removal</Button>
          <Button onClick={() => setConfirm(false)}>Cancel</Button>
        </div>
      </> : <>
        {!pictureVersion && note && <p>{note}</p>}
        <div className="flex flex-wrap gap-2">
          {ready && pictureVersion !== undefined && <Button disabled={busy || notice} kind="primary" onClick={add}>
            {pictureVersion ? "Update One Piece pictures" : "Add One Piece pictures"}
          </Button>}
          {pictureVersion && <Button disabled={busy} onClick={() => setConfirm(true)}>Remove pictures</Button>}
        </div>
        {ready && pictureVersion !== undefined && <p className="text-xs text-muted">The download is about 400 MB.</p>}
      </>}
    </>}
    {notice && <CardNotice account={platform.account} onCancel={() => setNotice(false)} onAccepted={() => {
      setAccepted(true);
      setNotice(false);
      void run("install");
    }} />}
    <ErrorNote message={pictureMessage} />
    <p className="text-xs text-muted">Card pictures and names belong to their respective owners. TCGgym is unofficial and is not affiliated with Bandai or the rights holders.</p>
  </div>;
}

/** Shown before the first picture download of each notice version. Cancel downloads nothing. */
function CardNotice({ account, onCancel, onAccepted }: { account?: Account; onCancel(): void; onAccepted(): void }) {
  const [ticked, setTicked] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function accept() {
    setSaving(true);
    setError(null);
    try {
      if (!account) throw new Error(notes.signed_out);
      // The server records the version and time. Downloads stay closed until it does.
      await account({ type: "card_notice", notice: CARD_NOTICE, confirmed: true });
      onAccepted();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setSaving(false);
    }
  }
  return <dialog open aria-labelledby="card-notice-title" aria-describedby="card-notice-text"
    onKeyDown={e => { if (e.key === "Escape" && !saving) onCancel(); }}
    className="fixed inset-0 z-50 m-auto w-[min(440px,92vw)] rounded-xl border-2 border-accent bg-surface p-4 text-ink shadow-lg">
    <h2 id="card-notice-title" className="font-semibold">Before you add the One Piece card pictures</h2>
    <div id="card-notice-text" className="mt-1 flex flex-col gap-2 text-sm">
      <p>TCGgym is an unofficial practice tool. It is not affiliated with, endorsed or sponsored by Bandai or the One Piece rights holders.</p>
      <p>Card pictures belong to their respective owners. They’re provided for personal practice only. Don’t sell or redistribute them.</p>
    </div>
    <label className="mt-3 flex items-center gap-2 text-sm">
      <input type="checkbox" autoFocus disabled={saving} checked={ticked} onChange={e => setTicked(e.target.checked)} />
      I understand
    </label>
    <ErrorNote message={error} />
    <div className="mt-3 flex flex-wrap gap-2">
      <Button kind="primary" disabled={!ticked || saving} onClick={() => void accept()}>Add pictures</Button>
      <Button disabled={saving} onClick={onCancel}>Cancel</Button>
    </div>
  </dialog>;
}

/** Game settings (advanced panel): play with a card package from someone else. Loaded once, never updated, never verified. */
export function CommunityCards() {
  const { art, platform, library } = useServices();
  const data = useCardData();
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
      if (!next.waiting) {
        library.setState(s => ({ gameRevision: s.gameRevision + 1 }));
        if (library.getState().pack?.pack_id === "onepiece-ruleset") await library.getState().loadIncluded();
      }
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
