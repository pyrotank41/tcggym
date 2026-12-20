import { useEffect, useRef, useState } from "react";
import { useArt, useVisiblePack, useServices, useSettings } from "../app/context.tsx";
import type { LibraryInfo } from "../stores/art.ts";
import { Button, ErrorNote } from "./Ui.tsx";
import "./art-library.css";

export function PictureActions({ children }: { children?: React.ReactNode }) {
  const { platform, settings } = useServices();
  const folder = useSettings(s => s.artFolder);
  const busy = useArt(s => s.kind === "running");
  const set = settings.getState().set;
  const choose = async () => {
    const path = await platform.pickFolder("Choose a picture folder", "art");
    if (path) set({ artFolder: path });
  };
  return <div className="picture-actions">
    <div className="art-actions">
      {children}
      <Button disabled={!platform.native || busy} onClick={() => void choose()}>Use a folder</Button>
    </div>
    <p className="gym-sub">Pictures in your folder are used first, matched by card number.</p>
    {folder && <div className="art-actions active-folder">
      <span dir="auto">{folder}</span>
      <Button disabled={busy} onClick={() => set({ artFolder: "" })}>Stop using folder</Button>
    </div>}
  </div>;
}

export function ArtLibrary() {
  const { art, platform } = useServices();
  const pack = useVisiblePack();
  const folder = useSettings((s) => s.artFolder);
  const { transfer, receipt, revision, kind, movePackage } = useArt((s) => s);
  const [info, setInfo] = useState<LibraryInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [entry, setEntry] = useState<"paste" | null>(null);
  const [link, setLink] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const busy = kind === "running";
  const actions = art.getState();
  useEffect(() => {
    let current = true;
    setError(null);
    void platform.art!.library!(pack?.pack_id ?? null, folder).then(
      (result) => { if (current) setInfo(result); },
      (e: unknown) => { if (current) { setInfo(null); setError(e instanceof Error ? e.message : String(e)); } },
    );
    return () => { current = false; };
  }, [platform, pack, folder, revision, kind]);
  useEffect(() => { if (entry === "paste") input.current?.focus(); }, [entry]);
  if (error) return <><ErrorNote message={error} /><PictureActions /></>;
  if (!info) return <p role="status">Checking your card art…</p>;
  const url = link.trim();
  let host = "";
  try {
    const u = new URL(url);
    if (u.protocol === "https:" && !u.username && !u.password && !u.port && !u.hash && /\.tcgart$/i.test(u.pathname)) host = u.hostname;
  } catch { /* Show the example until the player pastes a complete URL. */ }
  const complete = info.total > 0 && info.present === info.total;
  const amount = (n: number) => transfer?.phase === "Downloading" ? Math.round(n / 1e6).toLocaleString() + " MB" : n.toLocaleString();
  const start = () => {
    if (!host || busy) return;
    setEntry(null);
    setLink("");
    void movePackage("download", pack, url);
  };
  return (
    <div className="art-library">
      <div className="art-coverage">
        <strong>Your own pictures</strong>
        <span>{info.present.toLocaleString()} of {info.total.toLocaleString()} ready</span>
      </div>
      <progress aria-label="Available card art" max={info.total || 1} value={info.present} />
      {!complete && <details><summary>{info.missing.length.toLocaleString()} missing images</summary>
        <p className="missing-art">{info.missing.join(" · ")}</p>
      </details>}
      {transfer ? <div role="status">
        <div className="art-coverage"><strong>{transfer.phase}…</strong>
          {transfer.total > 0 && <span>{amount(transfer.done)} / {amount(transfer.total)}</span>}</div>
        <progress aria-label={transfer.phase} max={transfer.total || 1} value={transfer.total ? transfer.done : undefined} />
        {transfer.phase !== "Choosing file" && <Button onClick={() => void actions.cancel()}>Cancel</Button>}
      </div> : entry ? <form className="art-link" onSubmit={(e) => { e.preventDefault(); start(); }}>
          <label htmlFor="art-link">Package link</label>
          <input ref={input} id="art-link" type="url" autoComplete="off" spellCheck={false}
            placeholder="https://…/cards.tcgart" value={link} onChange={(e) => setLink(e.target.value)} />
          {!host && <p>{link.trim() ? "Use a direct HTTPS link ending in .tcgart." : "Paste a .tcgart link from someone authorized to share the artwork."}</p>}
        {host && <p>Download from <strong>{host}</strong>. The app verifies each image and keeps existing art.</p>}
        <div className="art-actions">
          <Button kind="primary" type="submit" disabled={busy || !host}>Download &amp; import</Button>
          <Button onClick={() => { setEntry(null); setLink(""); }}>Cancel</Button>
        </div>
      </form> : <>
        <PictureActions>
          <Button kind="primary" disabled={busy} onClick={() => setEntry("paste")}>Add from link</Button>
          <Button disabled={busy} onClick={() => void movePackage("import", pack)}>Import file</Button>
        </PictureActions>
        {receipt && <p className="art-result" role="status">{receipt}</p>}
        <details>
          <summary>Share a package</summary>
          <p>Export a .tcgart file with your own images. {info.game === "onepiece" ? "The One Piece download, decks" : "Decks"}, replays and logins stay private.</p>
          <Button disabled={busy || !info.present} onClick={() => void movePackage("export", pack)}>Export package</Button>
        </details>
      </>}
    </div>
  );
}
