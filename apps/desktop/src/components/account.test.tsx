import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { managePictures, renderApp, renderGameSettings } from "../test/helpers.tsx";
import type { Account, SignInMethods } from "./AccountCard.tsx";
import { CARD_NOTICE, NOTICE_REQUIRED } from "./OnePieceCards.tsx";

const waiting = { public_id: "a".repeat(64), invited: false, accepted: false, online: false, one_piece: false, community_stats: true };

async function enable(account: Account) {
  renderApp({ path: "/settings", platform: { account } });
  await userEvent.click(await screen.findByLabelText(/Show the advanced panel/));
  expect(screen.queryByText("TCGgym account")).toBeNull();
  expect(account).not.toHaveBeenCalled();
  await userEvent.click(screen.getByLabelText("Show developer account controls"));
}

it("asks for one code, requires age and both policies, opens online play without an invitation", async () => {
  const account = vi.fn<Account>().mockResolvedValueOnce(null).mockResolvedValueOnce(null)
    .mockResolvedValueOnce(waiting).mockResolvedValueOnce({ ...waiting, accepted: true, online: true, one_piece: true })
    .mockResolvedValueOnce({ ...waiting, accepted: true, blocked: true })
    .mockResolvedValueOnce(null);
  await enable(account);
  await userEvent.type(await screen.findByLabelText("Email"), "player@example.invalid");
  await userEvent.click(screen.getByText("Send code"));
  expect(account).toHaveBeenLastCalledWith({ type: "email", email: "player@example.invalid" });
  await userEvent.type(await screen.findByLabelText("Email code"), "012345");
  await userEvent.click(screen.getByText("Sign in"));
  expect(account).toHaveBeenLastCalledWith({ type: "verify", email: "player@example.invalid", code: "012345" });
  const accept = await screen.findByText("Accept and continue");
  expect(accept).toBeDisabled();
  await userEvent.click(screen.getByLabelText(/I am 13 or older/));
  await userEvent.click(accept);
  expect(account).toHaveBeenLastCalledWith({ type: "accept", confirmed: true, terms: "terms-draft-1", privacy: "privacy-draft-1" });
  await screen.findByText("Online access enabled.");
  expect(screen.queryByText(/One Piece/)).toBeNull();
  await userEvent.click(screen.getByText("Refresh account"));
  await screen.findByText(/This account can't play online/);
  expect(JSON.stringify(localStorage)).not.toMatch(/example.invalid|012345|aaaaaaa/);
  await userEvent.click(screen.getByText("Sign out"));
  await screen.findByText("Sign in with Discord");
  expect(account).toHaveBeenLastCalledWith({ type: "sign_out" });
});

it("cancels a browser attempt and restores an existing account without repeating the agreement", async () => {
  let cancel = () => {};
  const account = vi.fn<Account>().mockResolvedValueOnce(null)
    .mockImplementationOnce(() => new Promise(resolve => { cancel = () => resolve(null); }))
    .mockImplementationOnce(async () => { cancel(); return null; })
    .mockResolvedValueOnce({ ...waiting, accepted: true, invited: true, online: true, one_piece: true });
  await enable(account);
  await userEvent.click(await screen.findByText("Sign in with Discord"));
  expect(account).toHaveBeenLastCalledWith({ type: "discord" });
  await userEvent.click(await screen.findByText("Cancel"));
  expect(account).toHaveBeenLastCalledWith({ type: "cancel" });
  await userEvent.click(await screen.findByText("Sign in with Discord"));
  await screen.findByText("Online access enabled.");
  expect(screen.queryByText("Accept and continue")).toBeNull();
});

it("saves sharing independently before acceptance and later in Settings", async () => {
  const optedOut = { ...waiting, community_stats: false };
  const account = vi.fn<Account>().mockResolvedValueOnce(waiting)
    .mockResolvedValueOnce(optedOut)
    .mockResolvedValueOnce({ ...optedOut, accepted: true, online: true })
    .mockResolvedValueOnce({ ...waiting, accepted: true, online: true });
  await enable(account);
  const sharing = await screen.findByLabelText(/Include my games against people/);
  expect(sharing).toBeChecked();
  await userEvent.click(screen.getByLabelText(/I am 13 or older/));
  await userEvent.click(sharing);
  expect(account).toHaveBeenLastCalledWith({ type: "community_stats", enabled: false });
  expect(sharing).not.toBeChecked();
  await userEvent.click(screen.getByText("Accept and continue"));
  await screen.findByText(/Online access enabled/);
  expect(sharing).not.toBeChecked();
  await userEvent.click(sharing);
  expect(account).toHaveBeenLastCalledWith({ type: "community_stats", enabled: true });
  expect(sharing).toBeChecked();
});

it("offers the picture download to an uninvited account that accepted the agreement, then removes it offline", async () => {
  const account = vi.fn<Account>()
    .mockResolvedValueOnce({ ...waiting, accepted: true, invited: false, online: true, one_piece: true })
    .mockResolvedValueOnce({ ...waiting, accepted: true, invited: false, online: true, one_piece: true, card_notice: true })
    .mockResolvedValueOnce(null);
  let finish: (v: string) => void = () => {};
  const cards = vi.fn<NonNullable<import("../stores/art.ts").ArtTools["pictures"]>>(async (action, report) => {
    if (action === "activate") return "1.0.0";
    if (action !== "install") return null;
    report({ phase: "Downloading", done: 10, total: 20 });
    return new Promise<string>(resolve => { finish = resolve; });
  });
  const ui = await cardsPanel(account, cards);
  await userEvent.click(await screen.findByText("Add One Piece pictures"));
  await userEvent.click(await screen.findByLabelText("I understand"));
  await userEvent.click(screen.getByRole("button", { name: "Add pictures" }));
  expect(screen.queryByText(/invit/i)).toBeNull();
  expect(screen.queryByText(/request access/i)).toBeNull();
  expect(await screen.findByRole("progressbar", { name: "Downloading" })).toHaveValue(10);
  finish("1.0.0");
  await screen.findByText(/Pictures 1.0.0 installed/);
  await act(async () => { await ui.services.platform.account!({ type: "sign_out" }); });
  expect(screen.queryByText("Update")).toBeNull();
  await userEvent.click(screen.getByText("Remove pictures"));
  await userEvent.click(screen.getByText("Confirm removal"));
  await screen.findByText("Sign in to add One Piece card pictures.");
  expect(screen.queryByText("Add One Piece pictures")).toBeNull();
  expect(cards.mock.calls.map(c => c[0])).toEqual(["status", "install", "activate", "check", "remove"]);
});

describe("sign-in methods follow the account service settings", () => {
  const signedOut = () => vi.fn<Account>().mockResolvedValue(null);
  const show = async (accountMethods: SignInMethods, account = signedOut()) => {
    renderApp({ path: "/settings", platform: { account, accountMethods } });
    await userEvent.click(await screen.findByLabelText(/Show the advanced panel/));
    await userEvent.click(screen.getByLabelText("Show developer account controls"));
    await screen.findByText(/Offline play/);
    return account;
  };
  const discord = () => screen.queryByText("Sign in with Discord");
  const email = () => screen.queryByLabelText("Email");
  const emailPaused = "Email sign-in is paused right now. Use Discord to sign in.";

  it("shows both when both are on, as today", async () => {
    await show(async () => ({ email: true, discord: true }));
    expect(discord()).not.toBeNull();
    expect(email()).not.toBeNull();
    expect(screen.queryByText(/paused/)).toBeNull();
  });

  it("hides the email code when email is off", async () => {
    await show(async () => ({ email: false, discord: true }));
    expect(discord()).not.toBeNull();
    expect(email()).toBeNull();
    expect(screen.queryByText("Send code")).toBeNull();
    expect(screen.getByText(emailPaused)).toBeInTheDocument();
  });

  it("hides Discord when Discord is off", async () => {
    await show(async () => ({ email: true, discord: false }));
    expect(discord()).toBeNull();
    expect(email()).not.toBeNull();
    expect(screen.queryByText(/paused/)).toBeNull();
  });

  it("explains when both are off and keeps offline play", async () => {
    await show(async () => ({ email: false, discord: false }));
    expect(discord()).toBeNull();
    expect(email()).toBeNull();
    expect(screen.getByText("Sign-in is paused right now. Offline play still works.")).toBeInTheDocument();
    expect(screen.queryByText(emailPaused)).toBeNull();
  });

  it("shows both when the settings check fails", async () => {
    await show(() => Promise.reject(new Error("offline")));
    expect(discord()).not.toBeNull();
    expect(email()).not.toBeNull();
  });

  it.each([[null], ["on"], [{}], [{ email: "false", discord: 0 }]])("shows both when the settings answer is malformed: %j", async bad => {
    await show(async () => bad as never);
    expect(discord()).not.toBeNull();
    expect(email()).not.toBeNull();
  });

  it("waits for the check before offering sign-in", async () => {
    let answer: (m: { email: boolean; discord: boolean }) => void = () => {};
    renderApp({ path: "/settings", platform: { account: signedOut(), accountMethods: () => new Promise(r => { answer = r; }) } });
    await userEvent.click(await screen.findByLabelText(/Show the advanced panel/));
    await userEvent.click(screen.getByLabelText("Show developer account controls"));
    await screen.findByText("Checking your account…");
    expect(discord()).toBeNull();
    expect(email()).toBeNull();
    answer({ email: false, discord: true });
    await screen.findByText(emailPaused);
    expect(email()).toBeNull();
  });

  it("gives a friendly error when email is switched off mid-way through a code", async () => {
    const methods = vi.fn<SignInMethods>().mockResolvedValueOnce({ email: true, discord: true })
      .mockResolvedValue({ email: false, discord: true });
    const account = vi.fn<Account>().mockResolvedValueOnce(null).mockResolvedValueOnce(null)
      .mockRejectedValueOnce("Email sign-in was paused before you finished. Use Discord to sign in.");
    await show(methods, account);
    await userEvent.type(screen.getByLabelText("Email"), "player@example.invalid");
    await userEvent.click(screen.getByText("Send code"));
    await userEvent.type(await screen.findByLabelText("Email code"), "012345");
    await userEvent.click(screen.getByText("Sign in"));
    await screen.findByText("Email sign-in was paused before you finished. Use Discord to sign in.");
    expect(screen.queryByLabelText("Email code")).toBeNull();
    expect(email()).toBeNull();
    expect(discord()).not.toBeNull();
    expect(screen.getByText(emailPaused)).toBeInTheDocument();
  });

  it("keeps an existing session signed in when email is off", async () => {
    const account = vi.fn<Account>().mockResolvedValue({ ...waiting, accepted: true, online: true });
    renderApp({ path: "/settings", platform: { account, accountMethods: async () => ({ email: false, discord: false }) } });
    await userEvent.click(await screen.findByLabelText(/Show the advanced panel/));
    await userEvent.click(screen.getByLabelText("Show developer account controls"));
    await screen.findByText(/Online access enabled/);
    expect(screen.queryByText(/paused/)).toBeNull();
    expect(screen.getByText("Sign out")).toBeInTheDocument();
  });
});

it("shows the size before downloading and explains each reason the picture download is closed", async () => {
  const account = vi.fn<Account>().mockResolvedValueOnce(waiting)
    .mockResolvedValueOnce({ ...waiting, accepted: true, blocked: true })
    .mockResolvedValueOnce({ ...waiting, accepted: true, online: true, one_piece: true, card_notice: true });
  const cards = vi.fn<NonNullable<import("../stores/art.ts").ArtTools["pictures"]>>(async action => {
    if (action === "status") return null;
    throw new Error("Too many downloads today. Try again tomorrow.");
  });
  const ui = await cardsPanel(account, cards);
  await screen.findByText("Accept the agreement in Settings to add One Piece card pictures.");
  expect(screen.queryByText("Add One Piece pictures")).toBeNull();
  await act(async () => { await ui.services.platform.account!({ type: "status" }); });
  await screen.findByText("One Piece card pictures aren't available for this account.");
  expect(screen.queryByText("Add One Piece pictures")).toBeNull();
  expect(screen.queryByText(/One Piece card pictures available/)).toBeNull();
  await act(async () => { await ui.services.platform.account!({ type: "status" }); });
  await screen.findByText("The download is about 400 MB.");
  await userEvent.click(screen.getByText("Add One Piece pictures"));
  await screen.findByText("Too many downloads today. Try again tomorrow.");
});

const ready = { ...waiting, accepted: true, online: true, one_piece: true };
type Cards = NonNullable<import("../stores/art.ts").ArtTools["pictures"]>;
async function cardsPanel(account: Account, cards: Cards) {
  const ui = renderGameSettings({ account, art: { pictures: cards, status: vi.fn(), start: vi.fn(), cancel: vi.fn() } });
  await managePictures();
  return ui;
}

it("shows the card notice before the first download; Cancel downloads nothing; Add needs the tick", async () => {
  const account = vi.fn<Account>().mockResolvedValueOnce(ready).mockResolvedValueOnce({ ...ready, card_notice: true });
  const cards = vi.fn<Cards>(async action => action === "install" || action === "activate" ? "1.0.0" : null);
  await cardsPanel(account, cards);
  await userEvent.click(await screen.findByText("Add One Piece pictures"));
  const dialog = await screen.findByRole("dialog", { name: "Before you add the One Piece card pictures" });
  expect(dialog).toHaveTextContent("TCGgym is an unofficial practice tool. It is not affiliated with, endorsed or sponsored by Bandai or the One Piece rights holders.");
  expect(dialog).toHaveTextContent(/Card pictures belong to their respective owners. They.re provided for personal practice only. Don.t sell or redistribute them./);
  const add = screen.getByRole("button", { name: "Add pictures" });
  expect(add).toBeDisabled();
  expect(screen.getByText("Add One Piece pictures")).toBeDisabled();
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(cards.mock.calls.map(c => c[0])).toEqual(["status"]);
  expect(account).toHaveBeenCalledTimes(1);
  // The game credit stays in the section when the download notice closes.
  expect(screen.getByText(/TCGgym is unofficial and does not own the artwork/)).toBeVisible();

  await userEvent.click(screen.getByText("Add One Piece pictures"));
  // Ticking starts unticked again after Cancel.
  expect(screen.getByRole("button", { name: "Add pictures" })).toBeDisabled();
  await userEvent.click(screen.getByLabelText("I understand"));
  expect(screen.getByRole("button", { name: "Add pictures" })).toBeEnabled();
  await userEvent.click(screen.getByRole("button", { name: "Add pictures" }));
  expect(account).toHaveBeenLastCalledWith({ type: "card_notice", notice: "card-notice-1", confirmed: true });
  await screen.findByText(/Pictures 1.0.0 installed/);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(cards.mock.calls.map(c => c[0])).toEqual(["status", "install", "activate", "check"]);
  expect(CARD_NOTICE).toBe("card-notice-1");
});

it("downloads nothing when the notice can't be recorded", async () => {
  const account = vi.fn<Account>().mockResolvedValueOnce(ready)
    .mockRejectedValueOnce(new Error("Could not record the card notice. Check for updates and try again."));
  const cards = vi.fn<Cards>(async () => null);
  await cardsPanel(account, cards);
  await userEvent.click(await screen.findByText("Add One Piece pictures"));
  await userEvent.click(await screen.findByLabelText("I understand"));
  await userEvent.click(screen.getByRole("button", { name: "Add pictures" }));
  await screen.findByText("Could not record the card notice. Check for updates and try again.");
  expect(screen.getByRole("dialog")).toBeInTheDocument();
  expect(cards.mock.calls.map(c => c[0])).toEqual(["status"]);
});

it("checks on opening Card pictures and never offers an update on a failed or current check", async () => {
  const account = vi.fn<Account>().mockResolvedValue(ready);
  const cards = vi.fn<Cards>().mockResolvedValueOnce("1.0.0").mockRejectedValueOnce("offline").mockResolvedValue(null);
  await cardsPanel(account, cards);
  await screen.findByText("Couldn’t check for updates.");
  expect(screen.queryByText("Update")).toBeNull();
  expect(screen.queryByText("Up to date")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "General" }));
  await managePictures();
  expect(await screen.findByText("Up to date")).toBeVisible();
  expect(screen.queryByText("Update")).toBeNull();
  expect(cards.mock.calls.map(c => c[0])).toEqual(["status", "check", "check"]);
});

it("remembers the accepted notice for the first download and for updates", async () => {
  const account = vi.fn<Account>().mockResolvedValue({ ...ready, card_notice: true });
  let installed: string | null = null;
  const cards = vi.fn<Cards>(async action => {
    if (action === "check") return installed === "1.0.0" ? "1.1.0" : null;
    if (action === "install") return "1.0.0";
    if (action === "stage") return "1.1.0";
    if (action === "activate") installed = installed ? "1.1.0" : "1.0.0";
    return installed;
  });
  await cardsPanel(account, cards);
  await userEvent.click(await screen.findByText("Add One Piece pictures"));
  await screen.findByText(/Pictures 1.0.0 installed/);
  await userEvent.click(await screen.findByText("Update"));
  await screen.findByText(/Pictures 1.1.0 installed/);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(account).not.toHaveBeenCalledWith(expect.objectContaining({ type: "card_notice" }));
  expect(cards.mock.calls.map(c => c[0])).toEqual(["status", "install", "activate", "check", "stage", "activate", "check"]);
});

it("shows the notice again when the server asks for a newer version, including before an update", async () => {
  // Accepted card-notice-1 earlier; the server now wants a newer notice.
  const account = vi.fn<Account>().mockResolvedValue({ ...ready, card_notice: true });
  let asked = false;
  const cards = vi.fn<Cards>(async action => {
    if (action === "status") return "1.0.0";
    if (action === "check") return asked ? null : "1.1.0";
    if (!asked) { asked = true; throw new Error(NOTICE_REQUIRED); }
    return "1.1.0";
  });
  await cardsPanel(account, cards);
  await userEvent.click(await screen.findByText("Update"));
  await screen.findByRole("dialog", { name: "Before you add the One Piece card pictures" });
  expect(screen.queryByText(NOTICE_REQUIRED)).toBeNull();
  await userEvent.click(screen.getByLabelText("I understand"));
  await userEvent.click(screen.getByRole("button", { name: "Add pictures" }));
  expect(account).toHaveBeenLastCalledWith({ type: "card_notice", notice: CARD_NOTICE, confirmed: true });
  await screen.findByText(/Pictures 1.1.0 installed/);
  expect(cards.mock.calls.map(c => c[0])).toEqual(["status", "check", "stage", "stage", "activate", "check"]);
});
