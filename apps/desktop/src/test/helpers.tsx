import { screen, waitFor, within } from "@testing-library/react";
import { expect, vi } from "vitest";
import userEvent from "@testing-library/user-event";
import { act, render } from "@testing-library/react";
import { RouterProvider } from "@tanstack/react-router";
import { FAKE_PACK, FakeClient, type EngineClient, type PackInfo } from "@tcggym/engine-client";
import { createServices, ServicesProvider, type Platform, type Services } from "../app/context.tsx";
import { createMemoryHistory, makeRouter } from "../app/router.tsx";

export const testPlatform = (over: Partial<Platform> = {}): Platform => ({
  native: true,
  pickFolder: async () => null,
  pickReplayFile: async () => null,
  pickReplaySavePath: async () => null,
  ...over,
});

export function renderApp(opts: { path?: string; client?: EngineClient; platform?: Partial<Platform>; firstLaunch?: boolean } = {}) {
  // Most tests start past the first-launch Welcome.
  if (!opts.firstLaunch) localStorage.setItem("tcggym.welcomeSeen", "1");
  const client = opts.client ?? new FakeClient();
  const services = createServices(client, testPlatform(opts.platform), { programDelayMs: 0 });
  const router = makeRouter(createMemoryHistory({ initialEntries: [opts.path ?? "/"] }));
  const utils = render(
    <ServicesProvider services={services}>
      <RouterProvider router={router} />
    </ServicesProvider>,
  );
  return { ...utils, services, client: client as FakeClient, router };
}

/** Open the selected game's settings, including after a rules or card list refresh. */
export function renderGameSettings(platform: Partial<Platform> = {}, pack: PackInfo = {
  ...FAKE_PACK, life_tiebreaks: true, game: "onepiece", title: "One Piece", pack_id: "onepiece-ruleset",
}) {
  const client = new FakeClient();
  client.loadPack = async () => pack;
  const ui = renderApp({ path: "/hub?tab=settings", client, platform });
  act(() => ui.services.library.getState().select(pack));
  return ui;
}

export async function managePictures() {
  await userEvent.click(await screen.findByText("Card pictures"));
}

export function renderWith(ui: React.ReactNode, services?: Services) {
  const s = services ?? createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
  return { ...render(<ServicesProvider services={s}>{ui}</ServicesProvider>), services: s };
}

/** Open the test game's Play tab (the ways to play). */
export async function enterTestGame() {
  await userEvent.click(await screen.findByRole("button", { name: "Test game" }));
  await screen.findByRole("region", { name: "Ways to play" });
}

export type TestMode = "builtin" | "friend-local" | "solo";

/**
 * From the Play tab, go through the play flow and press Start: the first format, `deck` (Ash) for
 * you and `opponent` (Moss) for the other side. The built-in opponent's "Let it pick" is pinned to
 * the last ready-made deck, so it is Moss too. `before` runs on the opponent step, before Start.
 */
export async function startTestMatch({ mode = "builtin", deck = "Ash", opponent = "Moss", before }: {
  mode?: TestMode; deck?: string; opponent?: string; before?: () => Promise<void> | void;
} = {}) {
  await openPlayMode(mode);
  await pickFormatAndDeck(deck);
  if (mode !== "builtin") {
    const list = screen.getByRole("list", { name: mode === "solo" ? "Other side's deck" : "Player 2's deck" });
    await userEvent.click(within(list).getByRole("button", { name: new RegExp(`^${opponent}`) }));
  }
  await before?.();
  const start = screen.getByRole("button", { name: "Start" });
  await waitFor(() => expect(start).toBeEnabled());
  const random = vi.spyOn(Math, "random").mockReturnValue(0.999);
  try { await userEvent.click(start); } finally { random.mockRestore(); }
}

/** From the Play tab, open one way to play (step 1). */
export async function openPlayMode(mode: TestMode) {
  if (mode === "friend-local") {
    await userEvent.click(await screen.findByRole("button", { name: /^Play a friend/ }));
    await userEvent.click(await screen.findByRole("button", { name: /^On this computer/ }));
  } else {
    await userEvent.click(await screen.findByRole("button", { name: mode === "solo" ? /^Play both sides/ : /^Play the computer/ }));
  }
  await screen.findByRole("region", { name: "Pick a format" });
}

/** Steps 1 and 2: the first format offered, then `deck`. */
export async function pickFormatAndDeck(deck = "Ash", format?: RegExp) {
  const formats = screen.getByRole("region", { name: "Pick a format" });
  const choice = format ? within(formats).getByRole("button", { name: format }) : within(formats).getAllByRole("button")[0]!;
  await userEvent.click(choice);
  const list = await screen.findByRole("list", { name: "Your deck" });
  const button = within(list).getByRole("button", { name: new RegExp(`^${deck}`) });
  await waitFor(() => expect(button).not.toHaveAttribute("aria-disabled"));
  await userEvent.click(button);
  await screen.findByRole("region", { name: "Pick an opponent" });
}
