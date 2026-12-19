import { invoke } from "@tauri-apps/api/core";
import type { EngineClient } from "./client.ts";
import type { OnlineHistoryEntry, RoomAdmission, RoomGame, RoomDeck, RoomStatus, RoomTimer, DeckRulesInfo, LocalDeck, HubRequest, HubUpdate, Choice, GameSnapshot, PackInfo, PackSource, PrivatePackListing, ReplayFrame, ReplayInfo, ReplayListing, ReplaySource, SaveInfo, StartRequest } from "./types.ts";

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    // Rust commands reject with a plain text message.
    throw new Error(typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
  }
}

// Local and hub IDs fit in u32. Room handles are above that range.
const roomId = (id: number) => id > 0xffffffff;
function room<T>(type: string, fields: Record<string, unknown>) {
  return call<T>("online_room", { action: { type, ...fields } });
}

/** The native backend: Tauri commands that call the Rust engine in-process. */
export class TauriClient implements EngineClient {
  loadPack(source: PackSource) {
    return call<PackInfo>("load_pack", { source });
  }
  listPrivatePacks() {
    return call<PrivatePackListing[]>("list_private_packs");
  }
  packInfo(packId: string, packVersion?: string, handoverId?: number) {
    return call<PackInfo>("pack_info", { packId, packVersion, handoverId });
  }
  startGame(request: StartRequest) {
    return call<GameSnapshot>("start_game", { request });
  }
  hubRules(packId: string) {
    return call<DeckRulesInfo>("hub_rules", { packId });
  }
  validateDeck(packId: string, deck: LocalDeck, format?: string) {
    return call<void>("validate_deck", { packId, deck, format });
  }
  startHub(request: HubRequest) {
    return call<HubUpdate>("start_hub", { request });
  }
  chooseHub(gameId: number, choice: Choice) {
    return call<HubUpdate>("choose", { gameId, choice });
  }
  revealSeat(gameId: number) {
    return call<GameSnapshot>("reveal_seat", { gameId });
  }
  rematchHub(gameId: number, matchId: string) {
    return call<HubUpdate>("rematch_hub", { gameId, matchId });
  }
  loadHub(saveId: string) {
    return call<HubUpdate>("load_hub", { saveId });
  }
  connectProgram(pack: string, deck: RoomDeck, format?: string) {
    return room<RoomAdmission>("connect", { pack, deck, format });
  }
  registeredPrograms(beta = false) { return room<string[]>("programs", { beta }); }
  onlinePrograms(beta = false) { return room<string[]>("programs", { beta, online_only: true }); }
  enterRoom(address: string, pack: string, deck: RoomDeck, code?: string, hasProgramSeat = false, selection?: RoomGame) {
    return room<RoomAdmission>("enter", { address, pack, deck, code: code ?? null, has_program_seat: hasProgramSeat, ...(selection && { selection }) });
  }
  sendRoomMessage(id: number, messageId: number, text: string, name?: string) {
    return room<void>("message", { id, message_id: messageId, text, name });
  }
  roomStatus(id: number) { return room<RoomStatus>("status", { id }); }
  readyRoom(id: number, generation: number, program?: string) {
    return program ? room<RoomStatus>("choose_program", { id, generation, program })
      : room<RoomStatus>("ready", { id, generation });
  }
  openRoomRecord(id: number) { return room<number | null>("open_record", { id }); }
  roomRecordFrame(id: number, step: number, seat: number) {
    return room<ReplayFrame>("record_frame", { id, step, seat });
  }
  configureRoom(id: number, generation: number, deck: RoomDeck, timer: RoomTimer) {
    return room<RoomStatus>("configure", { id, generation, deck, timer });
  }
  rematchRoom(id: number) { return room<RoomAdmission>("rematch", { id }); }
  roomPosition(id: number) {
    return room<GameSnapshot | null>("read", { id });
  }
  snapshot(gameId: number) {
    if (roomId(gameId)) return this.roomPosition(gameId).then(p => {
      if (!p) throw new Error("Waiting for another player.");
      return p;
    });
    return call<GameSnapshot>("game_snapshot", { gameId });
  }
  choose(gameId: number, choice: Choice, revision?: number) {
    if (roomId(gameId)) return room<GameSnapshot>("choose", { id: gameId, revision, choice });
    return call<GameSnapshot>("choose", { gameId, choice });
  }
  programMove(gameId: number) {
    return call<GameSnapshot>("program_move", { gameId });
  }
  concede(gameId: number, revision?: number) {
    if (roomId(gameId)) return room<GameSnapshot>("concede", { id: gameId, revision });
    return call<GameSnapshot>("concede", { gameId });
  }
  closeGame(gameId: number) {
    if (roomId(gameId)) return room<void>("close", { id: gameId });
    return call<void>("close_game", { gameId });
  }
  checkpoint(gameId: number, key: string) {
    return call<SaveInfo>("checkpoint", { gameId, key });
  }
  rewind(gameId: number, key: string) {
    return call<GameSnapshot>("rewind", { gameId, key });
  }
  saveRecovery(gameId: number) {
    return call<SaveInfo>("save_recovery", { gameId });
  }
  saveGame(gameId: number) {
    return call<SaveInfo>("save_game", { gameId });
  }
  listSaves() {
    return call<SaveInfo[]>("list_saves");
  }
  deleteSave(saveId: string) {
    return call<void>("delete_save", { saveId });
  }
  loadGame(saveId: string) {
    return call<GameSnapshot>("load_game", { saveId });
  }
  exportReplay(gameId: number, dest?: string | null) {
    return call<string>("export_replay", { gameId, dest: dest ?? null });
  }
  onlineHistory(before?: string) {
    return room<OnlineHistoryEntry[]>("history", { before: before ?? null });
  }
  downloadReplay(code: string, dest: string) {
    return room<void>("download", { code, dest });
  }
  listReplays() {
    return call<ReplayListing[]>("list_replays");
  }
  openReplay(source: ReplaySource) {
    return call<ReplayInfo>("open_replay", { source });
  }
  replayFrame(replayId: number, step: number, seat: number) {
    if (roomId(replayId)) return room<ReplayFrame>("frame", { id: replayId, step });
    return call<ReplayFrame>("replay_frame", { replayId, step, seat });
  }
  closeReplay(replayId: number) {
    if (roomId(replayId)) return Promise.resolve();
    return call<void>("close_replay", { replayId });
  }
  cardArt(packId: string, folder: string, cardId: string) {
    return call<string | null>("card_art", { packId, folder, cardId });
  }
}
