import { leaveSeat, lostSeat, roomFailure, waitForRoomReply } from "../lib/roomUpdates.ts";
import { disarm, interrupted, recoverySlot } from "../lib/recovery.ts";
import { EXTRA_MS, resultAtLimit, trackRound, type RoundResult } from "../lib/round.ts";
import { deepEqual } from "@tanstack/react-router";
import { canPause, type ActionCheckpoint } from "../lib/review.ts";
import { clockAt, defaultTimer, freshClock, restoreClock, saveClock, forgetClock, saveReplayTimes, reviewSave, type MatchClock, type TimerSettings } from "../lib/matchTimer.ts";
import { localId } from "../lib/localId.ts";
import { createStore } from "zustand/vanilla";
import type { Choice, EngineClient, GameSnapshot, Handle, HandOver, HubRequest, HubUpdate, PackInfo, ReplayFrame, StartRequest } from "@tcggym/engine-client";
import type { createProfileStore } from "./profile.ts";
import { matchEntries, type MatchEntry } from "../lib/matchLog.ts";
import { requiredOrder } from "../lib/cardSelection.ts";
import { automaticPromptChoice } from "../lib/choices.ts";
import { localCounter, onlineMoves } from "../lib/onlineMoves.ts";

/** Whether the position on the table can be resumed later: stored (`saved`), being stored (`pending`), the write failed (`failed`)
 * or this host cannot store it (`unavailable`). A finished game or an online room needs none of it. */
export type Autosave = "saved" | "pending" | "failed" | "unavailable";

/** The picks confirmed on the installed app's Start screen, separate from room labels. */
export type AppMatch = { id: string; name: string; packId: string; format?: string; deckId: string };

export interface GameState {
  appMatch?: AppMatch;
  autosave: Autosave;
  /** Leaving would lose progress (the position could not be stored): the table asks before it goes. */
  confirmLeave: boolean;
  /** Leave at once when the position is stored, otherwise raise `confirmLeave` and stay. */
  tryLeave(): Promise<"left" | "asked">;
  abandonSession(): Promise<boolean>;
  dismissLeave(): void;
  /** Make sure the latest position is stored. True when leaving now loses nothing; false when it would lose progress. */
  autosaved(): Promise<boolean>;
  clock: MatchClock | null;
  roundResult: RoundResult | null;
  recovered: boolean;
  recover(): Promise<boolean>;
  paused: boolean;
  allowUndo: boolean;
  undoAt: number | null;
  historyLength: number;
  review: (Pick<ActionCheckpoint, "snapshot" | "clock" | "logLength"> & { index: number }) | null;
  seek(index: number): void;
  returnLive(): void;
  recovering: boolean;
  pause(): void;
  continuePlay(): void;
  undoAction(): Promise<void>;
  pack: PackInfo | null;
  snapshot: GameSnapshot | null;
  handover: HandOver | null;
  log: MatchEntry[];
  mutedRoom?: number;
  busy: boolean;
  error: string | null;
  replayFile: string | null;
  replayId: string | null;
  savedAs: string | null;
  start(request: StartRequest): Promise<boolean>;
  openRoom(snapshot: GameSnapshot, board?: PackInfo, appMatch?: AppMatch): Promise<boolean>;
  pollRoom(pushed?: GameSnapshot): Promise<void>;
  visibleFrames(): ReplayFrame[];
  startHub(request: HubRequest, selected?: TimerSettings): Promise<boolean>;
  resume(saveId: string): Promise<boolean>;
  revealSeat(): Promise<void>;
  choose(choice: Choice, restedCards?: readonly Handle[], remainingOrder?: readonly Handle[]): Promise<void>;
  /** Give several pool cards (e.g. DON!!) to one unit in one action: `first` now, then one attach per entry of `then` (the state of the card wanted), in sequence. */
  chooseAttachRun(first: Extract<Choice, { type: "attach" }>, then: readonly PoolCardState[]): Promise<void>;
  concede(): Promise<void>;
  save(): Promise<boolean>;
  exportReplay(dest?: string | null): Promise<string | null>;
  rematch(): Promise<boolean>;
  leave(): Promise<void>;
  reconnect(): Promise<void>;
  clearError(): void;
}

/** What makes one pool card (a DON!!) different from another: its card and whether it is rested. Identical ones are interchangeable. */
export interface PoolCardState { id: string; rested: boolean }

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));
const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const gameId = (state: GameState) => state.handover?.game_id ?? state.snapshot?.game_id;
const replayIdFor = (path: string) => path.split(/[/\\]/).at(-1)!.replace(/\.replay\.json$/, "");

/** Program pacing reads settings on every move. A seat handover drops the previous observation and log. */
export function createGameStore(client: EngineClient, delay: () => number, animMs: () => number = () => 0, profile?: ReturnType<typeof createProfileStore>,
  timer: () => TimerSettings = () => defaultTimer, undoEnabled: () => boolean = () => false,
  selectPack?: (packId: string) => void) {
  return createStore<GameState>((write, get, api) => {
    let deadline: ReturnType<typeof setTimeout> | undefined;
    let lastBoundary: GameSnapshot | null = null;
    // The desktop clock can end a game before the engine has an archive.
    // Keep only positions already shown, also useful if a room replay expires.
    const seen: { observation: GameSnapshot["observation"]; logLength: number; revision?: number }[] = [];
    let saveSlot: string | null = null;
    // Settle the old interval atomically with each change in input ownership.
    // Requests, automatic choices and program pacing belong to neither seat.
    const set = (patch: Partial<GameState> | ((s: GameState) => Partial<GameState>), stamp?: Pick<MatchClock, "steps"> | null) => write(state => {
      const change = typeof patch === "function" ? patch(state) : patch;
      if (!state.clock || "clock" in change || !("snapshot" in change || "busy" in change || "paused" in change)) return change;
      const snap = "snapshot" in change ? change.snapshot : state.snapshot;
      const busy = change.busy ?? state.busy;
      // Passing the laptop consumes shared round time but neither player's
      // decision time. No hidden seat is exposed to adjudicate the clock.
      const passing = "handover" in change ? change.handover : state.handover;
      const running = !(change.paused ?? state.paused) && (snap ?
        snap.status !== "over" && (busy || snap.status !== "waiting-for-opponent") :
        !!passing && state.clock.settings.mode === "tournament");
      const seat = snap?.status === "your-move" && !busy ? snap.human_seat : null;
      const clock = { ...clockAt(state.clock, performance.now(), running, seat), ...stamp };
      return { ...change, clock: trackRound(clock, state.pack, snap) };
    });
    // Two boundary alarms per round. They outlive the table screen and are
    // rescheduled from elapsed time on pause, undo or save restoration.
    api.subscribe(({ clock, busy }, previous) => {
      if (clock === previous.clock && busy === previous.busy) return;
      clearTimeout(deadline);
      if (!clock?.round || clock.since === null || busy || !get().snapshot) return;
      const main = clock.settings.roundMinutes * 60000;
      const until = main + (clock.round.zero === null ? 0 : EXTRA_MS) - clock.elapsed;
      if (until <= 0 && clock.round.zero !== null && (get().snapshot?.observation.pending.length || get().snapshot?.observation.view.prompt)) return;
      deadline = setTimeout(() => {
        if (get().clock !== clock) return;
        if (!roundDone()) set({ busy: false });
      }, Math.max(1, Math.ceil(until)));
    });
    let run = 0;
    let readNumber = 0;
    const recovery = recoverySlot(client, () => {
      const { snapshot, handover, clock, allowUndo } = get();
      return { snapshot: snapshot ?? handover, clock, allowUndo };
    }, error => set({ error }), (autosave, update) => {
      if ((get().snapshot ?? get().handover) === update) set({ autosave });
    });
    // Every game is stored after each action, so a resumed table continues from the latest position.
    async function protect() {
      const { snapshot, handover } = get();
      const board = snapshot ?? handover;
      if (!board || snapshot?.status === "over" || (snapshot && !snapshot.hub)) return;
      await recovery.persist(board);
    }
    const autosaveFor = (update: HubUpdate): Autosave => {
      if (!("handover" in update) && (update.online || update.status === "over")) return "saved";
      if (!client.saveRecovery || (!("handover" in update) && !update.hub)) return "unavailable";
      return "pending";
    };
    const history: ActionCheckpoint[] = [];
    const clearHistory = () => {
      history.length = 0;
      return { historyLength: 0, review: null, undoAt: null };
    };

    // Called only at the two player entry points. A response, search pick or
    // counter is a player choice too. Never checkpoint the program or a sub-step.
    async function checkpointAction(s: GameSnapshot, token: number) {
      const { clock, log } = get();
      if (!clock) return;
      const frozen = clockAt(clock, performance.now());
      try {
        const key = localId();
        const info = client.checkpoint ? await client.checkpoint(s.game_id, key) : await client.saveGame(s.game_id);
        if (token !== run) return;
        saveSlot = info.id;
        saveClock(info.id, s.pack_id, frozen, true);
        // Only publish a point after the first move in this input succeeds.
        return { id: info.id, key, snapshot: s, clock: frozen, logLength: log.length };
      } catch (e) {
        // Saving is optional. A failed save should not block a legal move.
        if (token !== run) return;
        set({ error: "Undo unavailable for this action. " + msg(e) });
      }
    }

    function record(point?: ActionCheckpoint) {
      if (!point) return;
      history.push(point);
      set({ undoAt: point.clock.elapsed, historyLength: history.length });
    }

    let replayPending: Promise<string | null> | null = null;

    const show = (update: HubUpdate, step = true) => {
      // Keep the last visible board when the host bundles the next turn's
      // automatic draw with the end of the final turn. Never cross viewers.
      const prior = get().snapshot;
      lastBoundary = prior && !("handover" in update) && prior.human_seat === update.human_seat &&
        prior.observation.view.turn < update.observation.view.turn ? prior : null;
      const { clock, pack } = get();
      const elapsed = clock && pack?.life_tiebreaks ? Math.floor(clockAt(clock, performance.now()).elapsed) : null;
      const stamp = step && clock && elapsed !== null ? { steps: [...clock.steps, elapsed] } : null;
      if ("handover" in update) {
        set({ handover: update, snapshot: null, log: [], autosave: autosaveFor(update) }, stamp);
      } else {
        set(s => {
          // Room reads include the entire log for this seat, even
          // after a reconnect or a poll that skipped several decisions.
          if (update.online) {
            const moves = step && pack?.game === "onepiece" ? onlineMoves(pack, s.snapshot, update) : undefined;
            const snapshot = moves || (pack?.game === "onepiece" && update.moves) ? { ...update, moves } : update;
            return { snapshot, handover: null, log: update.log, autosave: "saved" as const };
          }
          const entries = matchEntries(s.pack, s.snapshot, update);
          const visible = elapsed === null ? entries : entries.map(entry => ({ ...entry, elapsed }));
          const snapshot = step && pack?.game === "onepiece" ? localCounter(pack, s.snapshot, update) : update;
          return { snapshot, handover: null, log: [...s.log, ...visible], autosave: autosaveFor(update),
            ...(update.status === "over" && { paused: false, ...clearHistory() }) };
        }, stamp);
        if (update.online || clock?.settings.mode === "tournament") {
          seen.push({ observation: update.observation, logLength: get().log.length, revision: update.online?.revision });
        }
      }
    };

    function persistReplay(s: GameSnapshot): Promise<string | null> {
      if (get().replayId) return Promise.resolve(get().replayId);
      if (replayPending) return replayPending;
      const token = run;
      const times = get().clock?.steps;
      const task = client.exportReplay(s.game_id).then((path) => {
        const id = replayIdFor(path);
        if (times?.length) saveReplayTimes(id, s.pack_id, times);
        if (s.hub) profile?.getState().attachReplay(s.hub.match_id, id);
        if (token === run) set({ replayId: id, replayFile: path, error: null });
        return id;
      }, (error: unknown) => {
        if (token === run) set({ error: msg(error) });
        return null;
      });
      replayPending = task;
      void task.finally(() => {
        if (replayPending === task) replayPending = null;
      });
      return task;
    }

    async function finish(s: GameSnapshot) {
      const pack = get().pack;
      const recoveryId = recovery.stop();
      if (recoveryId) forgetClock(recoveryId);
      if (!s.hub || !s.outcome || !pack) return;
      if (saveSlot) forgetClock(saveSlot);
      saveSlot = null;
      const { winner } = s.outcome;
      const score = winner === null ? 0.5 : Number(winner === s.human_seat);
      profile?.getState().finish({
        id: s.hub.match_id, rulesVersion: s.hub.rules_version ?? pack.pack_version, format: s.hub.format, game: pack.game, packId: pack.pack_id, date: Date.now(), mode: s.hub.mode, level: s.hub.level,
        leaders: s.leaders ?? [], score, humanSeat: s.human_seat, firstSeat: s.observation.first_seat,
        result: winner === null ? "Draw" : s.hub.mode === "friend" ? `Player ${winner + 1} wins` : score === 1 ? "Win" : "Loss",
      });
      await persistReplay(s);
    }

    // A time ruling is a desktop result. Keep it separate from a concession.
    function roundDone() {
      const { clock, snapshot: s, pack, paused, roundResult } = get();
      if (roundResult) return true;
      if (!clock?.round || !s || paused || !pack || s.status === "over") return false;
      const frozen = trackRound(clockAt(clock, performance.now()), pack, s);
      const result = resultAtLimit(frozen, s);
      if (!result) return false;
      const token = ++run;
      const winner = result.winner;
      const score = winner === null ? 0.5 : Number(winner === s.human_seat);
      const title = winner === null ? "Draw" : s.hub?.mode === "friend" ? "Player " + (winner + 1) + " wins" : score ? "Win" : "Loss";
      if (s.hub) profile?.getState().finish({
        id: s.hub.match_id, rulesVersion: s.hub.rules_version ?? pack.pack_version, format: s.hub.format, game: pack.game, packId: pack.pack_id, date: Date.now(), mode: s.hub.mode,
        level: s.hub.level, leaders: s.leaders ?? [], score, result: title, humanSeat: s.human_seat, firstSeat: s.observation.first_seat,
      });
      const slot = saveSlot;
      const recoveryId = recovery.stop();
      saveSlot = null;
      const board = frozen.round?.crossedLimit && lastBoundary ? lastBoundary : s;
      const view = board.observation.view;
      const turn = Math.min(view.turn, frozen.round!.zero! + 3);
      const snapshot: GameSnapshot = { ...board, status: "over", moves: [], observation: { ...board.observation,
        pending: [], view: { ...view, turn, prompt: null, decision_maker: null, legal_choices: [] } } };
      // Drop an automatic draw beyond the time limit and freeze the final frame.
      if (board !== s) seen.pop();
      seen.pop();
      seen.push({ observation: snapshot.observation, logLength: get().log.length + 1 });
      const entry = { text: result.cutoff + ". " + title + " · " + result.reason, seat: winner ?? s.human_seat, elapsed: Math.floor(frozen.elapsed) };
      set({ roundResult: result, clock: frozen, snapshot, log: [...get().log, entry], busy: true, ...clearHistory(), savedAs: null });
      const release = async () => {
        try {
          const collect = s.hub && !s.online && pack.life_tiebreaks && client.finishLocalRound;
          if (!collect) await client.closeGame(s.game_id);
          const ids = new Set([slot, recoveryId].filter((id): id is string => !!id));
          // On a timeout the referee never sees a final move. Retire the
          // matching local manual slot too, including after a crash restore.
          if (recoveryId?.startsWith("auto-hub-")) ids.add(recoveryId.slice("auto-".length));
          if (ids.size) {
            const existing = await client.listSaves();
            for (const id of ids) {
              if (existing.some(row => row.id === id)) await client.deleteSave(id);
              forgetClock(id);
            }
          }
          if (collect) {
            const final_zones = await client.finishLocalRound!(s.game_id, board !== s);
            if (token === run) set({ snapshot: { ...snapshot, final_zones } });
          }
        } catch (error) {
          await client.closeGame(s.game_id).catch(() => undefined);
          if (token === run) set({ error: "Match ended. Could not complete the final review. " + msg(error) });
        } finally {
          if (token === run) set({ busy: false });
        }
        return null;
      };
      replayPending = release();
      return true;
    }

    let submitted: { id: number; revision: number } | undefined;
    const submit = (s: GameSnapshot, choice: Choice) => {
      if (s.online) submitted = { id: s.game_id, revision: s.online.revision };
      return s.hub && client.chooseHub ? client.chooseHub(s.game_id, choice)
        : s.online ? client.choose(s.game_id, choice, s.online.revision) : client.choose(s.game_id, choice);
    };

    async function refreshAfterFailure(id: number, token: number) {
      try {
        const latest = await client.snapshot(id);
        const current = get().snapshot;
        if (token === run && current?.game_id === id && latest.online &&
          latest.online.revision >= (current.online?.revision ?? 0)) show(latest, false);
      } catch {
        // The existing reconnect action can retry this read, never the gesture.
      }
    }

    async function advance(token: number) {
      set({ busy: true });
      try {
        while (token === run) {
          if (client.saveRecovery) await protect();
          if (token !== run) return;
          const s = get().snapshot;
          if (!s || s.online?.take_back?.pending) break;
          if (s.status === "over") {
            await finish(s);
            break;
          }
          if (get().paused) break;
          if (roundDone()) return;
          if (s.status === "your-move") {
            // Submit through the normal path so the referee records each automatic choice.
            const choice = automaticPromptChoice(s.observation.view, s.observation.pending, get().pack);
            if (!choice || (s.online && submitted?.id === s.game_id && submitted.revision === s.online.revision)) break;
            const update = await submit(s, choice);
            if (token === run) show(update);
            continue;
          }
          if (s.online || s.status !== "waiting-for-opponent") break;
          await sleep(Math.max(delay(), s.moves?.length ? animMs() : 0));
          if (token !== run) return;
          if (get().paused) break;
          if (roundDone()) return;
          const clock = get().clock;
          if (clock) set({ clock: clockAt(clock, performance.now(), true, s.observation.view.decision_maker ?? 1 - s.human_seat) });
          const update = await client.programMove(s.game_id);
          if (token === run) show(update);
        }
      } catch (e) {
        if (token === run) set({ error: msg(e) });
      }
      if (token === run) set({ busy: false });
    }

    async function begin(open: () => Promise<HubUpdate>, saveId?: string, selected?: TimerSettings, recover = false, board?: PackInfo, appMatch?: AppMatch): Promise<boolean> {
      if (get().busy) return false;
      // Direct starts and save loads share the same table as an online match.
      const current = get().snapshot;
      if (current?.online && current.status !== "over") return false;
      const old = gameId(get());
      const previousReplay = replayPending;
      const token = ++run;
      set({ busy: true, error: null });
      try {
        await previousReplay;
        // A previous completed game can stay open until this one has loaded successfully.
        const snap = await open();
        if (token !== run) {
          await client.closeGame(snap.game_id).catch(() => undefined);
          return false;
        }
        let pack: PackInfo;
        try {
          pack = board ?? ("handover" in snap ? await client.packInfo(snap.pack_id, undefined, snap.game_id) : await client.packInfo(snap.pack_id, snap.observation.pack_version));
        } catch (e) {
          await client.closeGame(snap.game_id).catch(() => undefined);
          throw e;
        }
        if (token !== run) {
          await client.closeGame(snap.game_id).catch(() => undefined);
          return false;
        }
        if (old !== undefined) await client.closeGame(old).catch(() => undefined);
        if (token !== run) {
          await client.closeGame(snap.game_id).catch(() => undefined);
          return false;
        }
        replayPending = null;
        seen.length = 0;
        lastBoundary = null;
        recovery.stop();
        saveSlot = saveId ?? null;
        selectPack?.(pack.pack_id);
        const clock = "online" in snap && snap.online ? null : saveId ? restoreClock(saveId, pack.pack_id, timer()) : freshClock(selected ?? timer());
        const prior = saveId ? reviewSave(saveId, pack.pack_id) : null;
        const allowUndo = !("handover" in snap) && canPause(snap) && pack.game === "onepiece" &&
          pack.players === 2 && (saveId ? !!prior : undoEnabled());
        const recovered = recover && !("handover" in snap) && canPause(snap) &&
          pack.game === "onepiece" && !!pack.layout && pack.players === 2;
        set({ pack, clock, allowUndo, appMatch, roundResult: null, recovered, paused: recovered, ...clearHistory(), recovering: false, handover: null, snapshot: null, log: [], replayFile: null, replayId: null, savedAs: null });
        show(snap, false);
        if (recover && saveId) {
          recovery.restored(saveId, snap);
          if (saveId.startsWith("auto-hub-")) set({ autosave: "saved" });
        }
        void advance(token);
        return true;
      } catch (e) {
        if (token === run) set({ busy: false, error: msg(e) });
        return false;
      }
    }

    return {
      autosave: "saved", confirmLeave: false,
      async abandonSession() {
        const { snapshot } = get();
        if (!snapshot?.online || snapshot.status === "over") return false;
        const token = ++run;
        set({ busy: true, confirmLeave: false });
        if (!lostSeat(get().error)) await leaveSeat(client.abandonRoom?.(snapshot.game_id, snapshot.online.revision));
        if (token !== run) return false;
        void get().leave();
        return true;
      },
      async tryLeave() {
        const s = get().snapshot;
        if (s?.online?.session_id && s.status !== "over") {
          set({ confirmLeave: true });
          return "asked";
        }
        if (s?.online && s.status !== "over") {
          await get().abandonSession();
          return "left";
        }
        if (await get().autosaved()) {
          await get().leave();
          return "left";
        }
        set({ confirmLeave: true });
        return "asked";
      },
      dismissLeave: () => set({ confirmLeave: false }),
      async autosaved() {
        const { snapshot, handover, roundResult, autosave } = get();
        const board = snapshot ?? handover;
        if (!board || roundResult || (snapshot && (snapshot.online || snapshot.status === "over")) || autosave === "saved") return true;
        if (!client.saveRecovery || (snapshot && !snapshot.hub)) return false;
        await recovery.persist(board);
        return get().autosave === "saved";
      },
      roundResult: null, recovered: false, paused: false, allowUndo: false, historyLength: 0, review: null, undoAt: null, recovering: false,
      pack: null, clock: null, snapshot: null, handover: null, log: [], busy: false, error: null,
      replayFile: null, replayId: null, savedAs: null,
      start: (request) => begin(() => client.startGame(request)),
      startHub: (request, selected) => begin(() => client.startHub ? client.startHub(request) : client.startGame(request), undefined, selected),
      resume: (id) => begin(() => (id.startsWith("hub-") || id.startsWith("auto-hub-")) && client.loadHub
        ? client.loadHub(id) : client.loadGame(id), id, undefined, id === interrupted()),
      async recover() {
        const id = interrupted();
        if (!id || !client.saveRecovery || !client.loadHub || get().busy || gameId(get()) !== undefined) return false;
        return begin(async () => {
          // An interrupted final move can already have retired its file.
          if (!(await client.listSaves()).some(s => s.id === id)) {
            disarm(id);
            throw new Error("No unfinished match was found. Your other saved games are still available.");
          }
          return client.loadHub!(id);
        }, id, undefined, true);
      },
      openRoom: (snapshot, board, appMatch) => begin(async () => snapshot, undefined, undefined, false, board, appMatch),
      visibleFrames() {
        const { snapshot, log } = get();
        if (snapshot?.status !== "over") return [];
        const viewer = snapshot.observation.view.viewer;
        const positions = seen.filter(frame => frame.observation.view.viewer === viewer);
        return positions.map(({ observation, logLength, revision }, step) => ({
          replay_id: snapshot.game_id, step, total_steps: positions.length - 1, observation,
          get log() { return snapshot.hub?.mode === "friend" ? [] : log.slice(0, logLength); },
          // A session replay can skip room revisions. Use the original
          // seat cursor for chat, not the index in this shorter replay.
          ...(revision !== undefined && { messages: snapshot.online?.messages?.filter(m => m.revision <= revision) ?? [] }),
          ...(step === positions.length - 1 && { post_game_reveal: snapshot.post_game_reveal, final_zones: snapshot.final_zones }),
        }));
      },
      async pollRoom(pushed) {
        const { snapshot: s, busy, error } = get();
        // An incoming proposal can win the race with a gesture. Keep polling
        // so the answer and clock are reachable without a manual reconnect.
        if (!s?.online || busy || s.status === "over") return;
        const proposalRace = s.online.rewind && (s.online.take_back?.pending || error?.startsWith("Room full or position changed"));
        if (lostSeat(error) || (error && !proposalRace)) return;
        const token = run;
        const read = ++readNumber;
        try {
          const latest = pushed?.game_id === s.game_id ? pushed : await client.snapshot(s.game_id);
          // A poll may race a gesture. Never apply its reply to a newer board.
          if (read !== readNumber || run !== token || get().busy || get().snapshot !== s || !latest.online ||
              latest.online.revision < s.online.revision) return;
          if (error && proposalRace) set({ error: null });
          if (latest.online.revision === s.online.revision && latest.status !== "over") {
            // Keep the current view object so a clock or chat poll cannot clear a
            // confirmation or change the target of an in-progress gesture.
            // An unchanged checkpoint keeps its arrival time for the timer.
            // A missed status read can also leave the log one poll behind.
            if (latest.online.clock && (!deepEqual(latest.online, s.online) || !deepEqual(latest.log, s.log))) {
              const frame = seen.at(-1);
              if (frame?.observation === s.observation) frame.logLength = latest.log.length;
              set({ snapshot: { ...s, online: latest.online, log: latest.log }, log: latest.log });
              if (s.online.take_back?.pending && !latest.online.take_back?.pending &&
                  latest.status === "your-move" && automaticPromptChoice(latest.observation.view, latest.observation.pending, get().pack)) {
                await advance(token);
              }
            }
            return;
          }
          show(latest);
          await advance(token);
        } catch (e) {
          if (read === readNumber && run === token && !get().busy && get().snapshot === s) set({ error: msg(e) });
        }
      },
      pause() {
        const { snapshot, paused } = get();
        if (snapshot && canPause(snapshot) && !paused && (get().busy || !roundDone())) {
          set({ paused: true });
          recovery.refresh();
        }
      },
      continuePlay() {
        const { snapshot, paused, busy, recovering } = get();
        if (!paused || busy || recovering || !snapshot || get().review) return;
        set({ paused: false, recovered: false });
        void advance(run);
      },
      seek(index) {
        const { busy, recovering, allowUndo, snapshot, paused, review, log, clock } = get();
        if (!allowUndo || recovering || !snapshot || !canPause(snapshot) || !clock ||
          (busy && (review || snapshot.status !== "waiting-for-opponent")) ||
          !Number.isInteger(index) || index < 0 || index > history.length || (!paused && !busy && roundDone())) return;
        if (index === history.length && !review) return;
        const point = history[index] ?? { snapshot, clock, logLength: log.length };
        set({ paused: true, review: { snapshot: point.snapshot, clock: point.clock, logLength: point.logLength, index }, error: null });
      },
      returnLive() {
        if (!get().review || get().busy || get().recovering) return;
        set({ review: null, error: null });
        get().continuePlay();
      },
      async undoAction() {
        const { paused, allowUndo, busy, snapshot, log, recovering, review } = get();
        const index = review?.index ?? history.length - 1;
        const target = history[index];
        if (!paused || !allowUndo || busy || !snapshot || !canPause(snapshot) || !target) return;
        const token = ++run;
        set({ busy: true, error: null });
        try {
          let restored: HubUpdate;
          if (client.rewind && target.key) {
            restored = await client.rewind(snapshot.game_id, target.key);
          } else {
            if (!client.loadHub) throw new Error("This host cannot restore a match.");
            if (!recovering) {
              const saves = await client.listSaves();
              if (token !== run) return;
              if (!saves.some(save => save.id === target.id && save.pack_id === snapshot.pack_id &&
                  save.turn === target.snapshot.observation.view.turn))
                throw new Error("The autosave is missing. Resume to keep playing.");
              set({ recovering: true });
            }
            await client.closeGame(snapshot.game_id);
            if (token !== run) return;
            restored = await client.loadHub(target.id);
          }
          if (token !== run) { await client.closeGame(restored.game_id); return; }
          if ("handover" in restored || restored.hub?.match_id !== snapshot.hub?.match_id ||
              restored.pack_id !== snapshot.pack_id || restored.human_seat !== snapshot.human_seat ||
              restored.status !== "your-move" || restored.hub?.mode !== "program" ||
              !deepEqual(restored.observation.view, target.snapshot.observation.view)) {
            set({ recovering: true });
            if (!client.rewind || !target.key) await client.closeGame(restored.game_id);
            throw new Error("Could not verify the restored position.");
          }
          const last = seen.findIndex(frame => frame.observation === target.snapshot.observation);
          if (last >= 0) seen.length = last + 1;
          history.length = index;
          lastBoundary = null;
          saveSlot = target.id;
          saveClock(target.id, restored.pack_id, target.clock, true);
          set({ snapshot: restored, log: log.slice(0, target.logLength), paused: false, recovering: false,
            clock: clockAt(target.clock, performance.now(), true, restored.human_seat),
            review: null, historyLength: history.length, undoAt: history.at(-1)?.clock.elapsed ?? null,
            savedAs: null, autosave: client.saveRecovery ? "pending" : "unavailable", busy: !!client.saveRecovery, error: null });
          if (client.saveRecovery) {
            await protect();
            if (token === run) set({ busy: false });
          }
        } catch (e) {
          if (token === run) set({ busy: false, error: msg(e) });
        }
      },
      async revealSeat() {
        const s = get().handover;
        if (!s || get().busy || !client.revealSeat) return;
        const token = run;
        set({ busy: true, error: null });
        try {
          const snap = await client.revealSeat(s.game_id);
          if (token !== run) return;
          show(snap, false);
          await advance(token);
        } catch (e) {
          if (token === run) set({ error: msg(e) });
        }
        if (token === run) set({ busy: false });
      },
      async choose(choice, restedCards, remainingOrder) {
        const s = get().snapshot;
        if (!s || s.online?.take_back?.pending || get().paused || get().busy || s.status !== "your-move" || roundDone()) return;
        const initial = s.observation.view;
        if (remainingOrder) {
          const offered = requiredOrder(initial);
          if (get().pack?.game !== "onepiece" || !offered || choice.type !== "select") return;
          const arranged = new Set([choice.card, ...remainingOrder]);
          if (remainingOrder.length + 1 !== offered.length || arranged.size !== offered.length ||
              !offered.every(card => arranged.has(card))) return;
        }
        const token = run;
        set({ busy: true, error: null });
        try {
          const gift = restedCards && s.observation.view.prompt?.give_rested;
          const point = get().allowUndo ? await checkpointAction(s, token) : undefined;
          if (token !== run || roundDone()) return;
          let update = await submit(s, choice);
          if (token !== run) return;
          record(point);
          show(update);
          if (remainingOrder) {
            for (const [index, card] of remainingOrder.entries()) {
              if (roundDone() || get().paused || "handover" in update || update.status !== "your-move" ||
                  update.online?.take_back?.pending) break;
              const next = update.observation.view;
              const offered = requiredOrder(next);
              // Auto-resolution can consume the last card. A new question may
              // follow immediately, so match the exact expected remaining set.
              const expected = remainingOrder.slice(index);
              if (next.viewer !== initial.viewer || next.turn !== initial.turn ||
                  next.prompt?.purpose !== initial.prompt?.purpose ||
                  offered?.length !== expected.length || !offered.every(handle => expected.includes(handle))) break;
              update = await submit(update, { type: "select", card });
              if (token !== run) return;
              show(update);
            }
          }
          if (gift && restedCards) {
            for (const card of restedCards) {
              if ("handover" in update || update.status !== "your-move") break;
              const { prompt, legal_choices } = update.observation.view;
              const pick = prompt?.give_rested;
              if (!pick || pick.max !== undefined || pick.target !== gift.target) break;
              const next = legal_choices.find((c) => c.type === "select" && c.card === card);
              if (!next || !pick.cards.includes(card)) break;
              update = await submit(update, next);
              if (token !== run) return;
              show(update);
            }
          }
          void advance(token);
        } catch (e) {
          if (token === run && s.online) await refreshAfterFailure(s.game_id, token);
          if (token === run) set({ busy: false, error: msg(e) });
        }
      },
      async chooseAttachRun(first, then) {
        const s = get().snapshot;
        if (!s || s.online?.take_back?.pending || get().paused || get().busy || s.status !== "your-move" || roundDone()) return;
        const token = run;
        const poolName = get().pack?.attach?.pool;
        set({ busy: true, error: null });
        let update: HubUpdate = s;
        let given = 0;
        try {
          const point = get().allowUndo ? await checkpointAction(s, token) : undefined;
          if (token !== run || roundDone()) return;
          update = await submit(s, first);
          if (token !== run) return;
          record(point);
          show(update);
          given = 1;
          for (const want of then) {
            // Stop as soon as the game is no longer waiting on this same human main-phase move: the rest were never offered.
            if ("handover" in update || update.status !== "your-move") break;
            const view = update.observation.view;
            if (view.prompt) break;
            const pool = view.players.find((p) => p.seat === view.viewer)?.zones.find((z) => z.name === poolName)?.cards ?? [];
            const next = view.legal_choices.find((c): c is Extract<Choice, { type: "attach" }> => {
              if (c.type !== "attach" || c.target !== first.target) return false;
              const card = pool.find((x) => x.handle === c.card);
              return !!card && card.id === want.id && card.rested === want.rested;
            });
            if (!next) break;
            update = await submit(update, next);
            if (token !== run) return;
            show(update);
            given++;
          }
          void advance(token);
        } catch (e) {
          if (token !== run) return;
          // A move failed part-way: reload the position the server really has, and say how far it got.
          const id = "handover" in update ? undefined : update.game_id;
          if (id !== undefined) await refreshAfterFailure(id, token);
          if (token !== run) return;
          const progress = s.online ? `${given} of ${then.length + 1} confirmed. Check the board before continuing.`
            : `${given} of ${then.length + 1} attached.`;
          set({ busy: false, error: `${msg(e)} (${progress})` });
        }
      },
      async concede() {
        const s = get().snapshot;
        if (!s || get().paused || s.status === "over" || ((s.online || s.hub?.mode === "friend") && get().busy)) return;
        const token = ++run;
        set({ busy: true, error: null });
        try {
          const request = s.online ? client.concede(s.game_id, s.online.revision) : client.concede(s.game_id);
          const update = s.online && !s.online.session_id ? await waitForRoomReply(request, 12000).catch(error => {
            if (!roomFailure(error)) throw error;
            return undefined;
          }) : await request;
          if (token === run && !update) {
            await get().abandonSession();
            return;
          }
          if (token !== run || !update) return;
          show(update, false);
          await finish(update);
        } catch (e) {
          if (token === run && s.online) await refreshAfterFailure(s.game_id, token);
          if (token === run) set({ error: msg(e) });
        }
        if (token === run) set({ busy: false });
      },
      async save() {
        const id = gameId(get());
        if (get().snapshot?.online || id === undefined || get().review || get().busy || get().recovering || get().roundResult) return false;
        const token = run;
        const { clock, pack, allowUndo } = get();
        const frozen = clock && clockAt(clock, performance.now());
        try {
          const info = await client.saveGame(id);
          const saved = !frozen || !pack || saveClock(info.id, pack.pack_id, frozen, allowUndo);
          if (token !== run) return false;
          saveSlot = info.id;
          set({ savedAs: info.id, autosave: "saved", ...clearHistory(), error: saved ? null : "Game saved. Timer storage is full or unavailable." });
          return saved;
        } catch (e) {
          if (token === run) set({ error: msg(e) });
          return false;
        }
      },
      async exportReplay(dest) {
        const s = get().snapshot;
        if (!s || s.online || get().roundResult) return null;
        if (!dest) return persistReplay(s);
        try {
          const path = await client.exportReplay(s.game_id, dest);
          set({ replayFile: path, error: null });
          return path;
        } catch (e) {
          set({ error: msg(e) });
          return null;
        }
      },
      async rematch() {
        const s = get().snapshot;
        if (!s || s.online) return false;
        if (get().roundResult) return false;
        if (s.hub && client.rematchHub) return begin(() => client.rematchHub!(s.game_id, localId()), undefined,
          get().pack?.life_tiebreaks ? get().clock?.settings : undefined);
        const decks = s.outcome?.decks ?? s.observation.decks.map((deck) => deck ?? "");
        if (decks.some((deck) => !deck)) {
          set({ error: "A rematch needs the finished game's decks; finish this game first." });
          return false;
        }
        return get().start({ pack_id: s.pack_id, decks, human_seat: s.human_seat, seed: null });
      },
      async leave() {
        const id = gameId(get());
        const previousReplay = replayPending;
        run++;
        // The automatic save is the way back into this game: it stays. Only a save that could not be brought up to date is
        // retired, because resuming it would go back to a position the player has already moved past.
        const keep = get().autosave === "saved";
        if (keep) recovery.refresh();
        const stored = recovery.stop();
        const auto = keep ? null : stored ?? (saveSlot?.startsWith("auto-hub-") ? saveSlot : null);
        replayPending = null;
        seen.length = 0;
        lastBoundary = null;
        saveSlot = null;
        set({ appMatch: undefined, roundResult: null, recovered: false, paused: false, allowUndo: false, recovering: false, confirmLeave: false, autosave: "saved", ...clearHistory(), clock: null, snapshot: null, handover: null, log: [], busy: false, error: null, replayFile: null, replayId: null, savedAs: null });
        await previousReplay;
        if (id !== undefined) await client.closeGame(id).catch(() => undefined);
        if (auto) {
          await client.deleteSave(auto).then(() => forgetClock(auto)).catch(() => undefined);
        }
      },
      async reconnect() {
        const s = get().snapshot;
        if (get().busy || get().paused || get().roundResult || !s?.online || s.status === "over") return;
        const token = run;
        const read = ++readNumber;
        const current = () => token === run && read === readNumber && get().snapshot === s && !get().busy;
        try {
          const latest = await client.snapshot(s.game_id);
          if (!current() || !latest.online || latest.online.revision < s.online.revision) return;
          set({ error: null });
          show(latest, false);
          // A lost acknowledgement is never permission to repeat a choice.
          if (latest.status === "over") await finish(latest);
          else if (latest.status === "your-move") await advance(token);
        } catch (error) {
          if (current()) set({ error: msg(error) });
        }
      },
      clearError: () => set({ error: null }),
    };
  });
}
