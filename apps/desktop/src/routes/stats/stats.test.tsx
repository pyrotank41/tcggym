import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type OnlineHistoryEntry, type PackInfo } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { DAY_MS } from "../../lib/stats.ts";
import type { MatchEntry } from "../../stores/profile.ts";
import { renderApp } from "../../test/helpers.tsx";

const ONE_PIECE: PackInfo = {
  ...FAKE_PACK, game: "onepiece", title: "One Piece",
  formats: [{ id: "standard-2026-11-01", name: "Standard", effective_on: "2026-11-01" }, { id: "extra-2026-06-01", name: "Extra Regulation", effective_on: "2026-06-01" }] as PackInfo["formats"],
};

let n = 0;
function match(over: Partial<MatchEntry> = {}): MatchEntry {
  n += 1;
  return {
    id: `m${n}`, game: "onepiece", packId: "onepiece", date: Date.now() - n * 60_000, mode: "program", level: "regular",
    leaders: ["Red Zoro", "Black Lucci"], result: "Win", score: 1, change: 0, bounty: 1000, replayId: null,
    format: "standard-2026-11-01", humanSeat: 0, firstSeat: 0, ...over,
  };
}

function open(matches: MatchEntry[], opts: { history?: OnlineHistoryEntry[] } = {}) {
  const client = new FakeClient();
  if (opts.history) Object.assign(client, { onlineHistory: async () => opts.history });
  const signedIn = { public_id: "a".repeat(64), accepted: true, invited: false, online: true, one_piece: true, community_stats: true, username: "karan" };
  const ui = renderApp({ path: "/hub?tab=stats", client, platform: opts.history ? { account: async () => signedIn } : {} });
  act(() => {
    ui.services.library.getState().select(ONE_PIECE);
    ui.services.profile.setState({ matches });
    // The top bar loads who is signed in; set it directly here.
    if (opts.history) ui.services.account.setState({ status: signedIn });
  });
  return ui;
}

const yours = () => screen.getByRole("region", { name: "Your stats" });
const tile = (name: string) => within(yours()).getByText(name).parentElement!.querySelector("dd")!.textContent;

describe("Stats tab", () => {
  it("shows a friendly empty state with no numbers when no games count yet", async () => {
    // Solo practice and same-computer games don't count.
    open([match({ mode: "solo" }), match({ mode: "friend" })]);
    expect(await screen.findByText("No games yet")).toBeInTheDocument();
    expect(within(yours()).queryByText("win rate")).toBeNull();
    expect(screen.queryByRole("region", { name: "Decks you've played" })).toBeNull();
    expect(screen.getByRole("link", { name: "Go to Play" })).toBeInTheDocument();
    // The Bounty panel keeps its layout, greyed and without a number.
    const bounty = screen.getByRole("region", { name: "Bounty" });
    expect(within(bounty).getByText("Coming soon")).toBeInTheDocument();
    expect(bounty.textContent).not.toMatch(/\d{2,}/);
  });

  it("works out Your stats and the decks table, and the filters change them", async () => {
    open([
      match({ score: 1 }),
      match({ score: 0, firstSeat: 1 }),
      match({ score: 1, format: "extra-2026-06-01", leaders: ["Purple Robin", "Black Lucci"] }),
      match({ score: 1, date: Date.now() - 40 * DAY_MS }),
      match({ mode: "solo", score: 1 }),
    ]);
    await screen.findByRole("region", { name: "Your stats" });
    expect(tile("games")).toBe("4");
    expect(tile("win rate")).toBe("75%");
    expect(tile("going first")).toBe("100%");
    expect(tile("going second")).toBe("0%");
    expect(within(yours()).getByText("Red Zoro · 67%")).toBeInTheDocument();
    expect(within(yours()).getByText("vs Black Lucci · 75%")).toBeInTheDocument();
    const table = screen.getByRole("region", { name: "Decks you've played" });
    expect(within(yours()).getByText("Best deck")).toBeVisible();
    expect(within(table).getByRole("columnheader", { name: "Deck" })).toBeVisible();
    expect(within(yours()).queryByText(/\bleaders?\b/i)).toBeNull();
    expect(within(table).getAllByRole("row").slice(1).map(r => within(r).getByRole("rowheader").textContent)).toEqual(["Red Zoro", "Purple Robin"]);

    await userEvent.click(screen.getByRole("button", { name: "Last 30 days" }));
    expect(screen.getByRole("button", { name: "Last 30 days" })).toHaveAttribute("aria-pressed", "true");
    expect(tile("games")).toBe("3");

    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Format" }), "extra-2026-06-01");
    expect(tile("games")).toBe("1");
    expect(within(yours()).getByText("All modes · Extra Regulation · last 30 days")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Friends" }));
    expect(screen.getByText("No games match these filters")).toBeInTheDocument();
    // The Bounty panel doesn't follow the filters.
    expect(within(screen.getByRole("region", { name: "Bounty" })).getByText("Online only · not affected by the filters")).toBeInTheDocument();
  });

  it("keeps Bounty, Quick match and This season unselectable", async () => {
    open([match()]);
    await screen.findByRole("region", { name: "Your stats" });
    for (const name of ["Bounty", "Quick match", "This season"]) {
      expect(screen.queryByRole("button", { name })).toBeNull();
      expect(screen.getByTitle(`${name}: coming soon`)).toBeInTheDocument();
    }
    expect(screen.getByRole("button", { name: "All time" })).toHaveAttribute("aria-pressed", "true");
  });

  it("signed in, online games against a friend count under Friends", async () => {
    const finished_at = new Date(Date.now() - DAY_MS).toISOString();
    open([match()], { history: [
      { code: "R1", pack: FAKE_PACK.pack_id, finished_at, seat: 0, has_program_seat: false, replay_available: true, result: { winner: 0, reason: "damage-out" } },
      { code: "R2", pack: "other-game", finished_at, seat: 0, has_program_seat: false, replay_available: true, result: { winner: 0, reason: "damage-out" } },
    ] });
    await screen.findByRole("region", { name: "Your stats" });
    await waitFor(() => expect(tile("games")).toBe("2"));
    await userEvent.click(screen.getByRole("button", { name: "Friends" }));
    expect(tile("games")).toBe("1");
    expect(tile("win rate")).toBe("100%");
  });
});
