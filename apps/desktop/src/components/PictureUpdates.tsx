import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { compareVersions, validate } from "compare-versions";
import { useAccount, useArt, useServices, useSettings, useUpdates } from "../app/context.tsx";
import { includedGames } from "../lib/games.ts";
import type { PictureOffer } from "../stores/updates.ts";
import { cardAccess, CardNotice, NOTICE_REQUIRED, PictureProgress } from "./OnePieceCards.tsx";
import { Sheet } from "./Sheet.tsx";
import { Button, ErrorNote } from "./Ui.tsx";

const WEEK = 7 * 24 * 60 * 60 * 1000;

export function PictureUpdates({ idle, lobby }: { idle: boolean; lobby: boolean }) {
  const { art, platform } = useServices();
  const offer = useUpdates(s => s.pictureOffer);
  const pending = useArt(s => s.pendingPictures);
  const installed = useArt(s => s.pictureVersion);
  const signedIn = useAccount(s => !s.signInOpen && cardAccess(s.status) === "ready");
  // Activation can be refused if a native room opened before the route changed.
  // Retry on the next idle transition, never on the transfer's own busy flag.
  useEffect(() => {
    if (idle && pending) void art.getState().activatePictures();
  }, [art, idle, pending]);

  const game = includedGames.find(g => g.feed && g.id === offer?.packId);
  if (!game || !offer || !signedIn || !platform.art?.pictures || pending || installed === null ||
      !validate(offer.version) || !validate(offer.installed) || compareVersions(offer.version, offer.installed) <= 0 ||
      (installed && compareVersions(offer.version, installed) <= 0)) return null;
  return <PicturePrompt key={offer.packId + offer.version} offer={offer} title={game.title} idle={idle} lobby={lobby} />;
}

function PicturePrompt({ offer, title, idle, lobby }: {
  offer: PictureOffer; title: string; idle: boolean; lobby: boolean;
}) {
  const { settings, updates, art, platform, library } = useServices();
  const navigate = useNavigate();
  const preferences = useSettings(s => s.pictureUpdates[offer.packId]);
  const automatic = useSettings(s => s.autoCheckUpdates) && preferences?.automatic === true;
  const accepted = useAccount(s => s.status?.card_notice);
  const progress = useArt(s => s.pictureProgress);
  const busy = useArt(s => s.kind === "running");
  const [step, setStep] = useState<"offer" | "later" | "notice" | "download" | "background" | "failed">("offer");
  const [error, setError] = useState<string | null>(null);
  const deferred = preferences?.deferred;
  const snoozed = deferred && deferred.until > Date.now() && validate(deferred.version) &&
    compareVersions(offer.version, deferred.version) <= 0;

  function close() {
    if (updates.getState().pictureOffer?.version === offer.version) updates.setState({ pictureOffer: null });
  }
  function later(explain: boolean) {
    const all = settings.getState().pictureUpdates;
    settings.getState().set({ pictureUpdates: {
      ...all, [offer.packId]: { ...all[offer.packId], deferred: { version: offer.version, until: Date.now() + WEEK } },
    } });
    setError(null);
    if (explain) setStep("later");
    else close();
  }
  async function openPictures() {
    const selected = library.getState().pack;
    const pack = selected?.pack_id === offer.packId ? selected : await library.getState().loadIncluded();
    if (pack?.pack_id !== offer.packId) {
      setError(library.getState().error || "Couldn’t open Game settings.");
      return;
    }
    art.setState({ openPictures: true });
    await navigate({ to: "/hub", search: { tab: "settings" } });
    close();
  }
  async function download(background: boolean) {
    if (art.getState().kind === "running" || art.getState().pendingPictures) return;
    setStep(background ? "background" : "download");
    setError(null);
    try {
      await art.getState().changePictures("stage");
      close();
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      if (message === NOTICE_REQUIRED) {
        await platform.account?.({ type: "status" }).catch(() => {});
        setStep("notice");
      }
      else { setError(message); setStep("failed"); }
    }
  }
  const start = automatic && accepted && step === "offer" && !snoozed;
  useEffect(() => {
    if (idle && start && !busy) void download(true);
  }, [idle, start, busy]);

  if (!idle || !lobby || start || step === "background" || (step === "offer" && (busy || snoozed))) return null;
  if (step === "later") return <Sheet title="Card pictures" onClose={close} actions={<>
    <button className="underline" onClick={() => void openPictures()}>Open Card pictures</button>
    <Button kind="primary" onClick={close}>OK</Button>
  </>}>
    <p>You can update any time in {title} → Game settings → Card pictures.</p>
    <ErrorNote message={error} />
  </Sheet>;
  if (step === "notice") return <CardNotice account={platform.account}
    onCancel={() => later(false)} onAccepted={() => void download(false)} />;
  if (step === "download") return <Sheet title="Updating card pictures" onClose={() => setStep("background")}>
    {progress && <PictureProgress progress={progress} />}
  </Sheet>;
  return <Sheet title="New pictures from TCGgym" onClose={() => later(false)} actions={<>
    <Button onClick={() => later(true)}>Later</Button>
    <Button kind="primary" disabled={busy} onClick={() => accepted ? void download(false) : setStep("notice")}>
      {step === "failed" ? "Try again" : "Update now"}
    </Button>
  </>}>
    <p>{title} · {offer.version} · about 400 MB</p>
    <ErrorNote message={error} />
  </Sheet>;
}
