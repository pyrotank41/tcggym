import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type PackInfo } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { CardFace } from "./CardFace.tsx";
import type { ArtOutcome, ArtProgress, ArtTools } from "../stores/art.ts";
import { renderApp, renderGameSettings, renderWith } from "../test/helpers.tsx";
import { createServices } from "../app/context.tsx";
import { testPlatform } from "../test/helpers.tsx";

const withSource: PackInfo = { ...FAKE_PACK, art: "player-source", art_source: { title: "Example images", notice: "Card images belong to their owners. They are downloaded to your computer only.", extension: "png", max_bytes_per_image: 3145728 } };
const total = FAKE_PACK.cards.length;

const outcome = (over: Partial<ArtOutcome> = {}): ArtOutcome => ({ total, downloaded: total, skipped: 0, failed: 0, failed_ids: [], first_error: null, cancelled: false, folder: "/data/card-art/fake-pack", default_folder: true, ...over });

/** A fake shell: records calls, lets the test finish the download when it wants. */
function fakeTools(present = 0) {
  const calls: { folder: string; again: boolean }[] = [];
  let finish: (o: ArtOutcome) => void = () => undefined;
  let report: (p: ArtProgress) => void = () => undefined;
  let cancelled = 0;
  let have = present;
  const tools: ArtTools = {
    status: async () => ({ total, present: have }),
    start: (_p, folder, again, onProgress) => {
      calls.push({ folder, again });
      report = onProgress;
      return new Promise<ArtOutcome>((res) => {
        finish = (o) => {
          have = o.downloaded + o.skipped;
          res(o);
        };
      });
    },
    cancel: async () => {
      cancelled++;
    },
  };
  return { tools, calls, finish: (o: ArtOutcome) => finish(o), report: (p: ArtProgress) => report(p), cancelled: () => cancelled };
}

function open(tools: ArtTools | undefined, path = "/hub?tab=settings", pack: PackInfo | null = withSource) {
  const client = new FakeClient();
  const ui = renderApp({ path, client, platform: { art: tools } });
  if (pack) act(() => {
    ui.services.library.setState({ pack });
    if (path.includes("settings")) ui.services.art.setState({ openPictures: true });
  });
  return ui;
}

describe("Game settings > Card pictures", () => {
  it("shows the source and notice, asks before downloading, and nothing starts until the player says yes", async () => {
    const f = fakeTools();
    open(f.tools);
    expect(await screen.findByText("Example images")).toBeInTheDocument();
    expect(screen.getByText(/belong to their owners/)).toBeInTheDocument();
    await screen.findByText("No card pictures on this computer yet.");
    await userEvent.click(screen.getByRole("button", { name: "Get card art" }));
    const dlg = screen.getByRole("dialog");
    expect(within(dlg).getByText(/belong to their owners/)).toBeInTheDocument();
    expect(within(dlg).getByText(/Example images/)).toBeInTheDocument();
    expect(f.calls).toHaveLength(0);
    await userEvent.click(within(dlg).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(f.calls).toHaveLength(0);
  });

  it("the confirm box is keyboard friendly: focus starts on Cancel, Escape closes it, Tab stays inside", async () => {
    const f = fakeTools();
    open(f.tools);
    await userEvent.click(await screen.findByRole("button", { name: "Get card art" }));
    const dlg = screen.getByRole("dialog");
    expect(dlg).toHaveAttribute("aria-modal", "true");
    expect(within(dlg).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await userEvent.tab();
    expect(within(dlg).getByRole("button", { name: "Download" })).toHaveFocus();
    await userEvent.tab();
    expect(within(dlg).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(f.calls).toHaveLength(0);
  });

  it("shows progress with a cancel button, then the result with a retry", async () => {
    const f = fakeTools();
    const ui = open(f.tools);
    await userEvent.click(await screen.findByRole("button", { name: "Get card art" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Download" }));
    expect(f.calls).toEqual([{ folder: "", again: false }]);
    const bar = await screen.findByRole("progressbar", { name: "Card art download" });
    act(() => f.report({ total: 10, done: 4, downloaded: 3, skipped: 0, failed: 1 }));
    await waitFor(() => expect(bar).toHaveAttribute("aria-valuenow", "40"));
    expect(screen.getByText("4 of 10 done, 1 failed")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Get card art" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(f.cancelled()).toBe(1);
    await act(async () => f.finish(outcome({ total: 214, downloaded: 212, failed: 2, failed_ids: ["A", "B"], first_error: "not found on the server (404)" })));
    expect(await screen.findByText("212 of 214 downloaded, 2 failed.")).toBeInTheDocument();
    expect(screen.getByText(/not found on the server \(404\)/)).toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).toBeNull();
    // the folder the app made is remembered as the art folder
    expect(ui.services.settings.getState().artFolder).toBe("/data/card-art/fake-pack");
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(f.calls[1]).toEqual({ folder: "/data/card-art/fake-pack", again: false });
    await act(async () => f.finish(outcome({ total: 214, downloaded: 2, skipped: 212 })));
    expect(await screen.findByText("214 of 214 downloaded, 0 failed.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  });

  it("says when a run was stopped, and reports an error in plain words", async () => {
    const f = fakeTools();
    const first = open(f.tools);
    await userEvent.click(await screen.findByRole("button", { name: "Get card art" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Download" }));
    await act(async () => f.finish(outcome({ total: 100, downloaded: 40, cancelled: true })));
    expect(await screen.findByText("Stopped. 40 of 100 card pictures are ready.")).toBeInTheDocument();
    first.unmount();
    const failing: ArtTools = { ...f.tools, start: async () => Promise.reject("a card art download is already running") };
    const ui = open(failing);
    await userEvent.click(await screen.findByRole("button", { name: "Get card art" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Download" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("already running");
    expect(screen.getByRole("button", { name: "Try again" })).toBeInTheDocument();
    ui.unmount();
  });

  it("offers Download again only when pictures exist, and its box says they will be replaced", async () => {
    const none = fakeTools(0);
    const a = open(none.tools);
    await screen.findByText("No card pictures on this computer yet.");
    expect(screen.queryByRole("button", { name: "Download again" })).toBeNull();
    a.unmount();
    const some = fakeTools(5);
    open(some.tools);
    expect(await screen.findByText(`5 of ${total} card pictures are on this computer.`)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Download again" }));
    expect(within(screen.getByRole("dialog")).getByText(/will be replaced/)).toBeInTheDocument();
    await userEvent.click(within(screen.getByRole("dialog")).getAllByRole("button")[1]!);
    expect(some.calls).toEqual([{ folder: "", again: true }]);
  });

  it("keeps the own-folder option, and says so plainly when there is no source or no desktop app", async () => {
    const ui = renderGameSettings({ art: fakeTools().tools, pickFolder: async () => "/example/art" }, FAKE_PACK);
    await userEvent.click(await screen.findByText("Card pictures"));
    expect(await screen.findByText(/does not name a place to get card pictures/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Get card art" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Use a folder" }));
    await waitFor(() => expect(ui.services.settings.getState().artFolder).toBe("/example/art"));
    ui.unmount();
    renderGameSettings({ art: undefined, native: false }, FAKE_PACK);
    await userEvent.click(await screen.findByText("Card pictures"));
    expect(await screen.findByText("Getting card art needs the desktop app.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Use a folder" })).toBeDisabled();
  });

  it("has no unexplained jargon in what it says", async () => {
    open(fakeTools().tools);
    const card = (await screen.findByText("Picture sources")).closest("details")!;
    expect(card.textContent).not.toMatch(/https|URL|template|magic|extension|HTTP/i);
  });
});

describe("Game hub art prompt", () => {
  it("shows one line only when the pack has a source and the folder has no art", async () => {
    const f = fakeTools(0);
    const ui = open(f.tools, "/hub", withSource);
    expect(await screen.findByTestId("art-prompt")).toHaveTextContent("Card art not downloaded yet. Get it in Game settings");
    await userEvent.click(screen.getByRole("button", { name: "Get it in Game settings" }));
    await screen.findByText("Card pictures");
    ui.unmount();
    // art present: no prompt
    open(fakeTools(3).tools, "/hub", withSource);
    await screen.findByRole("region", { name: "Ways to play" });
    await waitFor(() => expect(screen.queryByTestId("art-prompt")).toBeNull());
  });

  it("never shows for a pack without a source, or without the desktop app", async () => {
    open(fakeTools(0).tools, "/hub", null);
    await screen.findByText(/Choose a game to open its hub/);
    expect(screen.queryByTestId("art-prompt")).toBeNull();
  });

  it("not without the desktop app", async () => {
    open(undefined, "/hub", withSource);
    await screen.findByRole("region", { name: "Ways to play" });
    expect(screen.queryByTestId("art-prompt")).toBeNull();
  });
});

describe("cards without a picture", () => {
  const info = FAKE_PACK.cards[0]!;
  const services = (cardArt: () => Promise<string | null>) => {
    const client = new FakeClient();
    client.cardArt = cardArt;
    const s = createServices(client, testPlatform(), { programDelayMs: 0 });
    s.settings.getState().set({ artFolder: "/art" });
    return s;
  };

  it("fall back to the drawn face when the file is missing, unreadable, or art is not set up", async () => {
    for (const art of [async () => null, async () => Promise.reject(new Error("not a real png image"))]) {
      const { container, unmount } = renderWith(<CardFace info={info} pack={withSource} size="md" />, services(art));
      await act(async () => undefined);
      expect(container.querySelector("img")).toBeNull();
      expect(container.querySelector("svg")).not.toBeNull();
      expect(container.textContent).toContain(info.name);
      unmount();
    }
    const { container } = renderWith(<CardFace info={info} pack={withSource} size="md" />, services(async () => "data:image/png;base64,AAAA"));
    await waitFor(() => expect(container.querySelector("img")).not.toBeNull());
  });
});

describe("portable artwork", () => {
  it("keeps the folder with the other picture actions and can stop using it without touching the files", async () => {
    const { tools } = fakeTools();
    const folders: string[] = [];
    tools.library = async (_id, folder) => {
      folders.push(folder);
      return { game: "onepiece", present: 3, total: 3, shared: 0, missing: [] };
    };
    tools.pictures = async action => action === "status" ? "1.0.0" : null;
    const path = "/example/Card pictures";
    let choice: string | null = null;
    const ui = renderGameSettings({ art: tools, pickFolder: async () => choice });
    await userEvent.click(await screen.findByText("Card pictures"));
    const use = await screen.findByRole("button", { name: "Use a folder" });
    const row = use.parentElement!;
    expect(row).toContainElement(screen.getByRole("button", { name: "Add from link" }));
    expect(row).toContainElement(screen.getByRole("button", { name: "Import file" }));
    expect(screen.getByText("Pictures in your folder are used first, matched by card number.")).toBeVisible();
    expect(screen.queryByText(/Personal folder|Installed card art/)).toBeNull();
    await userEvent.click(use);
    expect(screen.queryByText("Stop using folder")).toBeNull();
    choice = path;
    await userEvent.click(use);
    expect(await screen.findByText(path)).toBeVisible();
    expect(folders.at(-1)).toBe(path);
    await userEvent.click(screen.getByRole("button", { name: "Stop using folder" }));
    expect(folders.at(-1)).toBe("");
    expect(ui.services.settings.getState().artFolder).toBe("");
    expect(screen.queryByText(path)).toBeNull();
    expect(screen.queryByText("Stop using folder")).toBeNull();
    const section = screen.getByText("Picture sources").closest("details")!;
    expect(section.lastElementChild).toHaveTextContent("Toei Animation");
    expect(within(section).getAllByText(/TCGgym is unofficial/)).toHaveLength(1);
    expect(section).not.toHaveTextContent(/Card pictures and names belong|comes with the app/);
  });

  it("credits the rights holders, shows missing art and requires confirmation before downloading", async () => {
    const { tools } = fakeTools();
    let ready = false;
    const requests: unknown[] = [];
    tools.library = async () => ({ game: "onepiece", present: ready ? 3 : 2, total: 3, shared: 0,
      missing: ready ? [] : ["FIX-003"] });
    tools.transfer = async (action, pack, folder, link, report) => {
      requests.push([action, link]);
      report({ phase: "Verifying", done: 1, total: 3 });
      ready = true;
      return 3;
    };
    open(tools, "/hub?tab=settings", { ...withSource, game: "onepiece" });
    expect(await screen.findByText(/does not own the artwork/)).toBeVisible();
    expect(screen.getByText(/Bandai/)).toHaveTextContent("Toei Animation");
    expect(screen.getByText("2 of 3 ready")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Add from link" }));
    const field = screen.getByLabelText("Package link");
    await userEvent.type(field, "http://unknown.test/file.tcgart");
    expect(screen.getByRole("button", { name: "Download & import" })).toBeDisabled();
    await userEvent.clear(field);
    await userEvent.type(field, "https://art.example/file.tcgart");
    expect(screen.getByText("art.example")).toBeVisible();
    expect(requests).toEqual([]);
    await userEvent.click(screen.getByRole("button", { name: "Download & import" }));
    expect(await screen.findByText("3 of 3 ready")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Import file" }));
    await userEvent.click(screen.getByText("Share a package"));
    await userEvent.click(screen.getByRole("button", { name: "Export package" }));
    expect(requests).toEqual([["download", "https://art.example/file.tcgart"], ["import", null], ["export", null]]);
  });
});
