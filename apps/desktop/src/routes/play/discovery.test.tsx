import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient } from "@tcggym/engine-client";
import { afterEach, expect, it, vi } from "vitest";
import { enterTestGame, renderApp } from "../../test/helpers.tsx";

afterEach(() => vi.unstubAllEnvs());

const first = {
  id: "club-table", program: "registry-id", name: "Club Table", maker: "Example Club",
  icon_url: "https://tcggym.org/community/table.png", games: [FAKE_PACK.game], description: "Practice with the club.",
};
const event = {
  id: "club-event", name: "Club Event", maker: "Example Club", games: [FAKE_PACK.game], description: "A local meetup.",
};
const incompatible = { ...event, id: "elsewhere", name: "Other game event", games: ["gin-rummy"] };
const player = { public_id: "first", accepted: true, online: true, invited: false, community_stats: false, one_piece: true };

it("adds only chosen listing IDs, reloads them on Play, isolates accounts and removes a listing", async () => {
  vi.stubEnv("VITE_TCGGYM_ONLINE", "1");
  const lists = new Map([["first", ["elsewhere"]], ["second", ["club-event"]]]);
  const playShortcuts = vi.fn(async (owner, edit) => {
    const saved = new Set(lists.get(owner));
    if (edit?.added) saved.add(edit.listing);
    if (edit && !edit.added) saved.delete(edit.listing);
    lists.set(owner, [...saved]);
    return [...saved];
  });
  const registeredPrograms = vi.fn(async () => [first.program]);
  const enterRoom = vi.fn();
  const client = Object.assign(new FakeClient(), { registeredPrograms, enterRoom, roomPosition: vi.fn() });
  const ui = renderApp({ client, platform: { appsDirectory: async () => [first, event, incompatible], playShortcuts } });
  act(() => ui.services.account.setState({ status: player }));
  await enterTestGame();
  expect(screen.queryByText(first.name)).toBeNull();
  expect(registeredPrograms).not.toHaveBeenCalled();
  expect(screen.queryByText(incompatible.name)).toBeNull();
  expect(screen.getByRole("button", { name: /Public queue · Coming soon/ })).toBeDisabled();
  await userEvent.click(screen.getByRole("button", { name: /More ways to play/ }));
  const listing = within((await screen.findByRole("heading", { name: first.name })).closest("li")!);
  const add = listing.getByRole("button", { name: "Add to Play" });
  await waitFor(() => expect(add).toBeEnabled());
  await userEvent.click(add);
  expect(playShortcuts).toHaveBeenCalledWith("first", { listing: first.id, added: true });
  const shortcut = await screen.findByRole("button", { name: /Club Table.*Example Club/ });
  await waitFor(() => expect(shortcut).toBeEnabled());
  expect(registeredPrograms).toHaveBeenCalledWith(false);
  expect(enterRoom).not.toHaveBeenCalled();
  expect(shortcut.querySelector("img")).toHaveAttribute("src", first.icon_url);
  expect(screen.queryByText(event.name)).toBeNull();
  expect(screen.queryByText(incompatible.name)).toBeNull();

  act(() => ui.services.account.setState({ status: { ...player, public_id: "second" } }));
  expect(await screen.findByRole("button", { name: /Club Event.*Example Club/ })).toBeEnabled();
  expect(screen.queryByText(first.name)).toBeNull();
  act(() => ui.services.account.setState({ status: player }));
  await screen.findByRole("button", { name: /Club Table.*Example Club/ });
  await userEvent.click(screen.getByRole("button", { name: "Browse" }));
  await userEvent.click(await screen.findByRole("button", { name: "Remove from Play" }));
  expect(playShortcuts).toHaveBeenCalledWith("first", { listing: first.id, added: false });
  expect(await screen.findAllByRole("button", { name: "Add to Play" })).toHaveLength(2);
  await userEvent.click(screen.getByRole("button", { name: /Back to Play/ }));
  expect(screen.queryByText(first.name)).toBeNull();
});

it("requests sign-in before adding and keeps offline practice available", async () => {
  const playShortcuts = vi.fn(async () => []);
  const ui = renderApp({ platform: { appsDirectory: async () => [event], playShortcuts } });
  await enterTestGame();
  expect(screen.getByRole("button", { name: /^Play the computer/ })).toBeEnabled();
  expect(screen.getByRole("button", { name: /^Play both sides/ })).toBeEnabled();
  await userEvent.click(screen.getByRole("button", { name: /More ways to play/ }));
  await userEvent.click(await screen.findByRole("button", { name: "Add to Play" }));
  expect(ui.services.account.getState().signInOpen).toBe(true);
  expect(playShortcuts).not.toHaveBeenCalled();
});

it("keeps offline practice separate when the directory cannot be reached", async () => {
  renderApp({ path: "/apps", platform: { appsDirectory: async () => { throw Error("offline"); } } });
  expect(await screen.findByText(/Couldn’t reach the directory/)).toBeVisible();
  expect(screen.queryByRole("heading", { name: "Built-in opponent" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Add to Play" })).toBeNull();
});

it("puts the live game first and shows the session return after the game ends", async () => {
  const client = new FakeClient();
  const ui = renderApp({ client });
  await enterTestGame();
  const snapshot = await client.startGame({ pack_id: FAKE_PACK.pack_id, human_seat: 0,
    decks: FAKE_PACK.decks.slice(0, 2).map(deck => deck.id) });
  act(() => {
    ui.services.room.setState({ lobby: {
      modern: true, between: false, admission: { game_id: snapshot.game_id, seat: 0, code: "EXAMPLE" },
      pack: FAKE_PACK, deck: FAKE_PACK.decks[0]!.id, invitation: "EXAMPLE", status: null, automatic: false,
    } });
    ui.services.game.setState({ snapshot });
  });
  const play = screen.getByRole("region", { name: "Ways to play" });
  expect(within(play).getAllByRole("button")[0]).toHaveTextContent("Back to your game");
  expect(within(play).queryByRole("button", { name: "Back to session" })).toBeNull();
  act(() => ui.services.game.setState({ snapshot: { ...snapshot, status: "over" } }));
  expect(within(play).queryByRole("button", { name: "Back to your game" })).toBeNull();
  expect(within(play).getAllByRole("button")[0]).toHaveTextContent("Back to session");
});
