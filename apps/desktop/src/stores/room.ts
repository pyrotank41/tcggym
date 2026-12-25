import { createStore } from "zustand/vanilla";
import type { PackInfo, RoomAdmission, RoomStatus } from "@tcggym/engine-client";
import type { Program } from "../routes/play/usePrograms.ts";
import type { GameState } from "./game.ts";

/** Waiting seats outlive their setup page. Only native code holds the seat credential. */
export interface Lobby {
  modern?: boolean;
  between?: boolean;
  ended?: boolean;
  endReason?: string;
  away?: boolean;
  admission: RoomAdmission;
  pack: PackInfo;
  format?: string;
  deck: string;
  invitation: string;
  status: RoomStatus | null;
  automatic: boolean;
  leave?: () => void;
  programCode?: boolean;
  onDevice?: boolean;
  opponent?: Program;
  deckAllowed?: (id: string, format: string) => boolean;
}

export interface RoomState {
  lobby: Lobby | null;
  attached: boolean;
  connecting: boolean;
  restoring: boolean;
  failed: boolean;
  notice?: string | { unavailable?: number; owner: string; retry: () => void };
  clear(id: number): void;
}

export function createRoomStore() {
  return createStore<RoomState>((set, get) => ({
    lobby: null, attached: false, connecting: false, restoring: false, failed: false,
    clear(id) {
      if (get().lobby?.admission.game_id === id) set({ lobby: null, attached: false, failed: false });
    },
  }));
}

export const onlineTable = (s: GameState) => !!s.snapshot?.online && s.snapshot.status !== "over";
