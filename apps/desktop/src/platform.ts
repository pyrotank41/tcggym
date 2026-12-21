import { Channel, invoke } from "@tauri-apps/api/core";
import type { Platform } from "./app/context.tsx";
import type { Transfer, LibraryInfo, ArtOutcome, ArtProgress, ArtTools, CardDataStatus } from "./stores/art.ts";
import type { GameCheck, PreviewChannel, UpdateInfo, UpdateProgress, Updater } from "./stores/updates.ts";

export const isTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/**
 * Native dialogs. They are opened by the Rust side (commands `pick_*`), which also remembers the
 * choice; the interface holds no dialog permission and a path it did not get from here is refused.
 */
/** In-app updates: thin calls to the Rust side (`src-tauri/src/updater.rs`). The page holds no updater permission. */
export const nativeUpdater: Updater = {
  checkGames: () => invoke<GameCheck | null>("check_game_updates", { structured: true }),
  betaDescription: (pack, online) => invoke("beta_description", { pack, online }),
  releasePages: (pack, version) => invoke("release_pages", { pack, version }),
  previewCards: (beta) => invoke<PreviewChannel>("rules_channel", { beta: beta ?? null }),
  reportPreviewCard: (card, version) => invoke<void>("report_preview_card", { card, version }),
  appVersion: () => invoke<string>("app_version"),
  check: (endpoint) => invoke<UpdateInfo | null>("update_check", { endpoint }),
  download: (onProgress) => {
    const onEvent = new Channel<UpdateProgress>();
    onEvent.onmessage = onProgress;
    return invoke<void>("update_download", { onProgress: onEvent });
  },
  apply: (restart = false) => invoke<boolean>("update_apply", { restart }),
  confirm: (version) => invoke<void>("update_confirm", { version }),
  restart: async () => {
    await invoke("update_restart");
  },
};

/** Card art: thin calls to the Rust side (`src-tauri/src/art.rs`). The page never sees the address and holds no network permission. */
export const nativeArt: ArtTools = {
  pictures: (action, progress) => {
    const onProgress = new Channel<Transfer>();
    onProgress.onmessage = progress;
    return invoke<string | null>("onepiece_pictures", { action, onProgress });
  },
  cardData: (action) => invoke<CardDataStatus>("card_data", { action }),
  sources: (pack, folder, edit) => invoke("picture_sources", { pack, folder, edit }),
  noticeVersion: () => invoke("picture_notice"),
  library: (pack, folder) => invoke<LibraryInfo>("library_status", { pack, folder }),
  transfer: (action, pack, folder, link, progress, replace, rememberLink, sourceName) => {
    const onProgress = new Channel<Transfer>();
    onProgress.onmessage = progress;
    return invoke<number | null>("card_package", { action, pack, folder, link, sourceName: sourceName ?? null, rememberLink: !!rememberLink, replace: replace ?? null, onProgress });
  },
  status: (packId, folder) => invoke<{ total: number; present: number }>("art_status", { packId, folder }),
  start: (packId, folder, again, onProgress) => {
    const onEvent = new Channel<ArtProgress>();
    onEvent.onmessage = onProgress;
    return invoke<ArtOutcome>("art_download_start", { packId, folder, again, onProgress: onEvent });
  },
  cancel: async () => {
    await invoke("art_download_cancel");
  },
};

export async function nativePlatform(): Promise<Platform> {
  return {
    native: true,
    setSessionActive: active => invoke("set_session_active", { active }),
    watchDeckLinks: async receive => {
      const listener = new Channel<string>();
      listener.onmessage = receive;
      await invoke("watch_deck_links", { listener });
    },
    gameInstallStatus: () => invoke("game_install_status"),
    installGame: () => invoke("install_game"),
    removeGame: () => invoke("remove_game"),
    account: (action) => invoke("account", { action }),
    accountMethods: () => invoke("account_methods"),
    pickFolder: (title, purpose) => invoke<string | null>("pick_folder", { title, purpose }),
    pickReplayFile: () => invoke<string | null>("pick_replay_file"),
    pickReplaySavePath: (defaultName) => invoke<string | null>("pick_replay_save_path", { defaultName }),
    openProgramLink: (program, url) => invoke<void>("open_program_link", { program, url }),
    openLink: (url) => invoke<void>("open_link", { url }),
    playShortcuts: (owner, edit) => invoke("play_shortcuts", { owner, edit: edit ?? null }),
    appsDirectory: () => invoke("apps_directory"),
    updater: nativeUpdater,
    art: nativeArt,
  };
}
