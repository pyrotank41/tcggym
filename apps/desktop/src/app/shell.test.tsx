import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, type PackInfo } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import type { Account, AccountStatus } from "../components/AccountCard.tsx";
import { ComingSoon } from "../components/ComingSoon.tsx";
import { Sheet } from "../components/Sheet.tsx";
import { BOUNTY_PILL, gameBounty } from "../lib/games.ts";
import { createAccountStore, initials } from "../stores/account.ts";
import { BUNDLED_APPS, loadApps } from "../lib/apps.ts";
import { enterTestGame, startTestMatch, renderApp } from "../test/helpers.tsx";
import { hubSearch, isGamePage, isPlayMode, parseHubTab } from "./nav.ts";

const ONE_PIECE: PackInfo = { ...FAKE_PACK, life_tiebreaks: true, game: "onepiece", title: "One Piece" };
const GIN: PackInfo = { ...FAKE_PACK, pack_id: "gin", game: "gin-rummy", title: "Gin Rummy", family: "gin-rummy" };
const karan: AccountStatus = {
  public_id: "a".repeat(64), accepted: true, invited: false, online: true, one_piece: true, community_stats: true,
  username: "karan",
};
const pictures = { pictures: vi.fn(async () => null), status: vi.fn(), start: vi.fn(), cancel: vi.fn() };

/** The app with accounts on (as in a release build), optionally signed in and inside a game. */
function app(path: string, opts: { status?: AccountStatus | null; pack?: PackInfo; firstLaunch?: boolean; account?: Account; openLink?: (url: string) => Promise<void> } = {}) {
  const account = vi.fn<Account>(opts.account ?? (async () => opts.status ?? null));
  const ui = renderApp({ path, firstLaunch: opts.firstLaunch, platform: { account, art: pictures as never, openLink: opts.openLink } });
  if (opts.pack) act(() => ui.services.library.getState().select(opts.pack!));
  return { ...ui, account };
}
const mainNav = () => screen.getByRole("navigation", { name: "Main" });
const bar = () => screen.findByRole("navigation", { name: "Main" });
const where = (ui: ReturnType<typeof renderApp>) => ui.router.state.location;

describe("route names", () => {
  it("reads tabs and modes from the URL, falling back to Play", () => {
    expect(parseHubTab("decks")).toBe("decks");
    expect(parseHubTab("nope")).toBe("play");
    expect(parseHubTab(undefined)).toBe("play");
    expect(hubSearch({ tab: "play" })).toEqual({});
    expect(hubSearch({ tab: "stats" })).toEqual({ tab: "stats" });
    expect(isPlayMode("friend-local")).toBe(true);
    expect(isPlayMode("ranked")).toBe(false);
    expect(isGamePage("/hub")).toBe(true);
    expect(isGamePage("/play/solo")).toBe(true);
    for (const path of ["/", "/apps", "/profile", "/settings", "/replays", "/game"]) expect(isGamePage(path)).toBe(false);
  });

  it("knows which games have a bounty and their currency", () => {
    expect(gameBounty("onepiece")?.currency).toBe("฿");
    expect(gameBounty("gin-rummy")).toBeUndefined();
    expect(gameBounty(undefined)).toBeUndefined();
  });
});

describe("routing", () => {
  it("opens a game page tab from the URL and moves between tabs", async () => {
    const ui = app("/hub?tab=stats", { pack: ONE_PIECE });
    const tabs = await screen.findByRole("navigation", { name: "Game" });
    expect(mainNav()).toContainElement(tabs);
    expect(within(mainNav()).getByRole("link", { name: /home/i })).toHaveAccessibleName("TCGgym home");
    expect(within(mainNav()).getByRole("heading", { level: 1, name: "One Piece" })).toBeInTheDocument();
    expect(within(tabs).getAllByRole("link").map((a) => a.textContent)).toEqual(["Play", "Decks", "Stats", "Replays", "Game settings"]);
    expect(within(tabs).getByRole("link", { name: "Stats" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("main", { name: "Stats" })).toBeInTheDocument();
    within(tabs).getByRole("link", { name: "Stats" }).focus();
    await userEvent.tab();
    expect(within(tabs).getByRole("link", { name: "Replays" })).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(where(ui).search).toEqual({ tab: "replays" }));
    expect(within(tabs).getByRole("link", { name: "Replays" })).toHaveAttribute("aria-current", "page");
    await userEvent.click(within(tabs).getByRole("link", { name: "Play" }));
    await waitFor(() => expect(where(ui).search).toEqual({}));
    expect(screen.getByRole("main", { name: "Play" })).toBeInTheDocument();
  });

  it("remembers the Solo clock without changing other modes", async () => {
    const ui = app("/hub?tab=settings", { pack: ONE_PIECE });
    const toggle = await screen.findByRole("switch", { name: /official clock in Solo practice/ });
    expect(toggle).not.toBeChecked();
    await userEvent.click(toggle);
    expect(JSON.parse(localStorage.getItem("tcggym.settings.game.fake-pack")!).soloClock).toBe(true);
    for (const mode of ["solo", "builtin"]) {
      await act(() => ui.router.navigate({ to: "/play/$mode", params: { mode } }));
      await userEvent.click(await screen.findByRole("button", { name: /^Open/ }));
      await userEvent.click(await screen.findByRole("button", { name: /^Ash/ }));
      expect(await screen.findByRole("radio", { name: /^30 min/ })).toHaveAttribute("aria-checked", String(mode === "solo"));
    }
  });

  it("sends an unknown tab to Play", async () => {
    app("/hub?tab=bounty", { pack: ONE_PIECE });
    await screen.findByRole("navigation", { name: "Game" });
    expect(await screen.findByRole("main", { name: "Play" })).toBeInTheDocument();
  });

  it.each([["/decks", "decks"], ["/pack", "cards"], ["/game-replays", "replays"], ["/replays", "replays"]])("keeps the old address %s as the %s tab", async (path, tab) => {
    const ui = app(path, { pack: ONE_PIECE });
    await waitFor(() => expect(where(ui).pathname).toBe("/hub"));
    expect(where(ui).search).toEqual({ tab });
  });

  it("opens each way to play at /play/$mode inside the game page, and sends unknown modes to Play", async () => {
    const ui = app("/play/solo", { pack: ONE_PIECE });
    expect(await screen.findByRole("heading", { name: "Solo practice" })).toBeInTheDocument();
    expect(within(screen.getByRole("navigation", { name: "Game" })).getByRole("link", { name: "Play" })).toHaveAttribute("aria-current", "page");
    await userEvent.click(screen.getByRole("link", { name: "← Play" }));
    await waitFor(() => expect(where(ui).pathname).toBe("/hub"));
    await act(() => ui.router.navigate({ to: "/play/$mode", params: { mode: "ranked" } }));
    await waitFor(() => expect(where(ui).pathname).toBe("/hub"));
  });

  it("shows no top bar on Welcome, and the top bar on Home, Apps and Profile", async () => {
    const ui = app("/welcome");
    expect(await screen.findByRole("heading", { name: /Welcome to/ })).toBeInTheDocument();
    expect(screen.queryByRole("navigation", { name: "Main" })).toBeNull();
    for (const to of ["/", "/apps", "/profile"] as const) {
      await act(() => ui.router.navigate({ to }));
      expect(await screen.findByRole("navigation", { name: "Main" })).toBeInTheDocument();
    }
  });

  it("keeps the publisher note in the Home header and the dock below the entire game shelf", async () => {
    app("/");
    const dock = await screen.findByRole("navigation", { name: "More" });
    const header = screen.getByRole("navigation", { name: "Main" });
    expect(header).toHaveTextContent("Unofficial; not affiliated with any card game publisher.");
    const shelf = screen.getByRole("heading", { name: "Your games" }).closest(".home-library")!;
    expect(shelf.nextElementSibling).toContainElement(dock);
    expect(dock.closest(".home-library")).toBeNull();
  });

  it("keeps Settings and Community reachable from Home", async () => {
    const ui = app("/");
    await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
    await waitFor(() => expect(where(ui).pathname).toBe("/settings"));
    await userEvent.click(within(mainNav()).getByRole("link", { name: "TCGgym home" }));
    await userEvent.click(await screen.findByRole("button", { name: "Community" }));
    await waitFor(() => expect(where(ui).pathname).toBe("/apps"));
  });
});

describe("the top bar", () => {
  it("has the logo (to Home) and the Beta chip", async () => {
    const ui = app("/settings");
    const bar = await screen.findByRole("navigation", { name: "Main" });
    expect(within(bar).getByText("Beta")).toBeInTheDocument();
    expect(within(bar).queryByRole("navigation", { name: "Game" })).toBeNull();
    await userEvent.click(within(bar).getByRole("link", { name: "TCGgym home" }));
    await waitFor(() => expect(where(ui).pathname).toBe("/"));
  });

  it("shows a guest card with Sign in and no bounty pill", async () => {
    app("/hub", { status: null, pack: ONE_PIECE });
    const bar = await screen.findByRole("navigation", { name: "Main" });
    expect(await within(bar).findByRole("button", { name: "Sign in" })).toBeInTheDocument();
    expect(within(bar).getByRole("button", { name: "Profile: Guest" })).toBeInTheDocument();
    expect(within(bar).queryByText("฿")).toBeNull();
  });

  it("shows the signed-in user's initial and name, linking to Profile", async () => {
    app("/", { status: karan });
    const card = await within(await bar()).findByRole("button", { name: "Profile: karan" });
    expect(card).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(card);
    expect(screen.getByRole("navigation", { name: "Account" })).toBeVisible();
    expect(card).toHaveTextContent("Kkaran");
    expect(within(mainNav()).queryByRole("button", { name: "Sign in" })).toBeNull();
  });

  it("dismisses the account dropdown without changing the page, tab, scroll or pending choices", async () => {
    const ui = app("/hub?tab=settings", { status: karan, pack: ONE_PIECE });
    const phases = await screen.findByRole("switch", { name: "Show turn phases" });
    await userEvent.click(phases);
    const main = document.getElementById("main")!;
    main.scrollTop = 125;
    const avatar = await within(await bar()).findByRole("button", { name: "Profile: karan" });
    await userEvent.click(avatar);
    expect(screen.getByRole("navigation", { name: "Account" })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    expect(avatar).toHaveFocus();
    expect(screen.queryByRole("navigation", { name: "Account" })).toBeNull();
    expect(where(ui).pathname).toBe("/hub");
    expect(where(ui).search).toEqual({ tab: "settings" });
    expect(main.scrollTop).toBe(125);
    expect(phases).not.toBeChecked();
    await userEvent.click(avatar);
    await userEvent.click(screen.getByRole("link", { name: "Your profile" }));
    await screen.findByRole("heading", { name: "Your profile" });
    await userEvent.click(screen.getByRole("button", { name: "← Back" }));
    await waitFor(() => expect(where(ui).pathname).toBe("/hub"));
    expect(where(ui).search).toEqual({ tab: "settings" });
    expect(main.scrollTop).toBe(125);
  });

  it("ignores legacy header hiding preferences during a match", async () => {
    const ui = app("/");
    await enterTestGame();
    await startTestMatch();
    const wrapper = document.querySelector(".match-top-bar")!;
    expect(wrapper).not.toHaveAttribute("data-auto-hide");
    act(() => ui.services.settings.getState().set({ autoHideTopBar: true }));
    expect(wrapper).not.toHaveAttribute("data-auto-hide");
    expect(document.querySelector(".top-bar-notch, .top-bar-edge")).toBeNull();
  });

  it("shows the bounty only on that game's pages, with its own currency, as Coming soon for now", async () => {
    expect(BOUNTY_PILL).toBe("soon");
    const ui = app("/hub", { status: karan, pack: ONE_PIECE });
    await within(await bar()).findByRole("button", { name: "Profile: karan" });
    const pill = within(mainNav()).getByText("฿").closest(".bounty-pill")!;
    expect(pill).toHaveAttribute("aria-disabled", "true");
    expect(pill).toHaveTextContent(/Coming soon/);
    expect(pill.textContent).not.toMatch(/\d/);
    expect(pill.closest("a")).toBeNull();
    for (const [to, shown] of [["/hub?tab=stats", true], ["/play/builtin", true], ["/", false], ["/apps", false], ["/profile", false], ["/settings", false]] as const) {
      await act(() => ui.router.history.push(to));
      await waitFor(() => expect(!!within(mainNav()).queryByText("฿")).toBe(shown));
    }
  });

  it("has no bounty pill in a game without one", async () => {
    app("/hub", { status: karan, pack: GIN });
    await within(await bar()).findByRole("button", { name: "Profile: karan" });
    expect(within(mainNav()).queryByText("฿")).toBeNull();
  });

  it("asks the native side for the account once, even when the account card asks too", async () => {
    const ui = app("/settings", { status: karan });
    await screen.findByText("TCGgym account");
    await within(mainNav()).findByRole("button", { name: "Profile: karan" });
    expect(ui.account).toHaveBeenCalledTimes(1);
  });

  it("follows sign-out from the account card", async () => {
    const statuses: (AccountStatus | null)[] = [karan, null];
    const account = vi.fn<Account>(async () => statuses.shift() ?? null);
    const store = createAccountStore(account);
    await store.account!({ type: "status" });
    expect(store.store.getState().status).toEqual(karan);
    await store.account!({ type: "sign_out" });
    expect(store.store.getState().status).toBeNull();
  });

  it("makes initials from the name", () => {
    expect(initials("karan")).toBe("K");
    expect(initials("Nico  Robin")).toBe("NR");
    expect(initials("  ")).toBe("?");
  });
});

describe("shared pieces", () => {
  it("Sheet closes on outside click, ✕ and Esc, and keeps Tab inside", async () => {
    const onClose = vi.fn();
    render(<Sheet title="Pick" onClose={onClose} actions={<button type="button">Cancel</button>}><button type="button">One</button></Sheet>);
    const dialog = screen.getByRole("dialog", { name: "Pick" });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    await userEvent.tab();
    await userEvent.tab();
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    await userEvent.tab();
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: "One" }));
    expect(onClose).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    await userEvent.keyboard("{Escape}");
    await userEvent.click(screen.getByTestId("sheet-backdrop"));
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it("ComingSoon shows its label and keeps what it wraps out of reach", async () => {
    const click = vi.fn();
    render(<ComingSoon label="Bounty: coming soon"><button type="button" onClick={click}>Join the queue</button></ComingSoon>);
    expect(screen.getByText("Bounty: coming soon")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Join the queue" })).toBeNull();
    expect(screen.getByText("Bounty: coming soon").closest("[aria-disabled]")).toHaveAttribute("aria-disabled", "true");
  });
});

describe("first launch and signing in", () => {
  it("shows Welcome once to a guest, and Play as a guest goes Home for good", async () => {
    const ui = app("/", { status: null, firstLaunch: true });
    await waitFor(() => expect(where(ui).pathname).toBe("/welcome"));
    await userEvent.click(await screen.findByRole("button", { name: "Play as a guest" }));
    await waitFor(() => expect(where(ui).pathname).toBe("/"));
    expect(localStorage.getItem("tcggym.welcomeSeen")).toBe("1");
  });

  it("opens Discord once from Welcome and allows an explicit retry after an error", async () => {
    let attempts = 0;
    let signedIn = false;
    const ui = app("/", { firstLaunch: true, account: async (a) => {
      if (a.type === "discord") {
        if (++attempts === 1) throw Error("Browser unavailable");
        signedIn = true;
      }
      return signedIn ? karan : null;
    } });
    await userEvent.click(await screen.findByRole("button", { name: "Sign in with Discord" }));
    const sheet = await screen.findByRole("dialog", { name: "Sign in" });
    await within(sheet).findByText(/Browser unavailable/);
    expect(attempts).toBe(1);
    await userEvent.click(within(sheet).getByRole("button", { name: "Sign in with Discord" }));
    await within(await bar()).findByRole("button", { name: "Profile: karan" });
    expect(attempts).toBe(2);
    expect(where(ui).pathname).toBe("/");
    expect(ui.account).not.toHaveBeenCalledWith({ type: "cancel" });
  });

  it("lets a first-time guest retry a failed account check and reach Welcome", async () => {
    let attempts = 0;
    const ui = app("/", { firstLaunch: true, account: async () => {
      if (++attempts === 1) throw Error("Keychain unavailable");
      return null;
    } });
    await userEvent.click(await screen.findByRole("button", { name: "Retry account check" }));
    await waitFor(() => expect(where(ui).pathname).toBe("/welcome"));
    expect(attempts).toBe(2);
  });

  it("can retry again from Profile and restore an existing account", async () => {
    let attempts = 0;
    const ui = app("/", { account: async () => {
      if (++attempts < 3) throw Error("Account check failed");
      return karan;
    } });
    await userEvent.click(await screen.findByRole("button", { name: "Profile: Guest" }));
    await userEvent.click(screen.getByRole("link", { name: "Your profile" }));
    await screen.findByText(/couldn’t check your account/);
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    await within(await bar()).findByRole("button", { name: "Profile: karan" });
    expect(where(ui).pathname).toBe("/profile");
    expect(attempts).toBe(3);
  });

  it("skips Welcome for someone already signed in", async () => {
    const ui = app("/", { status: karan, firstLaunch: true });
    await within(await bar()).findByRole("button", { name: "Profile: karan" });
    expect(where(ui).pathname).toBe("/");
    expect(localStorage.getItem("tcggym.welcomeSeen")).toBe("1");
  });

  it("keeps an existing Discord account signed in after signing out and returning from the browser", async () => {
    let signedIn = true;
    let finish!: () => void;
    const browser = new Promise<void>((resolve) => { finish = resolve; });
    const ui = app("/profile", { account: async (a) => {
      if (a.type === "sign_out") signedIn = false;
      if (a.type === "cancel") return null;
      if (a.type === "discord") {
        await browser;
        signedIn = true;
      }
      return signedIn ? karan : null;
    } });
    await userEvent.click(await screen.findByRole("button", { name: "Sign out" }));
    await userEvent.click(await screen.findByRole("button", { name: "Sign in with Discord" }));
    const sheet = await screen.findByRole("dialog", { name: "Sign in" });
    await within(sheet).findByText(/Continue in your browser/);
    expect(within(sheet).queryByRole("button", { name: "Sign in with Discord" })).toBeNull();
    expect(ui.account.mock.calls.filter(([a]) => a.type === "discord")).toHaveLength(1);
    finish();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(ui.services.account.getState().status?.public_id).toBe(karan.public_id);
    expect(ui.account).not.toHaveBeenCalledWith({ type: "cancel" });
    expect(await screen.findByRole("button", { name: "Sign out" })).toBeInTheDocument();
  });

  it("stops a pending browser sign-in when the sheet is dismissed and allows a retry", async () => {
    let cancel!: () => void;
    const first = new Promise<null>((resolve) => { cancel = () => resolve(null); });
    let attempts = 0;
    const ui = app("/", { account: async (a) => {
      if (a.type === "cancel") cancel();
      if (a.type === "discord") return ++attempts === 1 ? first : karan;
      return null;
    } });
    const start = async () => {
      await userEvent.click(await within(await bar()).findByRole("button", { name: "Sign in" }));
      const sheet = await screen.findByRole("dialog", { name: "Sign in" });
      await userEvent.click(within(sheet).getByRole("button", { name: "Sign in with Discord" }));
    };
    await start();
    await userEvent.click(await screen.findByRole("button", { name: "Not now" }));
    expect(ui.account).toHaveBeenCalledWith({ type: "cancel" });
    await start();
    await within(await bar()).findByRole("button", { name: "Profile: karan" });
    expect(ui.account.mock.calls.filter(([a]) => a.type === "cancel")).toHaveLength(1);
  });

  it("does not discard a session when a cancellation acknowledgement arrives late", async () => {
    let finish!: () => void;
    const ack = new Promise<null>((resolve) => { finish = () => resolve(null); });
    const ui = app("/", { account: async (a) => a.type === "cancel" ? ack : a.type === "discord" ? karan : null });
    await within(await bar()).findByRole("button", { name: "Sign in" });
    const account = ui.services.platform.account!;
    const pending = account({ type: "cancel" });
    await act(async () => { await account({ type: "discord" }); });
    await act(async () => { finish(); await pending; });
    expect(ui.services.account.getState().status?.public_id).toBe(karan.public_id);
  });

  it("signs in with Discord only, then asks for the agreement before closing", async () => {
    const fresh = { ...karan, accepted: false, online: false };
    let state: AccountStatus | null = null;
    const ui = app("/", { account: async (a) => {
      if (a.type === "discord") state = fresh;
      if (a.type === "accept") state = { ...fresh, accepted: true, online: true };
      return state;
    } });
    await userEvent.click(await within(await bar()).findByRole("button", { name: "Sign in" }));
    const sheet = screen.getByRole("dialog", { name: "Sign in" });
    expect(within(sheet).queryByLabelText("Email")).toBeNull();
    await userEvent.click(within(sheet).getByRole("button", { name: "Sign in with Discord" }));
    const terms = await screen.findByRole("dialog", { name: "Before you go online" });
    const accept = within(terms).getByRole("button", { name: "Accept and continue" });
    expect(accept).toBeDisabled();
    await userEvent.click(within(terms).getByLabelText(/13 or older/));
    await userEvent.click(accept);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(ui.account).toHaveBeenCalledWith({ type: "accept", terms: "terms-draft-1", privacy: "privacy-draft-1", confirmed: true });
    expect(await within(mainNav()).findByRole("button", { name: "Profile: karan" })).toBeInTheDocument();
  });

  it("Profile shows the read-only Discord username and email, signs out, and keeps the rest Coming soon", async () => {
    const ui = app("/profile", { status: { ...karan, email: "karan@example.invalid" } });
    expect(await screen.findByText("karan@example.invalid")).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.getByText("Delete account: coming soon")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Sign out" }));
    expect(ui.account).toHaveBeenCalledWith({ type: "sign_out" });
  });
});

describe("Home", () => {
  it("has the shelf with a game directory entry point, the version line and the dock, and no developer hint", async () => {
    app("/", { status: null });
    expect(await screen.findByRole("button", { name: "Test game" })).toHaveClass("shelf-tile");
    expect(screen.getByRole("heading", { name: "Your games" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add a game" })).toBeEnabled();
    const dock = screen.getByRole("navigation", { name: "More" });
    const buttons = within(dock).getAllByRole("button");
    expect(buttons).toHaveLength(3);
    ["Community", "Saved games", "Settings"].forEach((label, i) => expect(buttons[i]).toHaveAccessibleName(label));
    expect(screen.queryByTestId("private-pack-hint")).toBeNull();
    expect(screen.queryByRole("button", { name: "Load a game folder" })).toBeNull();
  });
});

describe("Apps", () => {
  const listing = { id: "x", name: "Example", maker: "Maker", games: ["onepiece"], description: "Says what it does.", action: { label: "Join the waitlist", link: "https://example.invalid/wait" } };

  it("lists the built-in opponent first, then the directory, and only the built-in one offline", async () => {
    expect(await loadApps(undefined)).toEqual({ apps: BUNDLED_APPS, online: false });
    expect(await loadApps(async () => { throw new Error("offline"); })).toEqual({ apps: BUNDLED_APPS, online: false });
    const up = await loadApps(async () => [listing, { ...BUNDLED_APPS[0]!, name: "Copy" }]);
    expect(up.apps.map((a) => a.name)).toEqual(["Built-in opponent", "Example"]);
  });

  it("offers Website only on listings with an approved homepage and uses the matching opener", async () => {
    const openProgramLink = vi.fn(async () => {});
    const openLink = vi.fn(async () => {});
    const app = { ...listing, link_domains: ["example.org"], homepage: "https://example.org/" };
    renderApp({ path: "/apps", platform: { openProgramLink, openLink, appsDirectory: async () => [
      { ...app, program: "sample" }, { ...app, id: "tool", homepage: "https://tools.example.org/" },
      { ...app, id: "wrong", homepage: "https://otherexample.org/" }, { ...listing, id: "missing" },
    ] } });
    const links = await screen.findAllByRole("link", { name: "Visit website ↗" });
    expect(links).toHaveLength(2);
    await userEvent.click(links[0]!);
    expect(openProgramLink).toHaveBeenCalledWith("sample", app.homepage);
    expect(openLink).not.toHaveBeenCalled();
    await userEvent.click(links[1]!);
    expect(openLink).toHaveBeenCalledWith("https://tools.example.org/");
  });

  it("uses the app directory's game IDs for packs outside the included games", async () => {
    renderApp({ path: "/apps?from=hub&game=pebble", platform: {
      appsDirectory: async () => [listing, { ...listing, id: "pebble-1", name: "Pebble helper", games: ["pebble"] }],
    } });
    expect(await screen.findByRole("heading", { name: /Pebble helper/ })).toBeVisible();
    expect(screen.getByRole("button", { name: "pebble", pressed: true })).toBeVisible();
    expect(screen.queryByRole("heading", { name: /Example/ })).toBeNull();
  });

  it("starts the filter on the game you came from, opens the listing's link natively, and goes back there", async () => {
    const openLink = vi.fn(async () => {});
    const ui = renderApp({ path: "/apps?from=hub&game=onepiece", platform: { openLink,
      appsDirectory: async () => [listing, { ...listing, id: "g", name: "Gin helper", games: ["gin-rummy"] }] } });
    act(() => ui.services.library.getState().select(ONE_PIECE));
    expect(await screen.findByRole("heading", { name: /Example/ })).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "Show listings for" })).getByRole("button", { name: "One Piece", pressed: true })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: /Built-in opponent/ })).toBeNull();
    expect(screen.queryByRole("heading", { name: /Gin helper/ })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Join the waitlist" }));
    expect(openLink).toHaveBeenCalledWith("https://example.invalid/wait");
    await userEvent.click(screen.getByRole("button", { name: "All games" }));
    expect(screen.getByRole("heading", { name: /Gin helper/ })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /Back to Play/ }));
    await waitFor(() => expect(where(ui).pathname).toBe("/hub"));
  });

  it("goes back Home when opened from Home, showing all games", async () => {
    const ui = renderApp({ path: "/apps" });
    expect(await screen.findByRole("button", { name: "All games", pressed: true })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Back to Home" }));
    await waitFor(() => expect(where(ui).pathname).toBe("/"));
  });
});
