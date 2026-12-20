import { replayTimes } from "../lib/matchTimer.ts";
import { createStore } from "zustand/vanilla";
import type { EngineClient, GameSnapshot, PackInfo, ReplayFrame, ReplayInfo, ReplaySource } from "@tcggym/engine-client";

export interface ReplayState {
  info: (ReplayInfo & { sessionOnly?: boolean }) | null;
  pack: PackInfo | null;
  frame: ReplayFrame | null;
  seat: number;
  steps: readonly number[];
  error: string | null;
  openVisible(frames: ReplayFrame[], pack: PackInfo, outcome: GameSnapshot["outcome"]): Promise<boolean>;
  openRoom(snapshot: GameSnapshot, pack: PackInfo): Promise<boolean>;
  open(source: ReplaySource | { kind: "history"; code: string; beta: boolean }, signal?: AbortSignal): Promise<boolean>;
  goto(step: number): Promise<void>;
  setSeat(seat: number): Promise<void>;
  close(): Promise<void>;
}

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function createReplayStore(client: EngineClient) {
  // Responses from a prior seek, viewing seat or replay must never replace the current frame.
  let request = 0;
  let visible: ReplayFrame[] | undefined;
  // The native portable viewer owns one file slot. Serialize opens so a
  // cancelled download can never overwrite a newer game in that slot.
  let opening = Promise.resolve();
  const read = (info: ReplayInfo, step: number, seat: number) => info.fullRoom && !info.downloaded
    ? client.roomRecordFrame!(info.replay_id, step, seat)
    : client.replayFrame(info.replay_id, step, seat);
  return createStore<ReplayState>((set, get) => ({
    info: null,
    pack: null,
    frame: null,
    seat: 0, steps: [],
    error: null,
    async openVisible(frames, pack, outcome) {
      const first = frames[0];
      if (!first) return false;
      const seat = first.observation.view.viewer;
      if (frames.some(frame => frame.observation.view.viewer !== seat)) return false;
      await get().close();
      visible = frames;
      set({ info: { sessionOnly: true, replay_id: first.replay_id, pack_id: pack.pack_id,
        ...(first.messages !== undefined && { onlineSeat: seat }),
        players: pack.players, decks: [], total_steps: frames.length - 1, outcome,
        notice: "Showing the positions seen from your seat during this session." },
        pack, seat, frame: first, error: null, steps: [] });
      return true;
    },
    async openRoom(snapshot, pack) {
      if (!snapshot.online || snapshot.status !== "over") return false;
      await get().close();
      const seat = snapshot.human_seat;
      const info: ReplayInfo = { replay_id: snapshot.game_id, pack_id: pack.pack_id, onlineSeat: seat,
        total_steps: snapshot.online.revision, players: 2, decks: [], outcome: snapshot.outcome };
      try {
        if (snapshot.online.programs?.[1 - seat] && client.openRoomRecord && client.roomRecordFrame) {
          // Losing account access must not take away ordinary seat playback.
          const steps = await client.openRoomRecord(info.replay_id).catch(() => null);
          if (steps !== null) {
            info.fullRoom = true;
            info.total_steps = steps;
          }
        }
        const frame = await read(info, 0, seat);
        set({ info, pack, frame, steps: [], seat, error: null });
        return true;
      } catch (e) {
        set({ error: msg(e) });
        return false;
      }
    },
    async open(source, signal) {
      const closing = get().close();
      const token = request;
      const stale = () => token !== request || signal?.aborted;
      const pending = opening;
      let release!: () => void;
      opening = new Promise<void>(resolve => { release = resolve; });
      try {
        await Promise.all([pending, closing]);
        if (stale()) return false;
        const info = source.kind === "history"
          ? await client.watchHistory!(source.code, source.beta)
          : await client.openReplay(source);
        if (stale()) {
          await client.closeReplay(info.replay_id).catch(() => undefined);
          return false;
        }
        const seat = info.onlineSeat ?? 0;
        const frame = await client.replayFrame(info.replay_id, 0, seat);
        const local = await client.packInfo(info.pack_id, frame.observation.pack_version).catch(e => {
          if (!info.downloaded) throw e;
          return null;
        });
        let pack = local;
        const file = info.downloaded;
        if (file && (!local || (file.manifest.pack_version && local.pack_version !== file.manifest.pack_version) || local.ruleset_id !== file.manifest.ruleset || local.ruleset_version !== file.manifest.rules_version)) {
          const recorded = "game version " + (file.manifest.pack_version ?? file.manifest.rules_version);
          info.notice = local
            ? `Recorded with ${recorded}. Your installed game is version ${local.pack_version}. Showing the recorded positions.`
            : `Recorded with ${recorded}. This game is not installed. Showing the recorded positions with card IDs.`;
          pack = { ...file.board, cards: local?.cards ?? [] };
        }
        if (!pack) throw new Error("This replay needs a compatible board.");
        if (stale()) {
          await client.closeReplay(info.replay_id).catch(() => undefined);
          return false;
        }
        const steps = source.kind === "saved" ? replayTimes(source.id, info.pack_id, info.total_steps) : [];
        set({ info, pack, frame, steps, seat, error: null });
        return true;
      } catch (e) {
        if (!stale()) set({ error: msg(e) });
        return false;
      } finally {
        release();
      }
    },
    async goto(step) {
      const { info, seat } = get();
      if (!info) return;
      const token = ++request;
      const s = Math.max(0, Math.min(info.total_steps, step));
      try {
        const frame = visible ? visible[s]! : await read(info, s, seat);
        if (token === request) set({ frame, error: null });
      } catch (e) {
        if (token === request) set({ error: msg(e) });
      }
    },
    async setSeat(seat) {
      const { info, frame } = get();
      if (!info || info.sessionOnly || (info.onlineSeat !== undefined && !info.fullRoom)) return;
      const token = ++request;
      try {
        const next = await read(info, frame?.step ?? 0, seat);
        if (token === request) set({ seat, frame: next, error: null });
      } catch (e) {
        if (token === request) set({ error: msg(e) });
      }
    },
    async close() {
      request++;
      const { info } = get();
      set({ info: null, frame: null, pack: null, error: null });
      visible = undefined;
      if (info && !info.sessionOnly) await client.closeReplay(info.replay_id).catch(() => undefined);
    },
  }));
}
