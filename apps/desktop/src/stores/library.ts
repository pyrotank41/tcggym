import { disarm } from "../lib/recovery.ts";
import { forgetClock } from "../lib/matchTimer.ts";
import { createStore } from "zustand/vanilla";
import type { EngineClient, PackInfo, PackSource, PrivatePackListing, ReplayListing, SaveInfo } from "@tcggym/engine-client";

export const privatePackId = (pack: PrivatePackListing) => pack.pack_id ?? pack.name;

export function isPrivatePack(packs: PrivatePackListing[], id: string) {
  // The desktop resolves built-in games first, even if a folder claims the same ID.
  return id !== "onepiece-ruleset" && id !== "gin-rummy" && packs.some(p => privatePackId(p) === id);
}

export interface LibraryState {
  gameRevision: number;
  pack: PackInfo | null;
  loading: boolean;
  error: string | null;
  saves: SaveInfo[];
  replays: ReplayListing[];
  /** Private packs the app found (empty when there are none, so nothing is shown). */
  privatePacks: PrivatePackListing[];
  load(source: PackSource): Promise<PackInfo | null>;
  select(pack: PackInfo): void;
  loadIncluded(): Promise<PackInfo | null>;
  loadFolder(path: string): Promise<PackInfo | null>;
  loadPrivate(name: string): Promise<PackInfo | null>;
  refresh(): Promise<void>;
  deleteSave(id: string): Promise<void>;
  clearError(): void;
}

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function createLibraryStore(client: EngineClient) {
  return createStore<LibraryState>((set, get) => {
    const load = async (source: Parameters<EngineClient["loadPack"]>[0]) => {
      set({ loading: true, error: null });
      try {
        const pack = await client.loadPack(source);
        set({ pack, loading: false });
        return pack;
      } catch (e) {
        set({ loading: false, error: msg(e) });
        return null;
      }
    };
    return {
      gameRevision: 0,
      pack: null,
      loading: false,
      error: null,
      saves: [],
      replays: [],
      privatePacks: [],
      load,
      select: (pack) => set({ pack, error: null }),
      loadIncluded: () => load({ kind: "onepiece" }),
      loadFolder: (path) => load({ kind: "folder", path }),
      loadPrivate: (name) => load({ kind: "private", name }),
      async refresh() {
        try {
          const [saves, replays, privatePacks] = await Promise.all([client.listSaves(), client.listReplays(), client.listPrivatePacks()]);
          set({ saves, replays, privatePacks });
        } catch (e) {
          set({ error: msg(e) });
        }
      },
      async deleteSave(id) {
        try {
          await client.deleteSave(id);
          disarm(id);
          forgetClock(id);
          await get().refresh();
        } catch (e) {
          set({ error: msg(e) });
        }
      },
      clearError: () => set({ error: null }),
    };
  });
}
