import type { EngineClient } from "./client.ts";
import type { DeckRulesInfo, LocalDeck, HubRequest, HubUpdate, Choice, GameSnapshot, PackInfo, PackSource, PrivatePackListing, ReplayFrame, ReplayInfo, ReplayListing, ReplaySource, SaveInfo, StartRequest } from "./types.ts";

/**
 * DEV-ONLY backend: the real Rust engine compiled to WebAssembly (crate `tcggym-wasm`), so the real
 * interface can be driven in a browser harness. It is not used by the shipped app.
 *
 * What differs from the native app (kept minimal):
 * - there is no disk: private packs are fetched from the dev server (`PackFiles`), saves and replays
 *   are kept in the browser's localStorage;
 * - no folder picking: `loadPack({kind:"folder"})`, art folders and replay files by path are refused;
 * - replays keep the same rule as the app: a replay is refused while a resumable save of that game exists.
 */
export interface WasmBackend {
  /** The `call` of the generated `Engine` class: result JSON text, or throws the error text. */
  call(command: string, argsJson: string): string;
}

/** Where private pack files come from (the dev server reads them from the user's own disk). */
export interface PackFiles {
  list(): Promise<PrivatePackListing[]>;
  /** Every `.json` file of a pack folder as (relative path, text). */
  files(name: string): Promise<[string, string][]>;
}

interface SaveRow {
  info: SaveInfo;
  blob: string;
  source: PackSource | null;
}
interface ReplayRow {
  listing: ReplayListing;
  blob: string;
  source: PackSource | null;
}

const SAVES_KEY = "tcggym.web.saves";
const REPLAYS_KEY = "tcggym.web.replays";

function read<T>(key: string): T[] {
  try {
    const t = localStorage.getItem(key);
    return t ? (JSON.parse(t) as T[]) : [];
  } catch {
    return [];
  }
}
function write(key: string, rows: unknown[]) {
  try {
    localStorage.setItem(key, JSON.stringify(rows));
  } catch (e) {
    throw new Error(`the browser would not store it (${e instanceof Error ? e.message : String(e)})`);
  }
}

/** A seed nobody can guess, as the decimal text the app wants. */
export function randomSeed(): string {
  const b = new BigUint64Array(1);
  crypto.getRandomValues(b);
  return b[0]!.toString();
}

const seedOf = (blob: string) => /"seed":(\d+)/.exec(blob)?.[1] ?? null;
const decksOf = (blob: string): string => {
  try {
    return JSON.stringify((JSON.parse(blob) as { state?: { decks?: string[] } }).state?.decks ?? null);
  } catch {
    return "null";
  }
};
/** Is this stored blob a save or replay of the game with this seed and these decks? */
const sameGame = (blob: string, seed: string, decks: string[]) => seedOf(blob) === seed && decksOf(blob) === JSON.stringify(decks);

export class WasmClient implements EngineClient {
  readonly bundledSources: PackSource[] = [{ kind: "gin-rummy" }];
  /** Pack id -> how it was loaded, so a save or replay can load its pack again. */
  private sources = new Map<string, PackSource>();

  constructor(
    private engine: WasmBackend,
    private packs: PackFiles,
    private nextSeed: () => string = randomSeed,
  ) {}

  private call<T>(cmd: string, args: Record<string, unknown> = {}): T {
    try {
      return JSON.parse(this.engine.call(cmd, JSON.stringify(args))) as T;
    } catch (e) {
      throw new Error(typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
    }
  }

  async loadPack(source: PackSource): Promise<PackInfo> {
    let info: PackInfo;
    if (source.kind === "private") {
      const files = await this.packs.files(source.name);
      info = this.call<PackInfo>("load_pack_files", { files });
    } else {
      if (source.kind === "folder") throw new Error("choosing a pack folder needs the desktop app; in the browser harness use the private pack list");
      info = this.call<PackInfo>("load_pack", { source });
    }
    this.sources.set(info.pack_id, source);
    return info;
  }
  listPrivatePacks() {
    return this.packs.list();
  }
  async packInfo(packId: string) {
    return this.call<PackInfo>("pack_info", { packId });
  }
  async startGame(request: StartRequest) {
    const seed = request.seed && request.seed.trim() ? request.seed : this.nextSeed();
    return this.call<GameSnapshot>("start_game", { request: { ...request, seed } });
  }
  async hubRules(packId: string) {
    return this.call<DeckRulesInfo>("hub_rules", { packId });
  }
  async validateDeck(packId: string, deck: LocalDeck, format?: string) {
    this.call("validate_deck", { packId, deck, format });
  }
  async startHub(request: HubRequest) {
    return this.call<HubUpdate>("start_hub", { request, freshSeed: this.nextSeed() });
  }
  async chooseHub(gameId: number, choice: Choice) {
    const update = this.call<HubUpdate>("choose", { gameId, choice });
    return "handover" in update ? update : this.finished(update);
  }
  async revealSeat(gameId: number) {
    return this.call<GameSnapshot>("reveal_seat", { gameId });
  }
  async rematchHub(gameId: number, matchId: string) {
    return this.call<HubUpdate>("rematch_hub", { gameId, matchId, freshSeed: this.nextSeed() });
  }
  async loadHub(saveId: string) {
    const row = read<SaveRow>(SAVES_KEY).find((r) => r.info.id === saveId);
    if (!row) throw new Error(`no save ${saveId}`);
    await this.ensurePack(row.info.pack_id, row.source);
    return this.call<HubUpdate>("load_hub", { text: row.blob });
  }
  async snapshot(gameId: number) {
    return this.call<GameSnapshot>("game_snapshot", { gameId });
  }
  async choose(gameId: number, choice: Choice) {
    return this.finished(this.call<GameSnapshot>("choose", { gameId, choice }));
  }
  async programMove(gameId: number) {
    return this.finished(this.call<GameSnapshot>("program_move", { gameId }));
  }
  async concede(gameId: number) {
    return this.finished(this.call<GameSnapshot>("concede", { gameId }));
  }
  async closeGame(gameId: number) {
    this.call<null>("close_game", { gameId });
  }

  /** Same rule as the app: once a game is over, every save of it is removed. */
  private finished(snap: GameSnapshot): GameSnapshot {
    if (snap.outcome?.seed !== undefined) {
      const { seed, decks } = snap.outcome;
      const rows = read<SaveRow>(SAVES_KEY);
      const keep = rows.filter((r) => snap.hub ? r.info.id !== `hub-${snap.hub.match_id}` : !sameGame(r.blob, seed, decks));
      if (keep.length !== rows.length) {
        try {
          write(SAVES_KEY, keep);
        } catch {
          // The game already ended in the engine. Replay export still checks for any save left behind.
        }
      }
    }
    return snap;
  }

  async saveGame(gameId: number): Promise<SaveInfo> {
    const { blob, info } = this.call<{ blob: string; info: SaveInfo }>("save_game_json", { gameId });
    const rows = read<SaveRow>(SAVES_KEY);
    const n = rows.reduce((m, r) => Math.max(m, Number(/^save-(\d+)$/.exec(r.info.id)?.[1] ?? 0)), 0) + 1;
    const saved: SaveInfo = { ...info, id: info.id || `save-${n}`, modified: Math.floor(Date.now() / 1000) };
    write(SAVES_KEY, [...rows.filter((r) => r.info.id !== saved.id), { info: saved, blob, source: this.sources.get(info.pack_id) ?? null }]);
    return saved;
  }
  async listSaves() {
    return read<SaveRow>(SAVES_KEY)
      .map((r) => r.info)
      .sort((a, b) => (b.modified ?? 0) - (a.modified ?? 0) || b.id.localeCompare(a.id));
  }
  async deleteSave(saveId: string) {
    const rows = read<SaveRow>(SAVES_KEY);
    const row = rows.find((r) => r.info.id === saveId);
    if (!row) throw new Error(`no save ${saveId}`);
    write(SAVES_KEY, rows.filter((r) => r.info.id !== saveId));
  }
  async loadGame(saveId: string) {
    const row = read<SaveRow>(SAVES_KEY).find((r) => r.info.id === saveId);
    if (!row) throw new Error(`no save ${saveId}`);
    await this.ensurePack(row.info.pack_id, row.source);
    return this.finished(this.call<GameSnapshot>("load_game_json", { text: row.blob }));
  }

  /** A save or replay needs its pack loaded; load it again from where it came from. */
  private async ensurePack(packId: string, source: PackSource | null) {
    try {
      this.call("pack_info", { packId });
    } catch {
      if (source) await this.loadPack(source);
    }
  }

  async exportReplay(gameId: number, dest?: string | null) {
    if (dest) throw new Error("choosing a replay file needs the desktop app; the browser harness keeps replays in the browser");
    const { blob, listing } = this.call<{ blob: string; listing: ReplayListing }>("replay_json", { gameId });
    const seed = /"seed":\s*(\d+)/.exec(blob)?.[1] ?? "";
    if (read<SaveRow>(SAVES_KEY).some((r) => sameGame(r.blob, seed, listing.decks))) {
      throw new Error("this game still has a resumable save, so its replay is refused (a replay would reveal that game's hidden cards)");
    }
    const rows = read<ReplayRow>(REPLAYS_KEY);
    const n = rows.reduce((m, r) => Math.max(m, Number(/^replay-(\d+)$/.exec(r.listing.id)?.[1] ?? 0)), 0) + 1;
    const id = listing.id || `replay-${n}`;
    write(REPLAYS_KEY, [...rows.filter((r) => r.listing.id !== id), { listing: { ...listing, id, modified: Math.floor(Date.now() / 1000) }, blob, source: this.sources.get(listing.pack_id) ?? null }]);
    return id;
  }
  async listReplays() {
    return read<ReplayRow>(REPLAYS_KEY)
      .map((r) => r.listing)
      .sort((a, b) => (b.modified ?? 0) - (a.modified ?? 0) || b.id.localeCompare(a.id));
  }
  async openReplay(source: ReplaySource): Promise<ReplayInfo> {
    if (source.kind !== "saved") throw new Error("opening a replay file by path needs the desktop app");
    const row = read<ReplayRow>(REPLAYS_KEY).find((r) => r.listing.id === source.id);
    if (!row) throw new Error(`no replay ${source.id}`);
    await this.ensurePack(row.listing.pack_id, row.source);
    if (row.listing.id.startsWith("hub-")) {
      const seed = /"seed":\s*(\d+)/.exec(row.blob)?.[1] ?? "";
      if (read<SaveRow>(SAVES_KEY).some((save) => sameGame(save.blob, seed, row.listing.decks))) throw new Error("This deal still has a resumable save.");
      return this.call<ReplayInfo>("open_hub_replay", { text: row.blob });
    }
    return this.call<ReplayInfo>("open_replay_json", { text: row.blob });
  }
  async replayFrame(replayId: number, step: number, seat: number) {
    return this.call<ReplayFrame>("replay_frame", { replayId, step, seat });
  }
  async closeReplay(replayId: number) {
    this.call<null>("close_replay", { replayId });
  }
  /** Card art the local web server offers for this pack (`/__art/<pack>/`, only when the server was given an art folder); else none. */
  private artIndex = new Map<string, Promise<Record<string, string>>>();
  async cardArt(packId: string, _folder: string, cardId: string) {
    if (typeof fetch !== "function" || !/^[A-Za-z0-9_-]{1,64}$/.test(packId)) return null;
    let idx = this.artIndex.get(packId);
    if (!idx) {
      idx = fetch(`/__art/${packId}/index.json`).then((r) => (r.ok ? (r.json() as Promise<Record<string, string>>) : {}), () => ({}));
      this.artIndex.set(packId, idx);
    }
    const file = (await idx)[cardId];
    return typeof file === "string" && /^[A-Za-z0-9_-]{1,64}\.(png|jpg|jpeg|webp)$/.test(file) ? `/__art/${packId}/${file}` : null;
  }
  /** The browser asks the server for art; no folder setting is needed. */
  readonly serverArt = true;
}
