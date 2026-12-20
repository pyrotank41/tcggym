import { includedGames } from "../../lib/games.ts";
import { useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { compareVersions } from "compare-versions";
import { version } from "../../../package.json";
import { useServices, useUpdates } from "../../app/context.tsx";
import { Sheet } from "../../components/Sheet.tsx";
import { Button } from "../../components/Ui.tsx";
import type { RoomStatus } from "@tcggym/engine-client";
import { ProgramMessage } from "./ProgramMessage.tsx";
import type { Program } from "./usePrograms.ts";

type Update = { program: Program; reply?: RoomStatus["invite_status"]; minimum?: string; component?: "app" | "card_list" | "rules" };

export function useProgramUpdate() {
  const current = useUpdates(s => s.version) ?? version;
  const [request, setRequest] = useState<Update | null>(null);
  const needsUpdate = (program: Program) =>
    !!program.min_app_version && compareVersions(program.min_app_version, current) > 0;
  function check(program: Program) {
    if (!needsUpdate(program)) return false;
    setRequest({ program, minimum: program.min_app_version });
    return true;
  }
  return { check, setRequest, dialog: request &&
    <ProgramUpdate request={request} current={current} close={() => setRequest(null)} /> };
}

function ProgramUpdate({ request, current, close }: { request: Update; current: string; close(): void }) {
  const { library, updates, platform } = useServices();
  const nav = useNavigate();
  const status = useUpdates(s => s.status);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const { minimum, program, component } = request;
  const { name } = program;
  const game = component === "rules" || component === "card_list";
  const item = component === "rules" ? "rules" : "card list";
  const action = game ? `Update ${item}` : "Update";
  async function update() {
    setBusy(true);
    setMessage("Checking for updates…");
    try {
      if (game) {
        const packId = library.getState().pack?.pack_id;
        if (!includedGames.some(g => g.feed && g.id === packId)) return setMessage("No newer game update is available yet.");
        const result = await platform.updater?.checkGames?.();
        const notice = typeof result === "string" ? result : result?.notice;
        if (!notice?.startsWith("New ") || library.getState().pack?.pack_id !== packId) return setMessage("No newer game update is available yet.");
        if (!await library.getState().refreshIncluded()) return;
        close();
        await nav({ to: "/hub" });
        return;
      }
      if (updates.getState().status === "ready") return await updates.getState().restart();
      if (updates.getState().status !== "available") await updates.getState().check();
      const state = updates.getState();
      if (state.status === "error") return setMessage(state.error ?? "Couldn't check for updates.");
      if (state.status !== "staged" && (state.status !== "available" || !state.info ||
        (minimum && compareVersions(state.info.version, minimum) < 0))) {
        return setMessage("No newer release is available yet.");
      }
      updates.setState({ restartRequested: true, startupOffer: false });
      setMessage("Downloading update…");
      await updates.getState().download();
      if (updates.getState().status === "error") return setMessage(updates.getState().error ?? "Couldn't download the update.");
      // The shell applies a staged download and restarts only in a safe lobby.
      close();
      await nav({ to: "/hub" });
    } catch {
      setMessage("Couldn't check for updates. Try again later.");
    } finally { setBusy(false); }
  }
  return <Sheet title={minimum ? `Update TCGgym to play ${name}` : "Update"} onClose={() => { if (!busy) close(); }}
    actions={<>
      <Button disabled={busy} onClick={close}>Not now</Button>
      <Button kind="primary" disabled={busy || status === "checking" || status === "downloading"}
        onClick={() => void update()}>{action}</Button>
    </>}>
    {minimum && <p>{name} needs TCGgym {minimum} or newer. You have {current}.</p>}
    <ProgramMessage program={program} reply={request.reply} />
    {message && <p className="gym-sub" role="status">{message}</p>}
  </Sheet>;
}
