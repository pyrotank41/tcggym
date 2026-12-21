import { useEffect, useRef, useState, type Ref } from "react";
import games from "../../../../packages/games.json";
import type { Platform } from "../app/context.tsx";
import { GymIcon } from "../components/GymIcon.tsx";
import { Button, ErrorNote } from "../components/Ui.tsx";
import "./game-directory.css";

type InstallStatus = Awaited<ReturnType<NonNullable<Platform["gameInstallStatus"]>>>;

export const downloadableGameId = "onepiece-ruleset";
export const directoryTitle = games.find(game => game.id === downloadableGameId)!.title;
export function AnchorIcon() {
  return <svg width="28" height="28" viewBox="0 0 24 24" aria-hidden="true" fill="none"
    stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
    <path d="M12 9v12M8 12h8M3 15a9 6 0 0 0 18 0M3 19v-4h4m10 0h4v4M15 6a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z" />
  </svg>;
}
type Operation = "check" | "install" | "remove";

export function useGameInstallation(platform: Platform) {
  const supported = Boolean(platform.gameInstallStatus && platform.installGame);
  const [status, setStatus] = useState<InstallStatus>();
  const [pending, setPending] = useState<Operation | null>(supported ? "check" : null);
  const [error, setError] = useState<string | null>(null);
  const [check, setCheck] = useState(0);

  useEffect(() => {
    if (!supported) return;
    let live = true;
    void Promise.resolve().then(() => platform.gameInstallStatus!()).then(
      (value) => { if (live) setStatus(value); },
      (cause) => { if (live) setError(String(cause instanceof Error ? cause.message : cause)); },
    ).finally(() => { if (live) setPending(null); });
    return () => { live = false; };
  }, [platform, supported, check]);

  const retryCheck = () => {
    setError(null);
    setPending("check");
    setCheck((value) => value + 1);
  };

  const run = async (operation: "install" | "remove") => {
    setPending(operation);
    setError(null);
    try {
      if (operation === "install") await platform.installGame!();
      else await platform.removeGame!();
      setStatus(operation === "install" ? "installed" : "absent");
      return true;
    } catch (cause) {
      setError(String(cause instanceof Error ? cause.message : cause));
      return false;
    } finally {
      setPending(null);
    }
  };

  return { supported, status, pending, error, retryCheck, run, canRemove: Boolean(platform.removeGame) };
}

export function GameDirectory({ installation, bundledInstalled, onBack }: {
  installation: ReturnType<typeof useGameInstallation>;
  bundledInstalled: boolean;
  onBack(): void;
}) {
  const { supported, status, pending, error, retryCheck, run, canRemove } = installation;
  const [confirmRemove, setConfirmRemove] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus(); }, []);
  const install = async () => { if (await run("install")) onBack(); };
  const remove = async () => { if (await run("remove")) setConfirmRemove(false); };

  return <section className="game-directory" aria-labelledby="game-directory-heading">
    <Button onClick={onBack} disabled={pending === "install" || pending === "remove"}>← Your games</Button>
    <h2 id="game-directory-heading" className="room-heading" tabIndex={-1} ref={heading}>Game directory</h2>
    <ul className="game-directory-list">
      {games.map((game) => <li key={game.id} className="game-directory-entry">
        <span className="game-directory-icon" data-icon={game.icon} aria-hidden="true">
          {game.icon === "anchor" ? <AnchorIcon /> : <GymIcon name="cards" />}
        </span>
        <div className="game-directory-copy">
          <h3>{game.title}</h3>
          <p>{game.publisher}</p>
          {game.verified && <span className="rules-badge"><span aria-hidden="true">✓</span> Verified by TCGgym</span>}
        </div>
        <div className="game-directory-action">
          {game.builtin ? <span>Built in</span> : <>
            {!supported && <span>{bundledInstalled ? "Installed" : "Available in the desktop app"}</span>}
            {supported && pending === "check" && <span role="status">Checking installation…</span>}
            {supported && !status && error && <Button onClick={retryCheck}>Retry</Button>}
            {supported && status === "installed" && <span>Installed</span>}
            {supported && status === "installed" && canRemove && !confirmRemove &&
              <Button onClick={() => setConfirmRemove(true)} disabled={Boolean(pending)}>Remove</Button>}
            {supported && (status === "absent" || status === "restore") &&
              <Button kind="primary" onClick={install} disabled={Boolean(pending)}>
                {pending === "install" ? "Downloading…" : status === "restore" ? "Restore" : "Install"}
              </Button>}
          </>}
        </div>
        {!game.builtin && status === "restore" && <p className="game-directory-note">Download the game again to restore it. Your saved data stays on this computer.</p>}
        {!game.builtin && confirmRemove && <div className="game-directory-note" role="group" aria-label="Confirm removal">
          <p>Remove {game.title} from Home? Your saved data stays on this computer. Game files are kept for replays and offline reinstallation.</p>
          <Button onClick={() => setConfirmRemove(false)} disabled={Boolean(pending)}>Cancel</Button>
          <Button kind="danger" onClick={remove} disabled={Boolean(pending)}>{pending === "remove" ? "Removing…" : "Remove game"}</Button>
        </div>}
        {!game.builtin && error && <div className="game-directory-note"><ErrorNote message={error} /></div>}
      </li>)}
    </ul>
    <details className="game-directory-help">
      <summary>What does verification mean?</summary>
      TCGgym checks package integrity and compatibility. Verification does not imply endorsement by the game’s publisher.
    </details>
  </section>;
}

export function AddGameTile({ onClick, buttonRef }: { onClick(): void; buttonRef: Ref<HTMLButtonElement> }) {
  return <button className="shelf-tile shelf-add game-directory-add" type="button" onClick={onClick} ref={buttonRef}>
    <span className="shelf-plus" aria-hidden="true">+</span>
    <span>Add a game</span>
  </button>;
}
