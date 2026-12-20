import { useEffect, useRef, useState, type ReactNode } from "react";
import type { PackInfo } from "@tcggym/engine-client";
import { useAccount, useArt, useServices, useSettings } from "../app/context.tsx";
import type { PictureSource, SourceEdit, LibraryInfo } from "../stores/art.ts";
import { cardAccess, CardNotice, OnePieceCards, PictureProgress, SOURCE_NOTICE } from "./OnePieceCards.tsx";
import { Button, ErrorNote } from "./Ui.tsx";
import { GymIcon } from "./GymIcon.tsx";
import { LINKS } from "../lib/links.ts";
import { Sheet } from "./Sheet.tsx";

const labels = { hosted: "Default source", file: "File", folder: "Folder", link: "Link", library: "Library", game: "Game" };
const hosting = "Unofficial source hosted by TCGgym. It may be removed if rights holders ask.";
const cachedNotice = "tcggym.pictureNotice";
const guestAccepted = "tcggym.localPictureAcceptance";
function remembered(key: string) {
  try { return localStorage.getItem(key) === SOURCE_NOTICE; } catch { return false; }
}
function remember(key: string) {
  try { localStorage.setItem(key, SOURCE_NOTICE); } catch { /* Ask again on next use. */ }
}

export function PictureSources({ pack, hosted, credit }: { pack: PackInfo; hosted: boolean; credit: ReactNode }) {
  const { art, platform, settings } = useServices();
  const folder = useSettings(s => s.artFolder);
  const preferences = useSettings(s => s.pictureUpdates);
  const account = useAccount(s => s.status);
  const { revision, kind, transfer, receipt, error, progress, pendingPictures, pictureProgress, pictureMessage, outcome } = useArt(s => s);
  const tools = platform.art!;
  const [list, setList] = useState<PictureSource[]>();
  const [info, setInfo] = useState<LibraryInfo>();
  const [editing, setEditing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [add, setAdd] = useState(false);
  const [guideFailed, setGuideFailed] = useState(false);
  const [remove, setRemove] = useState<PictureSource>();
  const [link, setLink] = useState<string | null>(null);
  const [replace, setReplace] = useState<string>();
  const [drag, setDrag] = useState<string>();
  const [target, setTarget] = useState<string>();
  const [ask, setAsk] = useState<(() => void) | null>(null);
  const [announcement, announce] = useState("");
  const request = useRef(0);
  const active = useRef(true);
  useEffect(() => {
    active.current = true;
    return () => { active.current = false; };
  }, []);
  const handles = useRef(new Map<string, HTMLButtonElement>());
  const busy = editing || kind === "running";
  const packId = pack.pack_id;
  const installed = list?.some(s => s.kind === "hosted");
  useEffect(() => {
    if (pendingPictures || pictureProgress) setAdd(false);
  }, [pendingPictures, pictureProgress]);

  async function edit(action: SourceEdit) {
    const seq = ++request.current;
    setEditing(true);
    setProblem(null);
    try {
      const next = await tools.sources!(packId, folder, action);
      if (seq !== request.current) return;
      setList(next);
      if (hosted && !art.getState().pendingPictures && !art.getState().pictureProgress) {
        art.setState({ pictureVersion: next.find(s => s.kind === "hosted")?.version ?? null });
      }
      if (action.type === "move" || action.type === "remove") {
        art.setState(s => ({ revision: s.revision + 1 }));
        if (action.type === "move") {
          const i = next.findIndex(s => s.id === action.id);
          announce(next[i]?.name + ", position " + (i + 1) + " of " + next.length);
          requestAnimationFrame(() => handles.current.get(action.id)?.focus());
        }
      }
    } catch (e) {
      if (seq === request.current) setProblem(e instanceof Error ? e.message : String(e));
    } finally {
      if (seq === request.current) setEditing(false);
    }
  }

  useEffect(() => {
    void edit({ type: "list" });
    return () => { request.current++; };
  }, [tools, packId, folder, revision]);
  useEffect(() => {
    if (!list || !tools.library) return;
    let live = true;
    void tools.library(packId, folder).then(data => { if (live) setInfo(data); }, () => {});
    return () => { live = false; };
  }, [list, tools, folder, packId]);
  useEffect(() => {
    if (account?.card_notice_version === SOURCE_NOTICE) remember(cachedNotice);
  }, [account]);

  // The existing server gates only hosted downloads. After the notice change,
  // also ask before copying a local file, a folder or a third-party download.
  async function consent(start: () => void) {
    if (busy) return;
    setEditing(true);
    try {
      let version = account?.card_notice_version;
      if (!account && !remembered(cachedNotice)) version = await tools.noticeVersion?.().catch(() => null) ?? undefined;
      if (!active.current) return;
      if (version === SOURCE_NOTICE) remember(cachedNotice);
      const current = version === SOURCE_NOTICE || (!account && remembered(cachedNotice));
      if (current && !(account ? account.card_notice : remembered(guestAccepted))) setAsk(() => start);
      else start();
    } finally { setEditing(false); }
  }

  function choose(type: "folder" | "import" | "download" | "game", id?: string) {
    setAdd(false);
    if (type === "download") { setReplace(id); setLink(""); return; }
    void consent(() => {
      if (type === "game") void art.getState().start(pack, { again: !!id });
      else void art.getState().movePackage(type, pack, undefined, id);
    });
  }
  function move(id: string, to?: string) {
    if (to && id !== to && !busy) void edit({ type: "move", id, to });
  }
  const defaultSource = <OnePieceCards compact packId={packId} checkUpdates access={cardAccess(account)} noticed={account?.card_notice} />;
  const total = list?.reduce((sum, s) => sum + s.count, 0) ?? 0;
  const url = link?.trim() ?? "";
  let host = "";
  try {
    const parsed = new URL(url);
    if (parsed.protocol === "https:" && !parsed.username && !parsed.password && !parsed.port && !parsed.hash && /\.tcgart$/i.test(parsed.pathname)) host = parsed.hostname;
  } catch { /* An incomplete address cannot be used. */ }

  const picker = (controls?: ReactNode) => <Sheet title="Add a source" onClose={() => setAdd(false)}>
      <p>Pictures are copied to this computer. Removing a source here leaves your original files alone.</p>
      {controls && <div className="my-3"><strong>TCGgym</strong><p className="gym-sub">{hosting}</p>{controls}</div>}
      {pack.art_source && !list?.some(s => s.kind === "game") && <div className="my-3">
        <p>{pack.art_source.notice}</p><Button onClick={() => choose("game")}>Get pictures from {pack.art_source.title}</Button>
      </div>}
      <div className="flex flex-wrap gap-2 my-3">
        <Button disabled={busy} onClick={() => choose("download")}>Add from link</Button>
        <Button disabled={busy} onClick={() => choose("import")}>Import file</Button>
        <Button disabled={busy} onClick={() => choose("folder")}>Use a folder</Button>
      </div>
      <p className="gym-sub">Folder pictures are matched by card number.</p>
      <a className="gym-sub mt-2 inline-block underline underline-offset-2" href={LINKS.cardPictures}
        target="_blank" rel="noopener noreferrer" onClick={e => {
          if (!platform.openLink) return;
          e.preventDefault();
          setGuideFailed(false);
          void platform.openLink(LINKS.cardPictures).catch(() => setGuideFailed(true));
        }}>How to make your own pictures</a>
      {guideFailed && <p role="alert" className="gym-sub">Couldn’t open GitHub. Try again.</p>}
    </Sheet>;

  return <div className="picture-sources">
    <div className="settings-title">
      <h2>Picture sources</h2>
      <Button kind="primary" disabled={!list || busy} onClick={() => { setGuideFailed(false); setAdd(true); }}>+ Add a source</Button>
    </div>
    <div className="source-location gym-sub">
      <GymIcon name="folder" />
      Stored on this computer · {total.toLocaleString()} pictures
      <button type="button" disabled={busy} onClick={() => void edit({ type: "open" })}>Open folder</button>
    </div>
    <ErrorNote message={problem || error} />
    {!list && !problem && <p role="status">Checking pictures…</p>}
    {list?.length === 0 && <p className="gym-sub my-4">No pictures added yet.</p>}
    {!!list?.length && <p className="gym-sub">Higher sources win when two have the same card.</p>}
    <span className="sr-only" role="status">{announcement}</span>
    <ol>
      {list?.map((source, i) => <li key={source.id} className="source-row" data-dragging={drag === source.id || undefined}
        data-target={!!drag && drag !== source.id && target === source.id || undefined}
        onDragOver={e => { if (drag) { e.preventDefault(); setTarget(source.id); } }}
        onDrop={e => { e.preventDefault(); if (drag) move(drag, source.id); setDrag(undefined); }}>
        <button className="source-handle" draggable={!busy} aria-label={"Move " + source.name}
          title="Drag or use the up and down arrow keys" aria-keyshortcuts="ArrowUp ArrowDown"
          ref={el => { if (el) handles.current.set(source.id, el); else handles.current.delete(source.id); }}
          onDragStart={e => { e.dataTransfer.setData("text/plain", source.id); e.dataTransfer.effectAllowed = "move"; setDrag(source.id); }}
          onDragEnd={() => { setDrag(undefined); setTarget(undefined); }}
          onKeyDown={e => {
            if (e.key === "ArrowUp" || e.key === "ArrowDown") {
              e.preventDefault();
              move(source.id, list[i + (e.key === "ArrowUp" ? -1 : 1)]?.id);
            }
          }}>
          <svg aria-hidden="true" width="16" height="20" fill="currentColor">
            {[4, 10, 16].map(y => <g key={y}><circle cx="5" cy={y} r="1.5"/><circle cx="11" cy={y} r="1.5"/></g>)}
          </svg>
        </button>
        <div className="source-description">
          <strong>{source.name}</strong>
          <p className="gym-sub">{labels[source.kind]}{source.version && " · v" + source.version} · {source.count.toLocaleString()} pictures</p>
          {source.updated > 0 && <p className="gym-sub">Updated {new Date(source.updated * 1000).toLocaleDateString(undefined, { dateStyle: "medium" })}</p>}
          {source.kind === "hosted" && <p className="gym-sub">{hosting}</p>}
        </div>
        {source.kind === "hosted" ? defaultSource : <div className="source-controls">
          {source.kind !== "library" && (source.kind !== "game" || pack.art_source) &&
            <Button disabled={busy} onClick={() => choose(source.kind === "folder" ? "folder" : source.kind === "link" ? "download" : source.kind === "game" ? "game" : "import", source.id)}>Update</Button>}
          <button disabled={busy} onClick={() => setRemove(source)}>Remove</button>
        </div>}
      </li>)}
    </ol>
    {installed && <label className="game-switch">
      <input type="checkbox" role="switch" checked={!!preferences[packId]?.automatic}
        onChange={e => settings.getState().set({ pictureUpdates: {
          ...preferences, [packId]: { ...preferences[packId], automatic: e.target.checked },
        } })} />
      <span>Update pictures automatically<span className="gym-sub block">Downloads new pictures from TCGgym while the table is idle.</span></span>
    </label>}
    {!installed && !add && (pictureProgress || pendingPictures) && defaultSource}
    {!installed && !add && <ErrorNote message={pictureMessage} />}
    {transfer || (progress && kind === "running") ? <div>
      <PictureProgress progress={transfer ?? { ...progress!, phase: "Downloading" }} />
      <Button onClick={() => void art.getState().cancel()}>Cancel</Button>
    </div> : receipt && <p role="status">{receipt}</p>}
    {outcome?.first_error && <ErrorNote message={outcome.first_error} />}
    {info && <details className="source-share">
      <summary>{info.present.toLocaleString()} of {info.total.toLocaleString()} cards pictured · Share a package</summary>
      {info.missing.length > 0 && <details><summary>{info.missing.length} missing pictures</summary><p className="gym-sub">{info.missing.join(" · ")}</p></details>}
      <p className="gym-sub">Export your own pictures as a .tcgart file. Hosted pictures, decks, replays and logins stay private.</p>
      <Button disabled={busy || !list?.some(s => s.kind !== "hosted")} onClick={() => void art.getState().movePackage("export", pack)}>Export package</Button>
    </details>}
    {credit && <div className="picture-credit gym-sub">{credit}</div>}
    {add && (hosted && !installed
      ? <OnePieceCards compact picker={picker} packId={packId} access={cardAccess(account)} noticed={account?.card_notice} />
      : picker())}
    {link !== null && <Sheet title={replace ? "Update from link" : "Add from link"} onClose={() => setLink(null)}>
      <form className="art-link" onSubmit={e => {
        e.preventDefault();
        if (host && !busy) {
          setLink(null);
          void consent(() => void art.getState().movePackage("download", pack, url, replace));
        }
      }}>
        <label htmlFor="source-link">Direct HTTPS link to a .tcgart file</label>
        <input id="source-link" type="url" autoComplete="off" spellCheck={false} value={link} onChange={e => setLink(e.target.value)} />
        {host && <p>Download from <strong>{host}</strong>. Only the host name is kept.</p>}
        <Button kind="primary" type="submit" disabled={!host || busy}>Download &amp; import</Button>
      </form>
    </Sheet>}
    {remove && <Sheet title={"Remove " + remove.name + "?"} onClose={() => setRemove(undefined)} actions={<>
      <Button onClick={() => setRemove(undefined)}>Cancel</Button>
      <Button kind="danger" onClick={() => { void edit({ type: "remove", id: remove.id }); setRemove(undefined); }}>Remove</Button>
    </>}>
      <p>Only this source’s local pictures will be deleted. Your original files and other sources stay in place.</p>
    </Sheet>}
    {ask && <CardNotice account={platform.account} local={!account} onCancel={() => setAsk(null)}
      onAccepted={() => { if (!account) remember(guestAccepted); setAsk(null); ask(); }} />}
  </div>;
}
