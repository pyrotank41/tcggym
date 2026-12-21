import { createStore } from "zustand/vanilla";
import type { PackInfo } from "@tcggym/engine-client";

/** Progress of a running download, as the Rust side reports it. */
export interface ArtProgress {
  total: number;
  done: number;
  downloaded: number;
  skipped: number;
  failed: number;
}

export interface ArtOutcome {
  total: number;
  downloaded: number;
  skipped: number;
  failed: number;
  failed_ids: string[];
  first_error: string | null;
  cancelled: boolean;
  folder: string;
  default_folder: boolean;
}

/** What the desktop shell offers for card art. The installed app implements it; a browser preview has none. */
export type PackageAction = "import" | "export" | "download" | "folder";
export type PictureSource = {
  id: string; kind: "hosted" | "folder" | "link" | "file" | "library" | "game";
  selected?: boolean; link?: string | null;
  name: string; count: number; version: string | null; updated: number;
};
export type SourceEdit = { type: "list" | "open" } | { type: "remove"; id: string } | { type: "select"; id: string };
export type Transfer = { phase: string; done: number; total: number };
export type LibraryInfo = { game: string; total: number; present: number; missing: string[]; shared: number };
/** The public One Piece card list (no sign-in) and the optional community card source. */
export type CommunitySource = { label: string; version: string; count: number };
/** `problem`: the community source is set but doesn't work with the current rules, so official cards are in use. */
export type CardDataStatus = { version: string | null; community: CommunitySource | null; problem?: string | null; active: string | null; waiting: boolean };
export type CardDataAction = { type: "status" } | { type: "community_file" } | { type: "community_link"; link: string } | { type: "community_remove" };
export interface ArtTools {
  /** One Piece card pictures, added after sign-in. They never change a game. */
  pictures?(action: "status" | "check" | "install" | "stage" | "activate" | "remove", progress: (p: Transfer) => void): Promise<string | null>;
  cardData?(action: CardDataAction): Promise<CardDataStatus>;
  sources?(pack: string, folder: string, edit: SourceEdit): Promise<PictureSource[]>;
  noticeVersion?(): Promise<string | null>;
  library?(pack: string | null, folder: string): Promise<LibraryInfo>;
  transfer?(action: PackageAction, pack: string | null, folder: string, link: string | null, progress: (p: Transfer) => void, replace?: string, rememberLink?: boolean, sourceName?: string): Promise<number | null>;
  /** How many of the pack's cards already have an image in `folder` ("" means no folder yet). */
  status(packId: string, folder: string): Promise<{ total: number; present: number }>;
  /** Download after the player confirmed. `again` replaces files that exist. Resolves when finished or cancelled. */
  start(packId: string, folder: string, again: boolean, onProgress: (p: ArtProgress) => void): Promise<ArtOutcome>;
  cancel(): Promise<void>;
}

export type ArtStatusKind = "idle" | "running" | "done" | "error";

export interface ArtState {
  pictureVersion?: string | null;
  pendingPictures: string | null;
  openPictures: boolean;
  changePictures(action: "install" | "stage" | "remove"): Promise<void>;
  activatePictures(): Promise<void>;
  pictureProgress: Transfer | null;
  pictureMessage: string | null;
  cardData?: CardDataStatus | null;
  transfer: Transfer | null;
  receipt: string | null;
  revision: number;
  movePackage(action: PackageAction, pack: PackInfo | null, link?: string, replace?: string, rememberLink?: boolean, sourceName?: string): Promise<void>;
  kind: ArtStatusKind;
  progress: ArtProgress | null;
  outcome: ArtOutcome | null;
  error: string | null;
  /** Cards of the pack that already have an image in the art folder (null: not known). */
  local: { total: number; present: number } | null;
  /** Looks at the folder (file names only). Never fails loudly. */
  refresh(pack: PackInfo | null): Promise<void>;
  /** Only ever called after the player confirmed. */
  start(pack: PackInfo, opts?: { again?: boolean }): Promise<void>;
  cancel(): Promise<void>;
  reset(): void;
}

const msg = (e: unknown) => (e instanceof Error ? e.message : typeof e === "string" ? e : "Something went wrong while getting the card art.");

export function createArtStore(tools: ArtTools | undefined, getFolder: () => string, setFolder: (f: string) => void) {
  return createStore<ArtState>((set, get) => ({
    pendingPictures: null,
    openPictures: false,
    async changePictures(action) {
      if (!tools?.pictures || get().kind === "running") return;
      set({ kind: "running", pictureMessage: null, pictureProgress: {
        phase: action === "remove" ? "Removing" : "Connecting", done: 0, total: 0,
      } });
      try {
        const version = await tools.pictures(action, pictureProgress => set({ pictureProgress }));
        if (action === "remove") set(s => ({ pictureVersion: null, pendingPictures: null, revision: s.revision + 1 }));
        else set({ pendingPictures: version });
      } finally {
        set({ kind: "idle", pictureProgress: null });
      }
    },
    async activatePictures() {
      if (!tools?.pictures || !get().pendingPictures || get().kind === "running") return;
      set({ kind: "running" });
      try {
        const version = await tools.pictures("activate", () => {});
        if (version) set(s => ({ pictureVersion: version, pendingPictures: null, revision: s.revision + 1 }));
      } catch (e) {
        set({ pictureMessage: msg(e) });
      } finally {
        set({ kind: "idle" });
      }
    },
    pictureProgress: null,
    pictureMessage: null,
    transfer: null,
    receipt: null,
    revision: 0,
    async movePackage(action, pack, link, replace, rememberLink, sourceName) {
      if (!tools?.transfer || get().kind === "running") return;
      const phase = action === "download" ? "Connecting" : "Choosing file";
      set({ kind: "running", transfer: { phase, done: 0, total: 0 }, receipt: null, error: null, outcome: null, progress: null });
      try {
        const n = await tools.transfer(action, pack?.pack_id ?? null, getFolder(), link ?? null,
          (transfer) => { if (get().transfer) set({ transfer }); }, replace, !!rememberLink, sourceName);
        const receipt = n === null ? null : action === "export" ? n.toLocaleString() + " images exported." :
          n === 0 ? "Your library already has these images." : n.toLocaleString() + " images added. Ready to play.";
        set({ transfer: null, receipt, kind: "idle", revision: get().revision + 1 });
        await get().refresh(pack);
      } catch (e) {
        set({ transfer: null, receipt: msg(e), kind: "idle", revision: get().revision + 1 });
      }
    },
    kind: "idle",
    progress: null,
    outcome: null,
    error: null,
    local: null,
    async refresh(pack) {
      if (!tools || !pack || (!pack.art_source && !tools.library)) return set({ local: null });
      try {
        set({ local: await tools.status(pack.pack_id, getFolder()) });
      } catch {
        set({ local: null });
      }
    },
    async start(pack, opts = {}) {
      if (!tools || get().kind === "running") return;
      set({ kind: "running", progress: { total: pack.cards.length, done: 0, downloaded: 0, skipped: 0, failed: 0 }, outcome: null, error: null });
      try {
        const out = await tools.start(pack.pack_id, getFolder(), !!opts.again, (p) => set({ progress: p }));
        // A folder the app made for the player is remembered as their art folder.
        if (out.default_folder && !getFolder()) setFolder(out.folder);
        set(s => ({ kind: "done", outcome: out, progress: null, revision: s.revision + 1 }));
        await get().refresh(pack);
      } catch (e) {
        set({ kind: "error", error: msg(e), progress: null });
      }
    },
    async cancel() {
      try {
        await tools?.cancel();
      } catch {
        /* the run ends by itself */
      }
    },
    reset: () => set({ kind: "idle", progress: null, outcome: null, error: null }),
  }));
}
