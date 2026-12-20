import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { version } from "../../package.json";
import type { PictureSource, SourceEdit } from "../stores/art.ts";
import { managePictures, renderGameSettings } from "../test/helpers.tsx";
import { SOURCE_NOTICE } from "./OnePieceCards.tsx";

const first: PictureSource = { id: "a", name: "Collection", count: 8, updated: 1234, kind: "folder", version: null };
const second: PictureSource = { ...first, id: "b", name: "Event.tcgart", kind: "file", count: 3 };

async function setup(revised = false, guest = false) {
  let list = [first, second];
  const sources = vi.fn(async (_id: string, _folder: string, edit: SourceEdit) => {
    if (edit.type === "move") list = [...list].reverse();
    if (edit.type === "remove") list = list.filter(s => s.id !== edit.id);
    return list;
  });
  const status = { public_id: "player", accepted: true, invited: false, online: true, one_piece: true,
    community_stats: false, card_notice_version: revised ? SOURCE_NOTICE : undefined, card_notice: false };
  const account = vi.fn(async (action: { type: string }) => guest ? null : { ...status, card_notice: action.type === "card_notice" });
  const transfer = vi.fn(async () => 3);
  const noticeVersion = vi.fn(async () => revised ? SOURCE_NOTICE : null);
  const openLink = vi.fn(async (_url: string) => {});
  const ui = renderGameSettings({ account, openLink, art: { sources, transfer, noticeVersion, pictures: vi.fn(async () => null),
    status: vi.fn(), start: vi.fn(), cancel: vi.fn() } });
  await managePictures();
  await screen.findByText("Collection");
  return { ...ui, account, transfer, sources, noticeVersion, openLink };
}

const click = async (name: string) => userEvent.click(await screen.findByRole("button", { name }));
it("moves sources by keyboard, opens the game folder and confirms per-source removal", async () => {
  const ui = await setup();
  await click("Open folder");
  expect(ui.sources).toHaveBeenCalledWith("onepiece-ruleset", "", { type: "open" });
  const handle = screen.getByRole("button", { name: "Move Event.tcgart" });
  handle.focus();
  await userEvent.keyboard("{ArrowUp}");
  await waitFor(() => expect(screen.getAllByRole("listitem")[0]).toHaveTextContent("Event.tcgart"));
  expect(ui.sources).toHaveBeenCalledWith("onepiece-ruleset", "", { type: "move", id: "b", to: "a" });
  expect(ui.services.art.getState().revision).toBe(1);
  await userEvent.click(within(screen.getAllByRole("listitem")[0]!).getByText("Remove"));
  await userEvent.click(within(await screen.findByRole("dialog")).getByText("Remove"));
  await waitFor(() => expect(screen.queryByText("Event.tcgart")).toBeNull());
  expect(screen.getByText("Collection")).toBeVisible();
  expect(ui.sources).toHaveBeenCalledWith("onepiece-ruleset", "", { type: "remove", id: "b" });
});

it("keeps legacy imports unchanged and targets only the selected folder on update", async () => {
  const ui = await setup();
  await userEvent.click(within(screen.getAllByRole("listitem")[0]!).getByText("Update"));
  expect(ui.transfer).toHaveBeenCalledWith("folder", "onepiece-ruleset", "", null, expect.any(Function), "a");
  expect(screen.queryByText("I understand")).toBeNull();
  expect(ui.noticeVersion).not.toHaveBeenCalled();
});

it.each(["Import file", "Use a folder", "Add from link"])("waits for the server's revised acknowledgement for %s", async action => {
  const ui = await setup(true);
  await click("+ Add a source");
  await click(action);
  if (action === "Add from link") {
    fireEvent.change(screen.getByLabelText(/Direct HTTPS/), { target: { value: "https://example.org/images.tcgart" } });
    await click("Download & import");
  }
  const dialog = await screen.findByRole("dialog", { name: "Before you add pictures" });
  expect(dialog).toHaveTextContent("Pictures are stored locally on your computer for personal practice only.");
  expect(dialog).toHaveTextContent("Picture sources may change or become unavailable at any time, including at the request of rights holders.");
  expect(screen.getByText("Confirm")).toBeDisabled();
  expect(ui.transfer).not.toHaveBeenCalled();
  await userEvent.click(screen.getByLabelText("I understand"));
  await click("Confirm");
  expect(ui.account).toHaveBeenCalledWith({ type: "card_notice", notice: SOURCE_NOTICE, confirmed: true });
  expect(ui.transfer).toHaveBeenCalledTimes(1);
});

it("remembers the revised guest notice offline and cancels before a file is picked", async () => {
  const ui = await setup(true, true);
  await click("+ Add a source");
  await click("Import file");
  await click("Cancel");
  expect(ui.transfer).not.toHaveBeenCalled();
  await click("+ Add a source");
  await click("Import file");
  await userEvent.click(await screen.findByLabelText("I understand"));
  await click("Confirm");
  expect(ui.noticeVersion).toHaveBeenCalledTimes(1);
  expect(ui.transfer).toHaveBeenCalledTimes(1);
  await click("+ Add a source");
  await click("Import file");
  expect(ui.transfer).toHaveBeenCalledTimes(2);
  expect(ui.account).not.toHaveBeenCalledWith(expect.objectContaining({ type: "card_notice" }));
});

it("honors a picture shortcut while viewing another game settings page", async () => {
  const ui = await setup();
  await click("Board");
  act(() => ui.services.art.setState({ openPictures: true }));
  await screen.findByText("Collection");
  expect(screen.getByRole("button", { name: "Card pictures" })).toHaveAttribute("aria-current", "page");
  expect(ui.services.art.getState().openPictures).toBe(false);
});

it("uses the revised server notice for the hosted source before the first download", async () => {
  const ui = await setup(true);
  await click("+ Add a source");
  await click("Add pictures");
  const dialog = await screen.findByRole("dialog", { name: "Before you add pictures" });
  expect(dialog).toHaveTextContent("TCGgym is unofficial. All card artwork belongs to its respective rights holders.");
  expect(dialog).toHaveTextContent("Do not sell or redistribute them.");
  const pictures = vi.mocked(ui.services.platform.art!.pictures!);
  expect(pictures).not.toHaveBeenCalled();
  await userEvent.click(within(dialog).getByLabelText("I understand"));
  await userEvent.click(within(dialog).getByText("Confirm"));
  expect(ui.account).toHaveBeenCalledWith({ type: "card_notice", confirmed: true, notice: SOURCE_NOTICE });
  expect(pictures).toHaveBeenCalledWith("install", expect.any(Function));
});

it("opens only this app release’s picture guide without starting an import", async () => {
  const ui = await setup();
  await click("+ Add a source");
  const guide = screen.getByRole("link", { name: "How to make your own pictures" });
  const url = `https://github.com/pyrotank41/tcggym/blob/v${version}/docs/CARD_PICTURES.md`;
  expect(guide).toHaveAttribute("href", url);
  expect(ui.openLink).not.toHaveBeenCalled();
  ui.openLink.mockRejectedValueOnce(new Error("offline"));
  await userEvent.click(guide);
  expect(await screen.findByRole("alert")).toHaveTextContent("Couldn’t open GitHub");
  await userEvent.click(guide);
  expect(ui.openLink.mock.calls).toEqual([[url], [url]]);
  expect(screen.queryByText("Couldn’t open GitHub. Try again.")).toBeNull();
  expect(ui.transfer).not.toHaveBeenCalled();
});
