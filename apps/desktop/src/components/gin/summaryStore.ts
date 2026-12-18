import { create } from "zustand";

/**
 * The hand summary each seat last dismissed, per table (`scope`, e.g. the game id) and viewing seat. It lives outside the table
 * component so that passing the device in a pass-and-play match does not bring back a summary its player already closed.
 */
interface SummaryState {
  dismissed: Record<string, number | undefined>;
  dismiss(key: string, hand: number): void;
  reopen(key: string): void;
}

export const useGinSummary = create<SummaryState>((set) => ({
  dismissed: {},
  dismiss: (key, hand) => set((s) => ({ dismissed: { ...s.dismissed, [key]: hand } })),
  reopen: (key) => set((s) => ({ dismissed: { ...s.dismissed, [key]: undefined } })),
}));
