import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { enterTestGame, renderApp, startTestMatch } from "../test/helpers.tsx";
import { DEFAULT_UPDATE_SERVER } from "../stores/settings.ts";
import type { UpdateInfo, UpdateProgress, Updater } from "../stores/updates.ts";

const NEW: UpdateInfo = { version: "0.2.0", currentVersion: "0.1.0", notes: "Faster program.\nFixes a typo.", date: "2026-11-20" };

function mockUpdater(over: Partial<Updater> = {}): Updater & { calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    appVersion: async () => "0.1.0",
    check: async (endpoint) => (calls.push(`check ${endpoint}`), NEW),
    download: async (onProgress: (p: UpdateProgress) => void) => {
      calls.push("download");
      onProgress({ event: "started", total: 4_194_304 });
      onProgress({ event: "chunk", downloaded: 2_097_152 });
      onProgress({ event: "finished" });
    },
    apply: async () => { calls.push("apply"); return false; },
    confirm: async () => {},
    restart: async () => void calls.push("restart"),
    ...over,
  };
}

describe("App updates card", () => {
  it("checks, shows the notes, updates with progress, then restarts only on a click", async () => {
    const updater = mockUpdater();
    const ui = renderApp({ path: "/settings", platform: { updater } });
    expect(await screen.findByText("0.1.0")).toBeInTheDocument();
    // Players never see a server address; Advanced shows it.
    expect(screen.queryByText("Update source")).toBeNull();
    expect(screen.queryByLabelText("Update server")).toBeNull();
    act(() => ui.services.settings.getState().set({ advanced: true }));
    expect(screen.getByLabelText("Update server")).toHaveValue(DEFAULT_UPDATE_SERVER);
    expect(screen.queryByRole("button", { name: /Update to/ })).toBeNull();

    await userEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    const go = await screen.findByRole("button", { name: "Update to 0.2.0" });
    expect(updater.calls).toEqual([`check ${DEFAULT_UPDATE_SERVER}`]);
    expect(screen.getByText(/Faster program\./)).toBeInTheDocument();

    await userEvent.click(go);
    const restart = await screen.findByRole("button", { name: "Restart to finish" });
    expect(updater.calls).toEqual([`check ${DEFAULT_UPDATE_SERVER}`, "download", "apply"]);
    expect(updater.calls).not.toContain("restart");
    await userEvent.click(restart);
    expect(updater.calls.at(-1)).toBe("restart");
  });

  it("shows a progress bar while downloading", async () => {
    let release: () => void = () => undefined;
    const updater = mockUpdater({
      download: (onProgress) => {
        onProgress({ event: "started", total: 4_194_304 });
        onProgress({ event: "chunk", downloaded: 2_097_152 });
        return new Promise<void>((r) => (release = r));
      },
    });
    renderApp({ path: "/settings", platform: { updater } });
    await userEvent.click(await screen.findByRole("button", { name: "Check for updates" }));
    await userEvent.click(await screen.findByRole("button", { name: "Update to 0.2.0" }));
    const bar = await screen.findByRole("progressbar", { name: "Update download" });
    expect(bar).toHaveAttribute("aria-valuenow", "50");
    expect(screen.queryByRole("button", { name: "Restart to finish" })).toBeNull();
    release();
    await screen.findByRole("button", { name: "Restart to finish" });
  });

  it("uses the address typed in Settings", async () => {
    const updater = mockUpdater({ check: vi.fn(async () => null) });
    localStorage.setItem("tcggym.settings", JSON.stringify({ advanced: true }));
    const ui = renderApp({ path: "/settings", platform: { updater } });
    const box = await screen.findByLabelText("Update server");
    await userEvent.clear(box);
    await userEvent.type(box, "https://updates.example.org/x/latest.json");
    await userEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    await screen.findByText("You are on the newest version.");
    expect(updater.check).toHaveBeenCalledWith("https://updates.example.org/x/latest.json");
    expect(ui.services.settings.getState().updateServer).toBe("https://updates.example.org/x/latest.json");
  });

  it("says so in plain words when the server cannot be reached", async () => {
    const updater = mockUpdater({ check: async () => Promise.reject("Can't reach the update server. Check your internet connection.") });
    renderApp({ path: "/settings", platform: { updater } });
    await userEvent.click(await screen.findByRole("button", { name: "Check for updates" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Can't reach the update server. Check your internet connection.");
    // And a retry is possible.
    expect(screen.getByRole("button", { name: "Check for updates" })).toBeEnabled();
  });

  it("shows a failed install and does not offer a restart", async () => {
    const updater = mockUpdater({ download: async () => Promise.reject("The update did not pass its safety check (signature), so it was not installed.") });
    renderApp({ path: "/settings", platform: { updater } });
    await userEvent.click(await screen.findByRole("button", { name: "Check for updates" }));
    await userEvent.click(await screen.findByRole("button", { name: "Update to 0.2.0" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("safety check");
    expect(screen.queryByRole("button", { name: "Restart to finish" })).toBeNull();
  });

  it("returns to the same match and applies a requested update at Home without auto-restarting", async () => {
    const updater = mockUpdater();
    const ui = renderApp({ platform: { updater } });
    await enterTestGame();
    await startTestMatch();
    await screen.findByRole("region", { name: "Your hand" }, { timeout: 5000 });
    await act(async () => { await ui.router.navigate({ to: "/settings" }); });
    await userEvent.click(await screen.findByRole("button", { name: "Check for updates" }));
    await userEvent.click(await screen.findByRole("button", { name: "Update to 0.2.0" }));
    expect(await screen.findByText(/Keep playing/)).toBeInTheDocument();
    const game = ui.services.game.getState().snapshot;
    await userEvent.click(screen.getByRole("link", { name: "Return to match" }));
    await screen.findByRole("region", { name: "Your hand" });
    expect(ui.services.game.getState().snapshot).toBe(game);
    expect(updater.calls).not.toContain("apply");
    await act(async () => { ui.services.game.setState({ snapshot: { ...game!, status: "over" } }); });
    expect(updater.calls).not.toContain("apply");
    await act(async () => { await ui.router.navigate({ to: "/" }); });
    await waitFor(() => expect(updater.calls).toContain("apply"));
    expect(updater.calls).not.toContain("restart");
  });

  it("is a plain note in a browser preview, which has no updater", async () => {
    renderApp({ path: "/settings", platform: { native: false } });
    expect(await screen.findByText("Updates are only in the installed app.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Check for updates" })).toBeNull();
  });
});

describe("Update pill on Home", () => {
  it("verifies, installs and requests a full restart with one click", async () => {
    const apply = vi.fn(async () => false);
    const updater = mockUpdater({ apply });
    renderApp({ platform: { updater } });
    const offer = await screen.findByText("Update available · v0.2.0");
    expect(offer.closest("#main, nav")).toBeNull();
    expect(updater.calls).toEqual([`check ${DEFAULT_UPDATE_SERVER}`]);
    await userEvent.click(screen.getByRole("button", { name: "Update" }));
    await waitFor(() => expect(updater.calls.slice(1)).toEqual(["download", "restart"]));
    expect(apply).toHaveBeenCalledWith(true);
  });

  it("dismisses only this version for this launch, preserving the Settings fallback", async () => {
    let version = NEW.version;
    const updater = mockUpdater({ check: async () => ({ ...NEW, version }) });
    const ui = renderApp({ platform: { updater } });
    await userEvent.click(await screen.findByRole("button", { name: "Dismiss update" }));
    await act(async () => ui.services.updates.getState().check({ quiet: true }));
    expect(screen.queryByText(/Update available/)).toBeNull();
    await act(async () => { await ui.router.navigate({ to: "/settings" }); });
    await screen.findByRole("button", { name: "Update to 0.2.0" });
    await act(async () => { await ui.router.navigate({ to: "/" }); });
    expect(screen.queryByText(/Update available/)).toBeNull();
    version = "0.2.1";
    await act(async () => ui.services.updates.getState().check({ quiet: true }));
    await screen.findByText("Update available · v0.2.1");
    await userEvent.click(screen.getByRole("button", { name: "Dismiss update" }));
    ui.unmount();
    renderApp({ platform: { updater } });
    await screen.findByText("Update available · v0.2.1");
    expect(updater.calls).toEqual([]);
  });

  it("does not restart if a game starts during download or when Home hides the live game", async () => {
    let finish!: () => void;
    const updater = mockUpdater({ download: () => new Promise<void>(resolve => { finish = resolve; }) });
    const ui = renderApp({ platform: { updater } });
    await userEvent.click(await screen.findByRole("button", { name: "Update" }));
    await enterTestGame();
    await startTestMatch();
    await screen.findByRole("region", { name: "Your hand" }, { timeout: 5000 });
    await act(async () => finish());
    await act(async () => { await ui.router.navigate({ to: "/" }); });
    expect(screen.queryByLabelText("App update")).toBeNull();
    expect(updater.calls).not.toContain("apply");
    await act(async () => { await ui.services.game.getState().leave(); });
    await waitFor(() => expect(updater.calls.slice(-2)).toEqual(["apply", "restart"]));
  });

  it("holds an offer while a room is active even if Home is visible", async () => {
    const ui = renderApp({ platform: { updater: mockUpdater() } });
    await screen.findByText("Update available · v0.2.0");
    act(() => ui.services.updates.setState({ roomActive: true }));
    expect(screen.queryByLabelText("App update")).toBeNull();
    act(() => ui.services.updates.setState({ roomActive: false }));
    await screen.findByText("Update available · v0.2.0");
  });

  it("does not apply a failed download", async () => {
    const updater = mockUpdater({ download: async () => { throw new Error("Invalid signature"); } });
    renderApp({ platform: { updater } });
    await userEvent.click(await screen.findByRole("button", { name: "Update" }));
    await screen.findByText("Update failed · Open Settings");
    expect(updater.calls).not.toContain("apply");
    expect(updater.calls).not.toContain("restart");
  });

  it("says so when an automatic update cannot install, and Settings explains why", async () => {
    const why = "Quit TCGgym, drag it into your Applications folder and open it from there. Then it can update.";
    const updater = mockUpdater({ download: async () => Promise.reject(why) });
    const ui = renderApp({ platform: { updater } });
    await screen.findByText("Update available · v0.2.0");
    act(() => ui.services.settings.getState().set({ autoInstallUpdates: true }));
    await userEvent.click(await screen.findByText("Update failed · Open Settings"));
    await screen.findByText(why);
  });

  it("stays away when there is nothing new, and stays quiet when the server is unreachable", async () => {
    const updater = mockUpdater({ check: async () => Promise.reject("Can't reach the update server. Check your internet connection.") });
    renderApp({ platform: { updater } });
    await screen.findByRole("button", { name: "Test game" });
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(screen.queryByText(/Update available/)).toBeNull();
  });

  it("checks game releases on launch and reports the signed change note", async () => {
    const checkGames = vi.fn(async () => "New game rules 0.2.0 · Updated bans");
    renderApp({ platform: { updater: mockUpdater({ checkGames, check: async () => null }) } });
    expect(await screen.findByText(/New game rules 0.2.0/)).toBeVisible();
    expect(checkGames).toHaveBeenCalledTimes(1);
  });

  it("does not look when the start-up check is switched off", async () => {
    const checkGames = vi.fn(async () => null);
    const updater = mockUpdater({ checkGames });
    localStorage.setItem("tcggym.settings", JSON.stringify({ autoCheckUpdates: false }));
    renderApp({ platform: { updater } });
    await screen.findByRole("button", { name: "Test game" });
    expect(updater.calls).toEqual([]);
    expect(checkGames).not.toHaveBeenCalled();
    expect(screen.queryByText(/Update available/)).toBeNull();
  });

  it("is absent in a browser preview", async () => {
    renderApp({ platform: { native: false } });
    await screen.findByRole("button", { name: "Test game" });
    expect(screen.queryByText(/Update available/)).toBeNull();
  });
});

describe("Between-match updates", () => {
  it("reopens for a native update on Home after opt-in", async () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ autoInstallUpdates: true }));
    const updater = mockUpdater();
    renderApp({ platform: { updater } });
    await waitFor(() => expect(updater.calls).toEqual([`check ${DEFAULT_UPDATE_SERVER}`, "download", "apply", "restart"]));
  });

  it("stages new cards on reconnect but waits until the player leaves the match to refresh", async () => {
    const checkGames = vi.fn().mockResolvedValueOnce(null).mockResolvedValueOnce("New card list 1.1.0");
    const ui = renderApp({ platform: { updater: mockUpdater({ checkGames, check: async () => null }) } });
    await enterTestGame();
    await startTestMatch();
    await screen.findByRole("region", { name: "Your hand" }, { timeout: 5000 });
    const revision = ui.services.library.getState().gameRevision;
    await act(async () => { window.dispatchEvent(new Event("online")); });
    await waitFor(() => expect(ui.services.updates.getState().pendingGameRefresh).toBe(true));
    await act(async () => { await ui.router.navigate({ to: "/" }); });
    await screen.findByRole("button", { name: "Back to your game" });
    expect(ui.services.library.getState().gameRevision).toBe(revision);
    expect(screen.queryByText(/New card list/)).toBeNull();
    await act(async () => { await ui.services.game.getState().leave(); });
    expect(await screen.findByText(/New card list 1.1.0/)).toBeVisible();
    expect(ui.services.library.getState().gameRevision).toBe(revision + 1);
  });

  it("defers a late startup offer while a match is open, even back on Home", async () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ autoInstallUpdates: true }));
    let finish!: (info: UpdateInfo) => void;
    const updater = mockUpdater({ check: () => new Promise<UpdateInfo>((r) => { finish = r; }) });
    const ui = renderApp({ platform: { updater } });
    await enterTestGame();
    await startTestMatch();
    await screen.findByRole("region", { name: "Your hand" }, { timeout: 5000 });
    await act(async () => finish(NEW));
    await act(async () => { await ui.router.navigate({ to: "/" }); });
    await screen.findByRole("button", { name: "Back to your game" });
    expect(updater.calls).toEqual(["download"]);
    await act(async () => { await ui.services.game.getState().leave(); });
    await waitFor(() => expect(updater.calls).toEqual(["download", "apply", "restart"]));
  });

  it("applies a compatible download after reconnecting without relaunching", async () => {
    localStorage.setItem("tcggym.settings", JSON.stringify({ autoInstallUpdates: true }));
    const apply = vi.fn(async () => true);
    const updater = mockUpdater({ check: vi.fn().mockResolvedValueOnce(null).mockResolvedValue(NEW), apply });
    const ui = renderApp({ platform: { updater } });
    await waitFor(() => expect(ui.services.updates.getState().status).toBe("current"));
    await act(async () => { window.dispatchEvent(new Event("online")); });
    await waitFor(() => expect(apply).toHaveBeenCalledOnce());
    expect(updater.calls).toEqual(["download"]);
  });

  it("manual checks remain manual and changing the source clears an old offer", async () => {
    const updater = mockUpdater();
    localStorage.setItem("tcggym.settings", JSON.stringify({ advanced: true }));
    const ui = renderApp({ path: "/settings", platform: { updater } });
    await userEvent.click(await screen.findByLabelText("Install automatically between matches"));
    expect(JSON.parse(localStorage.getItem("tcggym.settings")!).autoInstallUpdates).toBe(true);
    await userEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    await screen.findByRole("button", { name: "Update to 0.2.0" });
    await act(async () => { await ui.router.navigate({ to: "/" }); });
    await screen.findByRole("button", { name: "Update" });
    expect(updater.calls).not.toContain("download");
    await act(async () => { await ui.router.navigate({ to: "/settings" }); });
    await userEvent.click(await screen.findByText("Update source"));
    await userEvent.clear(screen.getByLabelText("Update server"));
    expect(screen.queryByRole("button", { name: "Update to 0.2.0" })).toBeNull();
  });
});

it("makes returning to the active game the first action on Play", async () => {
  const ui = renderApp();
  await enterTestGame();
  await startTestMatch();
  await screen.findByRole("region", { name: "Your hand" }, { timeout: 5000 });
  await act(async () => { await ui.router.navigate({ to: "/hub" }); });
  const play = await screen.findByRole("region", { name: "Ways to play" });
  const back = await screen.findByRole("button", { name: "Back to your game" });
  expect(play.querySelector("button")).toBe(back);
  await userEvent.click(back);
  expect(await screen.findByRole("region", { name: "Your hand" })).toBeVisible();
});
