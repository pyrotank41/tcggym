import { lazy, Suspense, useEffect, useState } from "react";
import type { DeckRulesInfo, PackInfo } from "@tcggym/engine-client";
import { useServices } from "../app/context.tsx";
import { inferredRules } from "../lib/decks.ts";
import { Button } from "./Ui.tsx";

const Preview = lazy(async () => ({ default: (await import("./deck/ImportDeck.tsx")).ImportDeckSheet }));
type Result = { pack: PackInfo; rules: DeckRulesInfo } | string;

// Never navigate away from a match or replace a preview the player is editing.
export function SharedDeckImport({ ready }: { ready: boolean }) {
  const { platform, client } = useServices();
  const [queue, setQueue] = useState<string[]>([]);
  const [result, setResult] = useState<Result | null>(null);
  const [retry, setRetry] = useState(0);
  const [notice, setNotice] = useState("");
  const list = queue[0];
  useEffect(() => {
    let live = true;
    void Promise.resolve().then(() => {
      if (live) return platform.watchDeckLinks?.(text => {
        if (live) setQueue(q => q.includes(text) ? q : [...q.slice(0, 1), text]);
      });
    }).catch(() => { if (live) setNotice("Deck links are unavailable. Paste the list in Decks → Import deck."); });
    return () => { live = false; };
  }, [platform]);

  useEffect(() => {
    if (!ready || !list) return;
    let live = true;
    async function prepare(): Promise<Result> {
      if (await platform.gameInstallStatus?.() !== "installed")
        return "Install or restore Unofficial One Piece TCG from Home → Add a game. Then try again here.";
      const pack = await client.loadPack({ kind: "onepiece" });
      if (pack.game !== "onepiece") throw new Error("Unexpected game");
      const rules = client.hubRules ? await client.hubRules(pack.pack_id) : inferredRules(pack);
      return { pack, rules };
    }
    void prepare().then(value => { if (live) setResult(value); }, () => {
      if (live) setResult("Couldn’t load the game for this deck. Your list is still here.");
    });
    return () => { live = false; };
  }, [ready, list, retry, platform, client]);

  function close() {
    setQueue(q => q.slice(1));
    setResult(null);
    setNotice("");
  }
  if (!ready) return null;
  if (!list) return notice ? <div role="status">{notice} <Button onClick={() => setNotice("")}>Dismiss</Button></div> : null;
  const loading = <p role="status">Preparing deck preview…</p>;
  if (!result) return loading;
  if (typeof result === "string") return <div role="status">{result}
    <Button onClick={() => { setResult(null); setRetry(n => n + 1); }}>Try again</Button>
    <Button onClick={close}>Dismiss</Button>
  </div>;
  return <Suspense fallback={loading}><Preview key={list} {...result} initialText={list} onClose={close}
    onSaved={deck => { close(); setNotice(`Saved “${deck.name}” to Decks.`); }} /></Suspense>;
}
