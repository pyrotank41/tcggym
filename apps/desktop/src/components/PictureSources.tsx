import { useId, useEffect, useRef, useState, type ReactNode } from "react";
import type { PackInfo } from "@tcggym/engine-client";
import { useAccount, useArt, useServices, useSettings } from "../app/context.tsx";
import type { PictureSource, SourceEdit, LibraryInfo } from "../stores/art.ts";
import { cardAccess, CardNotice, OnePieceCards, PictureProgress, SOURCE_NOTICE } from "./OnePieceCards.tsx";
import { Button, ErrorNote } from "./Ui.tsx";
import { GymIcon } from "./GymIcon.tsx";
import { LINKS } from "../lib/links.ts";
import { Sheet } from "./Sheet.tsx";

const labels = { hosted: "Hosted by TCGgym", file: "File", folder: "Folder", link: "Link", library: "Library", game: "Game" };
const hosting = "Unofficial source hosted by TCGgym. It may be removed if rights holders ask.";
const imports = [
  { action: "import", icon: "file", title: "Import file", hint: "Choose a .tcgart file on this computer." },
  { action: "folder", icon: "folder", title: "Use a folder", hint: "Match picture filenames to card numbers." },
  { action: "download", icon: "link", title: "Add from link", hint: "Paste a direct link to a .tcgart file." },
] as const;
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
  const [saveLink, setSaveLink] = useState(true);
  const [replace, setReplace] = useState<string>();
  const [localType, setLocalType] = useState<"folder" | "import">();
  const [sourceName, setSourceName] = useState("");
  const [ask, setAsk] = useState<(() => void) | null>(null);
  const [announcement, announce] = useState("");
  const request = useRef(0);
  const active = useRef(true);
  useEffect(() => {
    active.current = true;
    return () => { active.current = false; };
  }, []);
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
      if (action.type === "select" || action.type === "remove") {
        art.setState(s => ({ revision: s.revision + 1 }));
        const selected = next.find(s => s.selected);
        announce((selected?.name ?? "TCGgym") + " is now the card source.");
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
    if (type === "game") {
      void consent(() => void art.getState().start(pack, { again: !!id }));
      return;
    }
    const existing = list?.find(source => source.id === id);
    setReplace(id);
    setSourceName(existing?.name ?? "");
    if (type === "download") {
      setSaveLink(true);
      setLink(existing?.link ?? "");
    } else if (id) {
      void consent(() => void art.getState().movePackage(type, pack, undefined, id, false, existing?.name));
    } else setLocalType(type);
  }
  const name = sourceName.trim();
  const duplicate = !!name && (name.toLowerCase() === "tcggym" || list?.some(s => s.id !== replace && s.name.toLowerCase() === name.toLowerCase()));
  const nameField = <div className="source-name">
    <label htmlFor="picture-source-name">Source name</label>
    <input id="picture-source-name" type="text" maxLength={48} autoComplete="off" value={sourceName}
      placeholder="My card pictures" onChange={e => setSourceName(e.target.value)} />
    {duplicate && <small role="alert">That name is already in use. Choose another name.</small>}
  </div>;
  const selected = list?.find(s => s.selected);
  const defaultSource = <OnePieceCards compact packId={packId} checkUpdates access={cardAccess(account)} noticed={account?.card_notice} />;
  const total = list?.reduce((sum, s) => sum + s.count, 0) ?? 0;
  const url = link?.trim() ?? "";
  const temporary = url.includes("?");
  let host = "";
  try {
    const parsed = new URL(url);
    if (parsed.href.length <= 4096 && parsed.protocol === "https:" && !parsed.username && !parsed.password && !parsed.port && !parsed.hash && /\.tcgart$/i.test(parsed.pathname)) host = parsed.hostname;
  } catch { /* An incomplete address cannot be used. */ }

  const id = useId();
  const picker = (controls?: ReactNode) => <Sheet title="Add card pictures" className="picture-picker" onClose={() => setAdd(false)}>
      <p className="picture-intro">Pictures are saved on this computer for offline play.</p>
      {controls && <div className="picture-download">
        {controls}
        <p className="gym-sub">{hosting}</p>
      </div>}
      {pack.art_source && !list?.some(s => s.kind === "game") && <div className="picture-download">
        <p>{pack.art_source.notice}</p><Button onClick={() => choose("game")}>Get pictures from {pack.art_source.title}</Button>
      </div>}
      <div className="picture-imports">
        <h3>Use your own pictures</h3>
        {imports.map(({ action, icon, title, hint }) => <button type="button" key={action} disabled={busy}
          aria-labelledby={id + action} aria-describedby={id + action + "-hint"} onClick={() => choose(action)}>
          <GymIcon name={icon} />
          <span><strong id={id + action}>{title}</strong><span className="gym-sub" id={id + action + "-hint"}>{hint}</span></span>
          <GymIcon name="next" />
        </button>)}
      </div>
      <p className="gym-sub">Removing a source keeps your original files intact.</p>
      <a className="picture-guide" href={LINKS.cardPictures}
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
    {list?.length === 0 && <p className="gym-sub my-4">Add a source to see card pictures in your decks and games.</p>}
    {list && (hosted || list.length > 0) && <div className="active-source">
      <label htmlFor="picture-choice">Card source</label>
      <select id="picture-choice" className="hub-field" disabled={busy} value={selected?.id ?? "hosted"}
        onChange={e => void edit({ type: "select", id: e.target.value })}>
        {hosted && <option value="hosted">TCGgym (default)</option>}
        {!hosted && !selected && <option value="hosted" disabled>Choose a source</option>}
        {list.filter(s => s.kind !== "hosted").map(s => <option key={s.id} value={s.id}>{s.name}</option>)}
      </select>
      <p className="gym-sub">Only this source is used. Missing pictures show a placeholder.</p>
    </div>}
    <span className="sr-only" role="status">{announcement}</span>
    <ul>
      {list?.map(source => <li key={source.id} className="source-row">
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
    </ul>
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
      <p className="gym-sub">Export the selected custom source as a .tcgart file. Hosted pictures, decks, replays and logins stay private.</p>
      <Button disabled={busy || !selected || selected.kind === "hosted"} onClick={() => void art.getState().movePackage("export", pack)}>Export package</Button>
    </details>}
    {credit && <div className="picture-credit gym-sub">{credit}</div>}
    {add && (hosted && !installed
      ? <OnePieceCards compact picker={picker} packId={packId} access={cardAccess(account)} noticed={account?.card_notice} />
      : picker())}
    {localType && <Sheet title={localType === "folder" ? "Use a folder" : "Import file"} onClose={() => setLocalType(undefined)}>
      <form className="art-link" onSubmit={e => {
        e.preventDefault();
        if (!name || duplicate || busy) return;
        setLocalType(undefined);
        void consent(() => void art.getState().movePackage(localType, pack, undefined, undefined, false, name));
      }}>
        {nameField}
        <p className="gym-sub">After importing, choose {name || "this source"} under Card source to use these pictures.</p>
        <Button kind="primary" type="submit" disabled={!name || duplicate || busy}>{localType === "folder" ? "Choose folder" : "Choose file"}</Button>
      </form>
    </Sheet>}
    {link !== null && <Sheet title={replace ? "Update from link" : "Add from link"} onClose={() => setLink(null)}>
      <form className="art-link" onSubmit={e => {
        e.preventDefault();
        if (host && name && !duplicate && !busy) {
          setLink(null);
          void consent(() => void art.getState().movePackage("download", pack, url, replace, saveLink && !temporary, name));
        }
      }}>
        {nameField}
        <p className="gym-sub">{replace
          ? "Your pictures stay in place until the download succeeds."
          : "After downloading, choose this source under Card source to use its pictures."}</p>
        <label htmlFor="source-link">Direct HTTPS link to a .tcgart file</label>
        <input id="source-link" type="url" placeholder="https://example.com/cards.tcgart" autoComplete="off" spellCheck={false} value={link} onChange={e => setLink(e.target.value)} />
        {host && <p className="gym-sub">Download from <strong>{host}</strong></p>}
        {temporary ? <p className="gym-sub">This link may contain private information. Only the pictures and source name will be saved.</p> :
          <label className="remember-picture-link"><input type="checkbox" checked={saveLink} onChange={e => setSaveLink(e.target.checked)} />
            <span>Save link on this computer<span className="gym-sub block">Reuse or change it when you choose Update.</span></span>
          </label>}
        <Button kind="primary" type="submit" disabled={!host || !name || duplicate || busy}>{replace ? "Update pictures" : "Download & import"}</Button>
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
