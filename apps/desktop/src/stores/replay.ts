import { replayTimes } from "../lib/matchTimer.ts";
import { createStore } from "zustand/vanilla";
import type { EngineClient, GameSnapshot, PackInfo, ReplayFrame, ReplayInfo, ReplaySource } from "@tcggym/engine-client";

type OpenReplayInfo = ReplayInfo & { sessionOnly?: boolean; fromMatch?: boolean };
type Source = ReplaySource | { kind: "history"; code: string; beta: boolean } |
  { kind: "room"; snapshot: GameSnapshot; pack: PackInfo };

export interface ReplayState {
  info: OpenReplayInfo | null;
  pack: PackInfo | null;
  frame: ReplayFrame | null;
  seat: number;
  steps: readonly number[];
  revealed: boolean;
  otherFrame: ReplayFrame | null;
  setRevealed(revealed: boolean): Promise<void>;
  accountChanged(): void;
  error: string | null;
  openVisible(frames: ReplayFrame[], pack: PackInfo, outcome: GameSnapshot["outcome"]): Promise<boolean>;
  openRoom(snapshot: GameSnapshot, pack: PackInfo): Promise<boolean>;
  open(source: Source, signal?: AbortSignal): Promise<boolean>;
  goto(step: number): Promise<void>;
  setSeat(seat: number): Promise<void>;
  close(): Promise<void>;
}

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function createReplayStore(client: EngineClient) {
  // Responses from a prior seek, viewing seat or replay must never replace the current frame.
  let request = 0;
  let accountBound = false;
  let visible: ReplayFrame[] | undefined;
  // The native portable viewer owns one file slot. Serialize opens so a
  // cancelled download can never overwrite a newer game in that slot.
  let opening = Promise.resolve();
  let closed = Promise.resolve();
  const read = (info: ReplayInfo, step: number, seat: number) => info.fullRoom && !info.downloaded
    ? client.roomRecordFrame!(info.replay_id, step, seat)
    : client.replayFrame(info.replay_id, step, seat);
  function canReadBoth(info: OpenReplayInfo) {
    return !!info.outcome && !info.sessionOnly &&
      (info.onlineSeat !== undefined ? !!info.fullRoom : info.players === 2);
  }
  return createStore<ReplayState>((set, get) => ({
    info: null,
    pack: null,
    frame: null,
    seat: 0, steps: [], revealed: false, otherFrame: null,
    accountChanged() { if (accountBound) void get().close(); },
    error: null,
    async openVisible(frames, pack, outcome) {
      const first = frames[0];
      if (!first) return false;
      const seat = first.observation.view.viewer;
      if (frames.some(frame => frame.observation.view.viewer !== seat)) return false;
      const closing = get().close();
      accountBound = first.messages !== undefined;
      const token = request;
      await closing;
      if (token !== request) return false;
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
      return get().open({ kind: "room", snapshot, pack });
    },
    async open(source, signal) {
      const closing = get().close();
      accountBound = source.kind === "history" || source.kind === "room";
      const token = request;
      const stale = () => token !== request || signal?.aborted;
      const pending = opening;
      let release!: () => void;
      opening = new Promise<void>(resolve => { release = resolve; });
      let opened: OpenReplayInfo | undefined;
      try {
        await Promise.all([pending, closing]);
        if (stale()) return false;
        let info: OpenReplayInfo;
        if (source.kind === "history") {
          info = await client.watchHistory!(source.code, source.beta);
        } else if (source.kind === "room") {
          const { snapshot, pack } = source;
          // Hosted games use the same authorized download as history.
          // If unavailable, the referee fallback is restricted to the player's own view.
          const downloaded = await client.openFinishedReplay?.(snapshot.game_id).catch(() => undefined);
          if (downloaded) {
            info = { ...downloaded, fromMatch: true };
          } else {
            if (stale()) return false;
            info = { replay_id: snapshot.game_id, pack_id: pack.pack_id, onlineSeat: snapshot.human_seat,
              total_steps: snapshot.online!.revision, players: pack.players, decks: [], outcome: snapshot.outcome,
              fromMatch: true };
            // Null explicitly identifies a local program connection. Older clients
            // can also offer a permission-checked record for that connection.
            if ((downloaded === null || !client.openFinishedReplay) && snapshot.online!.programs?.[1 - snapshot.human_seat] &&
                client.openRoomRecord && client.roomRecordFrame) {
              const steps = await client.openRoomRecord(info.replay_id).catch(() => null);
              if (steps !== null) info = { ...info, fullRoom: true, total_steps: steps };
            }
          }
        } else {
          info = await client.openReplay(source);
        }
        opened = info;
        if (stale()) return false;
        const seat = info.onlineSeat ?? info.original_seat ?? 0;
        const frame = await read(info, 0, seat);
        const local = source.kind === "room" && !info.downloaded ? source.pack :
          await client.packInfo(info.pack_id, frame.observation.pack_version).catch(e => {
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
        if (stale()) return false;
        const steps = source.kind === "saved" ? replayTimes(source.id, info.pack_id, info.total_steps) : [];
        set({ info, pack, frame, steps, seat, error: null });
        opened = undefined;
        return true;
      } catch (e) {
        if (!stale()) set({ error: msg(e) });
        return false;
      } finally {
        if (opened) await client.closeReplay(opened.replay_id).catch(() => undefined);
        release();
      }
    },
    async goto(step) {
      const { info, seat, revealed } = get();
      if (!info) return;
      const token = ++request;
      const s = Math.max(0, Math.min(info.total_steps, step));
      try {
        const frame = visible ? visible[s]! : await read(info, s, seat);
        const otherFrame = revealed && canReadBoth(info) ? await read(info, s, 1 - seat) : null;
        if (token === request) set({ frame, otherFrame, revealed: revealed && (canReadBoth(info) || !!frame.final_zones), error: null });
      } catch (e) {
        if (token === request) set({ error: msg(e) });
      }
    },
    async setRevealed(revealed) {
      const { info, frame, seat } = get();
      if (!info || !frame || !info.outcome || info.players !== 2) return;
      if (revealed && !canReadBoth(info) && (frame.step !== info.total_steps || !frame.final_zones)) return;
      const token = ++request;
      if (!revealed) {
        set({ revealed: false, otherFrame: null });
        return;
      }
      try {
        const otherFrame = canReadBoth(info) ? await read(info, frame.step, 1 - seat) : null;
        if (token === request) set({ revealed, otherFrame, error: null });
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
        if (token === request) set({ seat, frame: next, revealed: false, otherFrame: null, error: null });
      } catch (e) {
        if (token === request) set({ error: msg(e) });
      }
    },
    async close() {
      request++;
      accountBound = false;
      const { info } = get();
      set({ info: null, frame: null, pack: null, revealed: false, otherFrame: null, error: null });
      visible = undefined;
      if (info && !info.sessionOnly) {
        closed = closed.then(() => client.closeReplay(info.replay_id).catch(() => undefined));
      }
      await closed;
    },
  }));
}
