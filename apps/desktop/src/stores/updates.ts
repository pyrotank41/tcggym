import { version as interfaceVersion } from "../../package.json";
import { createStore } from "zustand/vanilla";

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  notes: string | null;
  date: string | null;
}
export interface PictureOffer { packId: string; installed: string; version: string }
export type GameCheck = string | { notice: string | null; pictures: PictureOffer };
export interface PreviewChannel { beta: boolean; waiting: boolean; version: string | null }
export type UpdateProgress = { event: "started"; total: number | null } | { event: "chunk"; downloaded: number } | { event: "finished" };

/** What the shell offers for updates. The installed app implements it with Tauri's updater; nothing else has one. */
export interface Updater {
  appVersion(): Promise<string>;
  checkGames?(): Promise<GameCheck | null>;
  /** "Beta rules (test formats)" (formerly "Preview cards (beta)"): read it, or turn it on or off. A change waits for the current match or room. */
  previewCards?(beta?: boolean): Promise<PreviewChannel>;
  betaDescription?(pack: string, online: boolean): Promise<{ notes: string; url: string | null } | null>;
  releasePages?(pack: string, version: string): Promise<{ rules: string | null; cards: string | null } | null>;
  /** Open a pre-filled public report for a preview card that plays wrong. */
  reportPreviewCard?(card: string, version: string): Promise<void>;
  /** Asks the server at `endpoint`; null means "already on the newest version". Rejects with a plain-language message. */
  check(endpoint: string): Promise<UpdateInfo | null>;
  download(onProgress: (p: UpdateProgress) => void): Promise<void>;
  apply(restart?: boolean): Promise<boolean>;
  confirm(version: string): Promise<void>;
  restart(): Promise<void>;
}

export type UpdateStatus = "unsupported" | "idle" | "checking" | "current" | "available" | "downloading" | "staged" | "applying" | "ready" | "error";

export interface UpdatesState {
  status: UpdateStatus;
  version: string | null;
  info: UpdateInfo | null;
  downloaded: number;
  total: number | null;
  error: string | null;
  updated: boolean;
  startupDone: boolean;
  confirming: boolean;
  startupOffer: boolean;
  /** Block installation while connecting or waiting in a room. */
  roomActive: boolean;
  gameNotice: string | null;
  pendingGameRefresh: boolean;
  pictureCheck: number;
  pictureOffer: PictureOffer | null;
  checkGameFeeds(): Promise<GameCheck | null>;
  gameUpdateFound(result: GameCheck, automatic: boolean): void;
  dismissed: string | null;
  restartRequested: boolean;
  loadVersion(): Promise<void>;
  check(opts?: { quiet?: boolean }): Promise<void>;
  download(automatic?: boolean): Promise<void>;
  apply(automatic?: boolean): Promise<void>;
  restart(): Promise<void>;
  startupCheck(enabled: boolean): Promise<void>;
}

const message = (e: unknown) => typeof e === "string" ? e : e instanceof Error ? e.message : "The update failed.";

export function createUpdatesStore(updater: Updater | undefined, endpoint: () => string, automaticChecks = () => true) {
  let feeds: Promise<GameCheck | null> | undefined;
  return createStore<UpdatesState>((set, get) => ({
    status: updater ? "idle" : "unsupported",
    version: null,
    info: null,
    downloaded: 0,
    total: null,
    error: null,
    updated: false,
    startupDone: false,
    confirming: !!updater,
    startupOffer: false,
    roomActive: false,
    gameNotice: null,
    pendingGameRefresh: false,
    pictureCheck: 0,
    pictureOffer: null,
    checkGameFeeds() {
      if (!updater?.checkGames) return Promise.reject(new Error("Game updates are unavailable."));
      return feeds ??= updater.checkGames().finally(() => { feeds = undefined; });
    },
    gameUpdateFound(result, automatic) {
      const notice = typeof result === "string" ? result : result.notice;
      const pictures = typeof result === "string" ? null : result.pictures;
      set(s => ({
        gameNotice: automatic && notice ? notice : s.gameNotice,
        pendingGameRefresh: s.pendingGameRefresh || !!notice?.startsWith("New "),
        pictureCheck: s.pictureCheck + (pictures ? 1 : 0),
        pictureOffer: pictures ?? s.pictureOffer,
      }));
    },
    dismissed: null,
    restartRequested: false,
    async loadVersion() {
      if (!updater) return;
      try {
        const version = await updater.appVersion();
        set({ version });
        const key = "tcggym.lastVersion";
        const last = localStorage.getItem(key);
        localStorage.setItem(key, version);
        if (last && last !== version) set({ updated: true });
      } catch {
        /* the version is only shown, never needed */
      }
    },
    async check(opts = {}) {
      if (!updater) return;
      const busy = get().status;
      if (["checking", "downloading", "staged", "applying", "ready"].includes(busy)) return;
      if (opts.quiet && busy === "available" && !get().startupOffer && get().dismissed !== get().info?.version) return;
      set({ status: "checking", startupOffer: false, restartRequested: false, error: null });
      try {
        const info = await updater.check(endpoint());
        set(info ? { status: "available", info, startupOffer: !!opts.quiet } : { status: "current", info: null });
      } catch (e) {
        set(opts.quiet ? { status: "idle" } : { status: "error", error: typeof e === "string" ? e : e instanceof Error ? e.message : "The update check failed." });
      }
    },
    async download(automatic = false) {
      if (!updater || get().status !== "available") return;
      set({ status: "downloading", startupOffer: automatic, downloaded: 0, total: null, error: null });
      try {
        await updater.download((p) => {
          if (p.event === "started") set({ total: p.total });
          else if (p.event === "chunk") set({ downloaded: p.downloaded });
        });
        set({ status: "staged" });
      } catch (e) {
        set({ status: "error", error: message(e) });
      }
    },
    async apply(automatic = false) {
      if (!updater || get().roomActive || get().status !== "staged") return;
      set({ status: "applying" });
      try {
        if (await updater.apply(get().restartRequested)) return; // A fresh interface will acknowledge the trial.
        if (automatic || get().restartRequested) await updater.restart();
        else set({ status: "ready" });
      } catch (e) {
        set({ status: "error", error: typeof e === "string" ? e : e instanceof Error ? e.message : "The update failed." });
      }
    },
    async restart() {
      if (!updater || get().roomActive || get().status !== "ready") return;
      try {
        await updater.restart();
      } catch (e) {
        set({ status: "error", error: typeof e === "string" ? e : "The app could not restart. Close it and open it again." });
      }
    },
    async startupCheck(enabled) {
      if (!updater || get().startupDone) return;
      set({ startupDone: true });
      try {
        await updater.confirm(interfaceVersion);
      } catch (e) {
        set({ status: "error", error: message(e) });
      }
      set({ confirming: false });
      await get().loadVersion();
      if (enabled && automaticChecks() && get().status === "idle") await get().check({ quiet: true });
    },
  }));
}

/** Webviews can suspend timers during sleep without emitting a resume event.
 * Compare wall-clock time on the next tick so even a short nap prompts a check. */
export function scheduleGameChecks(
  check: () => Promise<GameCheck | null>,
  enabled: () => boolean,
  notify: (message: GameCheck) => void,
) {
  let live = true;
  let running = false;
  let reconnect = false;
  const run = async () => {
    if (!live || running || !enabled()) return;
    running = true;
    reconnect = false;
    try {
      const notice = await check();
      if (live && enabled() && notice) notify(notice);
    } catch {
      // An offline request may fail just after the connection returns.
      if (reconnect) queueMicrotask(run);
    } finally {
      running = false;
    }
  };
  const hour = 60 * 60_000;
  const tick = 15_000;
  let lastTick = Date.now();
  let next = lastTick + hour;
  const resume = () => {
    lastTick = Date.now();
    next = lastTick + hour;
    void run();
  };
  const poll = () => {
    const now = Date.now();
    if (now >= next || now - lastTick > 2 * tick || now < lastTick) resume();
    else lastTick = now;
  };
  const online = () => {
    if (running) reconnect = true;
    else resume();
  };
  const launch = setTimeout(run, 0);
  const timer = setInterval(poll, tick);
  window.addEventListener("online", online);
  document.addEventListener("resume", resume);
  window.addEventListener("focus", poll);
  document.addEventListener("visibilitychange", poll);
  return () => {
    live = false;
    clearTimeout(launch);
    clearInterval(timer);
    window.removeEventListener("online", online);
    document.removeEventListener("resume", resume);
    window.removeEventListener("focus", poll);
    document.removeEventListener("visibilitychange", poll);
  };
}
