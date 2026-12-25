import type {
  Choice, FinalZones,
  HubCommands,
  HubUpdate,
  GameSnapshot,
  PackInfo,
  PackSource,
  PrivatePackListing,
  ReplayFrame,
  ReplayInfo,
  ReplayListing,
  ReplaySource,
  OpponentsPage, HeadToHead, SessionAction, SessionView, RoomManifest, RoomAdmission, RoomGame, RoomDeck, RoomStatus, RoomTimer, OnlineHistoryEntry,
  SaveInfo,
  StartRequest,
} from "./types.ts";

/**
 * Everything the interface may ask of the engine. The interface never decides legality: it only
 * shows `observation.view.legal_choices` and sends one of them back. Backends:
 * - `TauriClient`: the native engine, in-process through Tauri commands (the real app);
 * - `FakeClient`: a small in-memory game for tests and for running the interface in a browser.
 */
export interface EngineClient extends Partial<HubCommands> {
  /** Load a pack from the included game or a folder; returns its public catalog and rules names. */
  loadPack(source: PackSource): Promise<PackInfo>;
  readonly bundledSources?: PackSource[];
  /** Private packs the app found in its private pack folders (empty when there are none). */
  listPrivatePacks(): Promise<PrivatePackListing[]>;
  packInfo(packId: string, packVersion?: string, handoverId?: number): Promise<PackInfo>;
  /** Start a game. The human gets only its own observation; the seed is private until the end. */
  startGame(request: StartRequest): Promise<GameSnapshot>;
  connectProgram?(pack: string, deck: RoomDeck, format?: string, rewindLimit?: number | null): Promise<RoomAdmission>;
  programDecks?(program: string, manifest: RoomManifest, beta: boolean): Promise<import("./types.ts").ProgramDeck[]>;
  registeredPrograms?(beta?: boolean): Promise<string[]>;
  onlinePrograms?(beta?: boolean): Promise<string[]>;
  previewRoom?(address: string, code: string): Promise<import("./types.ts").RoomPreview>;
  rewindRoom?(id: number, op: import("./types.ts").RewindAction): Promise<void>;
  flushLeaves?(): void;
  restoreRoom?(): Promise<(RoomAdmission & { status: RoomStatus }) | { unavailable: number; error: string } | null>;
  enterRoom?(address: string, pack: string, deck: RoomDeck, code?: string, hasProgramSeat?: boolean, selection?: RoomGame, rewind?: boolean, sessionName?: string, rewindLimit?: number | null, reviewedTimer?: RoomTimer): Promise<RoomAdmission>;
  editSession?(id: number, generation: number, setup: import("./types.ts").SessionSetup, beta: boolean, deck: RoomDeck): Promise<RoomAdmission>;
  newSession?(id: number, deck: RoomDeck, name?: string): Promise<RoomAdmission>;
  sessionRead?(id: number, beta: boolean, known?: number): Promise<SessionView>;
  sessionAct?(id: number, change: SessionAction, beta: boolean, manifest?: RoomManifest): Promise<void>;
  sessionNext?(id: number, next: string, beta: boolean, manifest: RoomManifest): Promise<RoomAdmission>;
  sessionCatalog?(pack: string, beta: boolean): Promise<RoomManifest[]>;
  stayLobby?(id: number): Promise<RoomStatus>;
  leaveLobby?(id: number): Promise<void>;
  abandonRoom?(id: number, revision: number): Promise<GameSnapshot | void>;
  sendRoomMessage?(id: number, messageId: number, text: string, name?: string): Promise<void>;
  roomStatus?(id: number): Promise<RoomStatus>;
  roomWait?(id: number): Promise<{ board?: GameSnapshot; lobby?: RoomStatus } | null>;
  readyRoom?(id: number, generation: number, program?: string): Promise<RoomStatus>;
  openFinishedReplay?(id: number): Promise<ReplayInfo | null>;
  finishedReplayCards?(id: number): Promise<{ cards: FinalZones[] | null } | null>;
  openRoomRecord?(id: number): Promise<number | null>;
  roomRecordFrame?(id: number, step: number, seat: number): Promise<ReplayFrame>;
  configureRoom?(id: number, generation: number, deck: RoomDeck, timer: RoomTimer): Promise<RoomStatus>;
  rematchRoom?(id: number): Promise<RoomAdmission>;
  roomPosition?(gameId: number): Promise<GameSnapshot | null>;
  snapshot(gameId: number): Promise<GameSnapshot>;
  /** The human makes one of the legal choices. */
  choose(gameId: number, choice: Choice, revision?: number): Promise<GameSnapshot>;
  chooseHub?(gameId: number, choice: Choice): Promise<HubUpdate>;
  /** Run exactly one program move (random legal choice, on the engine side). */
  programMove(gameId: number): Promise<GameSnapshot>;
  concede(gameId: number, revision?: number): Promise<GameSnapshot>;
  finishLocalRound?(gameId: number, previous: boolean): Promise<FinalZones[]>;
  closeGame(gameId: number): Promise<void>;
  /** Save an unfinished game in the app's own folder. */
  checkpoint?(gameId: number, key: string): Promise<SaveInfo>;
  rewind?(gameId: number, key: string): Promise<GameSnapshot>;
  saveGame(gameId: number): Promise<SaveInfo>;
  /** Optional native crash recovery. The page gets an opaque id, never referee state. */
  saveRecovery?(gameId: number): Promise<SaveInfo>;
  listSaves(): Promise<SaveInfo[]>;
  deleteSave(saveId: string): Promise<void>;
  loadGame(saveId: string): Promise<GameSnapshot>;
  loadHub?(saveId: string): Promise<HubUpdate>;
  /** Write the replay of a finished game; returns the file path. Refused while the game runs. */
  exportReplay(gameId: number, dest?: string | null): Promise<string>;
  onlineHistory?(before?: string): Promise<OnlineHistoryEntry[]>;
  opponents?(pack: string, before?: string): Promise<OpponentsPage>;
  headToHead?(pack: string, opponent: string, before?: string): Promise<HeadToHead>;
  watchHistory?(code: string, beta: boolean): Promise<ReplayInfo>;
  downloadReplay?(code: string, dest: string, beta?: boolean): Promise<void>;
  listReplays(): Promise<ReplayListing[]>;
  openReplay(source: ReplaySource): Promise<ReplayInfo>;
  /** The table after `step` choices as `seat` saw it. */
  replayFrame(replayId: number, step: number, seat: number): Promise<ReplayFrame>;
  closeReplay(replayId: number): Promise<void>;
  /** Local art from the player's own folder (only for packs that ask for it); a data URL or null. */
  cardArt(packId: string, folder: string, cardId: string): Promise<string | null>;
  /** True when art comes from the server (web), so no art folder setting is needed. */
  readonly serverArt?: boolean;
}
