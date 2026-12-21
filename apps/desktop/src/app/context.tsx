import { onlineTable, createRoomStore, type RoomState } from "../stores/room.ts";
import { createContext, useContext, useEffect, useMemo, type ReactNode } from "react";
import { useStore } from "zustand";
import type { StoreApi } from "zustand/vanilla";
import type { EngineClient } from "@tcggym/engine-client";
import { createProfileStore, type ProfileState } from "../stores/profile.ts";
import { createGameStore, type GameState } from "../stores/game.ts";
import { createLibraryStore, isPrivatePack, type LibraryState } from "../stores/library.ts";
import { createReplayStore, type ReplayState } from "../stores/replay.ts";
import { createArtStore, type ArtState, type ArtTools } from "../stores/art.ts";
import { createUpdatesStore, type Updater, type UpdatesState } from "../stores/updates.ts";
import { ANIM_MS, createSettingsStore, type SettingsState } from "../stores/settings.ts";
import { createAccountStore, type AccountState } from "../stores/account.ts";

/**
 * What only the shell can do: native file and folder dialogs. The dialogs are opened and
 * remembered by the Rust side (a path the player has not picked there is refused by every
 * command), so these return the picked path only for showing and sending back.
 */
export interface Platform {
  setSessionActive?(active: boolean): Promise<void>;
  watchDeckLinks?(receive: (list: string) => void): Promise<void>;
  gameInstallStatus?(): Promise<"absent" | "installed" | "restore">;
  installGame?(): Promise<void>;
  removeGame?(): Promise<void>;
  account?: import("../components/AccountCard.tsx").Account;
  /** Which new sign-ins the account service accepts. Absent or failing: show both. */
  accountMethods?: import("../components/AccountCard.tsx").SignInMethods;
  pickFolder(title: string, purpose: "pack" | "art"): Promise<string | null>;
  pickReplayFile(): Promise<string | null>;
  pickReplaySavePath(defaultName: string): Promise<string | null>;
  /** Opens a page from `lib/links.ts`, a tcggym.org page or an Apps list link in the system browser. Anything else is refused. */
  openLink?(url: string): Promise<void>;
  openProgramLink?(program: string, url: string): Promise<void>;
  /** The Apps list from tcggym.org. Rejects when offline: show only what comes with the app. */
  playShortcuts?(owner: string, edit?: { listing: string; added: boolean }): Promise<string[]>;
  appsDirectory?(): Promise<import("../lib/links.ts").AppListing[]>;
  /** Tests can supply a platform without native integrations. */
  native: boolean;
  /** In-app updates. Only the installed app has them; a browser preview has none. */
  updater?: Updater;
  /** Getting card images from the pack's art source. Only the installed app has it. */
  art?: ArtTools;
}

export interface Services {
  client: EngineClient;
  platform: Platform;
  settings: StoreApi<SettingsState>;
  library: StoreApi<LibraryState>;
  room: StoreApi<RoomState>;
  game: StoreApi<GameState>;
  profile: StoreApi<ProfileState>;
  replay: StoreApi<ReplayState>;
  updates: StoreApi<UpdatesState>;
  art: StoreApi<ArtState>;
  /** Who is signed in. `platform.account` updates it on status and session changes. */
  account: StoreApi<AccountState>;
}

export function createServices(client: EngineClient, native: Platform, opts: { programDelayMs?: number } = {}): Services {
  const account = createAccountStore(native.account);
  const platform: Platform = native.account ? { ...native, account: account.account } : native;
  const settings = createSettingsStore();
  const profile = createProfileStore();
  if (opts.programDelayMs !== undefined) settings.setState({ programDelayMs: opts.programDelayMs });
  const library = createLibraryStore(client);
  const replay = createReplayStore(client);
  const room = createRoomStore();
  const game = createGameStore(client, () => settings.getState().programDelayMs, () => {
    const st = settings.getState();
    return st.cardAnimations ? ANIM_MS[st.animSpeed] : 0;
  }, profile, () => settings.getState().timer, () => settings.getState().allowUndo, settings.getState().selectPack);
  const updates = createUpdatesStore(platform.updater, () => settings.getState().updateServer, () => settings.getState().autoCheckUpdates);
  let warned = false;
  const syncRoom = () => {
    const { lobby, connecting, restoring } = room.getState();
    const active = (!!lobby && !lobby.ended) || connecting || restoring || onlineTable(game.getState());
    const warn = (!!lobby && !lobby.ended && !lobby.onDevice) || onlineTable(game.getState());
    if (warn !== warned) {
      warned = warn;
      void platform.setSessionActive?.(warn).catch(() => { warned = !warn; });
    }
    if (active !== updates.getState().roomActive) updates.setState({ roomActive: active });
  };
  room.subscribe(syncRoom);
  game.subscribe((state, old) => {
    const s = state.snapshot;
    if (state.pack && s?.status === "over" && s.online?.session_id &&
        (old.snapshot?.game_id !== s.game_id || old.snapshot.status !== "over")) {
      room.setState({ lobby: {
        between: true, modern: true, opponent: state.appMatch, pack: state.pack, invitation: s.online.session_id, automatic: false, status: null,
        admission: { game_id: s.game_id, code: s.online.session_id, seat: s.human_seat, board: state.pack },
        deck: s.observation.decks[s.human_seat] ?? "", format: s.online.format ?? undefined,
      }, attached: false, failed: false });
    }
    if (onlineTable(state) !== onlineTable(old)) syncRoom();
  });
  // A different account on this computer must never inherit the previous seat.
  account.store.subscribe((next, previous) => {
    if (!previous.status?.public_id || previous.status.public_id === next.status?.public_id) return;
    replay.getState().accountChanged();
    const lobby = room.getState().lobby;
    if (lobby && !lobby.onDevice) {
      room.getState().clear(lobby.admission.game_id);
      void client.closeGame(lobby.admission.game_id);
    }
    if (game.getState().snapshot?.online) void game.getState().leave();
  });
  // A save or a replay can be opened directly from Home, without visiting its game page.
  library.subscribe((state, old) => {
    if (state.pack && state.pack !== old.pack) settings.getState().selectPack(state.pack.pack_id);
  });
  replay.subscribe((state, old) => {
    if (state.pack !== old.pack) {
      const pack = state.pack ?? library.getState().pack;
      if (pack) settings.getState().selectPack(pack.pack_id);
    }
  });
  return {
    client, platform, settings, profile, library, game, replay, room,
    updates,
    art: createArtStore(platform.art, () => settings.getState().artFolder, (f) => settings.getState().set({ artFolder: f })),
    account: account.store,
  };
}

export function useProfile<T>(sel: (s: ProfileState) => T): T {
  return useStore(useServices().profile, sel);
}

const Ctx = createContext<Services | null>(null);

export function ServicesProvider({ services, children }: { services: Services; children: ReactNode }) {
  const theme = useStore(services.settings, (s) => s.theme);
  useEffect(() => {
    const root = document.documentElement;
    if (theme === "system") root.removeAttribute("data-theme");
    else root.setAttribute("data-theme", theme);
  }, [theme]);
  return <Ctx.Provider value={services}>{children}</Ctx.Provider>;
}

/** For parts also drawn outside the app shell (tests, stand-alone previews). */
export function useOptionalServices(): Services | null {
  return useContext(Ctx);
}

export function useServices(): Services {
  const s = useContext(Ctx);
  if (!s) throw new Error("ServicesProvider is missing");
  return s;
}

export function useSettings<T>(sel: (s: SettingsState) => T): T {
  return useStore(useServices().settings, sel);
}
export function useLibrary<T>(sel: (s: LibraryState) => T): T {
  return useStore(useServices().library, sel);
}
/** Keep the full library intact so toggling Advanced never changes the files. */
export function usePackVisible() {
  const advanced = useSettings(s => s.advanced);
  const packs = useLibrary(s => s.privatePacks);
  return useMemo(() => (id: string) => advanced || !isPrivatePack(packs, id), [advanced, packs]);
}

/** A remembered folder or private game may still be selected when Advanced is turned off. */
export function useVisiblePack() {
  const advanced = useSettings(s => s.advanced);
  return useLibrary(s => advanced || s.pack?.bundled ? s.pack : null);
}

export function useRoom<T>(sel: (s: RoomState) => T): T {
  return useStore(useServices().room, sel);
}

export function useGame<T>(sel: (s: GameState) => T): T {
  return useStore(useServices().game, sel);
}
export function useReplay<T>(sel: (s: ReplayState) => T): T {
  return useStore(useServices().replay, sel);
}

export function useUpdates<T>(sel: (s: UpdatesState) => T): T {
  return useStore(useServices().updates, sel);
}

export function useArt<T>(sel: (s: ArtState) => T): T {
  return useStore(useServices().art, sel);
}

/** `undefined` while unknown, `null` for a guest. */
export function useAccount<T>(sel: (s: AccountState) => T): T {
  return useStore(useServices().account, sel);
}

export function useStable<T>(f: () => T): T {
  return useMemo(f, []); // eslint-disable-line react-hooks/exhaustive-deps
}
