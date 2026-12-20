import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type HeadToHead, type OnlineOpponent, type PastGame } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { renderApp } from "../../test/helpers.tsx";

const player: OnlineOpponent = {
  key: "viewer-specific", name: "Mira", app: false, wins: 2, losses: 1, draws: 0, unrated: 1,
  games: 4, sessions: 2, latest: "2026-12-19T18:00:00Z",
};
const game: PastGame = {
  code: "ABCDEFFEDCBA", beta: true, practice: true, rewound: 1, replay_available: true,
  finished_at: player.latest, format: "short", version: "2", timer: { preset: "custom", minutes: 17 },
  turns: 7, elapsed_ms: 125000, own_leader: "F-001", opponent_leader: "F-002", reason: "conceded", outcome: "win",
};
const score = { wins: 1, losses: 0, draws: 0, unrated: 0 };
const detail: HeadToHead = {
  opponent: player, more: true,
  records: [
    { ...score, dimension: "format", label: "short", games: 1 },
    { ...score, dimension: "deck", label: { cards: Object.fromEntries(FAKE_PACK.decks[0]!.cards), leader: "F-001" }, games: 1 },
    { ...score, dimension: "opponent", label: "F-002", games: 1 },
  ],
  sessions: [{ ...score, key: "visit", first_game: player.latest, latest: player.latest,
    games: [{ ...game, code: "OLD", timer: null, beta: false, practice: false, rewound: 0, replay_available: false, outcome: "none" }, game] }],
};
const signedIn = { public_id: "a".repeat(64), accepted: true, invited: false, online: true, one_piece: true, community_stats: false };
const button = (name: string | RegExp) => screen.findByRole("button", { name }, { timeout: 6000 });

async function open(over: object = {}) {
  const client = new FakeClient();
  const request = vi.fn().mockResolvedValue(detail);
  const save = vi.fn();
  const start = await client.startGame({ pack_id: FAKE_PACK.pack_id, decks: ["ash","moss"], human_seat: 0 });
  const watch = vi.fn(async () => ({
    replay_id: 0, pack_id: FAKE_PACK.pack_id, onlineSeat: 1, fullRoom: false, total_steps: 2, players: 2, decks: [],
    outcome: { winner: 1, reason: { kind: "conceded" }, turn: 7, decks: [] },
  }));
  const read = vi.fn(async (replay_id: number, step: number, seat: number) => ({
    replay_id, step, total_steps: 2, log: [], observation: { ...start.observation, view: { ...start.observation.view, viewer: seat } },
  }));
  Object.assign(client, {
    opponents: async () => ({ opponents: [player,{ ...player, key: "app", name: "Room label", app: true, program_id: "sky-app" }], more: false }),
    headToHead: request, watchHistory: watch, downloadReplay: save, replayFrame: read, ...over,
  });
  const ui = renderApp({ path: "/hub?tab=stats", client, platform: {
    appsDirectory: async () => [{ id: "sky", program: "sky-app", name: "Sky", games: [FAKE_PACK.game], maker: "Test", description: "Partner" }],
    account: async () => signedIn, pickReplaySavePath: async () => "/chosen/replay.json",
  } });
  act(() => {
    ui.services.library.getState().select({ ...FAKE_PACK, formats: [{ id: "short", name: "Short game" }] } as typeof FAKE_PACK);
    ui.services.account.setState({ status: signedIn });
  });
  await userEvent.click(await button("Opponents"));
  return { ...ui, request, watch, read, save };
}

it("shows personal scores, filters by name and returns from a seat replay to the expanded session", async () => {
  const { request, watch, read, save } = await open();
  expect(await button(/Sky App/)).toBeVisible();
  await userEvent.type(screen.getByRole("searchbox"), "mir");
  expect(screen.queryByText("Sky")).toBeNull();
  await userEvent.click(await button(/Mira/));
  const summary = await screen.findByRole("region", { name: "Head-to-head" });
  expect(within(summary).getByText("67%")).toBeVisible();
  expect(within(summary).getByText("2–1")).toBeVisible();
  expect(request).toHaveBeenCalledWith(FAKE_PACK.pack_id, player.key, undefined);
  await userEvent.click(await button("Ash"));
  const deck = await screen.findByRole("dialog");
  expect(within(deck).getByText("12 cards")).toBeVisible();
  await userEvent.click(within(deck).getByText("Close"));
  expect(screen.getByRole("heading", { name: "Their decks" })).toBeVisible();
  expect(screen.queryByRole("heading", { name: /\bleaders?\b/i })).toBeNull();
  expect(screen.getByText("Stone Warden")).toBeVisible();
  await userEvent.click(await button(/Short game.*Beta.*Practice/));
  expect(screen.getByText("Replay expired")).toBeVisible();
  expect(screen.getByText(/17 min clock/)).toBeVisible();
  await userEvent.click(await button("Download"));
  expect(save).toHaveBeenCalledWith(game.code, "/chosen/replay.json", true);
  await userEvent.click(await button("Watch replay"));
  expect(watch).toHaveBeenCalledWith(game.code,true);
  await userEvent.click(await button("Next move"));
  await waitFor(() => expect(read).toHaveBeenCalledWith(0,1,1));
  expect(screen.queryByLabelText("Seen from")).toBeNull();
  await userEvent.click(await button("Back to Stats"));
  expect(await button("Watch replay")).toBeVisible();
  await userEvent.click(await button("Older sessions"));
  await waitFor(() => expect(request).toHaveBeenCalledWith(FAKE_PACK.pack_id, player.key, "visit"));
  await userEvent.click(await button(/All opponents/));
  expect(await button(/Mira/)).toBeVisible();
}, 15000);

it("keeps the current session on a failed replay and clears it immediately on sign out", async () => {
  const ui = await open({ watchHistory: async () => { throw new Error("private"); } });
  await userEvent.click(await button(/Mira/));
  await userEvent.click(await button(/2 games/));
  await userEvent.click(await button("Watch replay"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Couldn’t open");
  expect(screen.queryByText("private")).toBeNull();
  act(() => ui.services.account.setState({ status: null }));
  expect(screen.queryByText("Mira")).toBeNull();
  expect(screen.getByText(/Sign in to see your past sessions/)).toBeVisible();
});

it("shows loading, a retry and an empty list", async () => {
  let reject!: () => void;
  const pending = new Promise<never>((_, fail) => { reject = fail; });
  const opponents = vi.fn().mockReturnValueOnce(pending).mockResolvedValue({ opponents: [], more: false });
  await open({ opponents });
  expect(await screen.findByText("Loading opponents…")).toBeVisible();
  await act(async () => { reject(); });
  await userEvent.click(await button("Try again"));
  expect(await screen.findByText("No online games yet")).toBeVisible();
});

it("discards a delayed replay when the player leaves the session before it opens", async () => {
  let finish!: (info: object) => void;
  const delayed = new Promise<object>(resolve => { finish = resolve; });
  const ui = await open({ watchHistory: () => delayed });
  await userEvent.click(await button(/Mira/));
  await userEvent.click(await button(/2 games/));
  await userEvent.click(await button("Watch replay"));
  await userEvent.click(await button(/All opponents/));
  await act(async () => { finish({ replay_id: 0, onlineSeat: 1 }); });
  expect(ui.read).not.toHaveBeenCalled();
  expect(ui.services.replay.getState().info).toBeNull();
  expect(await button(/Mira/)).toBeVisible();
});
