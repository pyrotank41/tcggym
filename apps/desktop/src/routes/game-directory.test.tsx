import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import type { Platform } from "../app/context.tsx";
import { renderApp } from "../test/helpers.tsx";

function renderShelf(installation: Partial<Platform>) {
  const client = new FakeClient();
  client.loadPack = vi.fn(async (source) => {
    if (source.kind === "gin-rummy") return {
      ...FAKE_PACK, game: "gin-rummy", title: "Gin Rummy", pack_id: "gin-rummy",
    };
    return {
      ...FAKE_PACK, game: "onepiece", title: "One Piece TCG", pack_id: "onepiece-ruleset", unofficial: true,
    };
  });
  renderApp({ client, platform: installation });
  return client;
}

async function openDirectory() {
  await userEvent.click(await screen.findByRole("button", { name: "Add a game" }));
  return screen.getByRole("region", { name: "Game directory" });
}

describe("Game directory", () => {
  it("sends a community visitor to install the required game before adding a Play shortcut", async () => {
    renderApp({ path: "/apps", platform: {
      gameInstallStatus: async () => "absent", installGame: async () => {},
      appsDirectory: async () => [{ id: "club", name: "Club", maker: "Maker", games: ["onepiece"], description: "Practice" }],
    } });
    await userEvent.click(await screen.findByRole("button", { name: "Install One Piece first" }));
    expect(await screen.findByRole("heading", { name: "Unofficial One Piece TCG" })).toBeVisible();
    expect(await screen.findByRole("button", { name: "Install" })).toBeEnabled();
  });

  it("shows only Gin Rummy and Add a game on a fresh shelf, then returns to the shelf after download", async () => {
    let finishInstall!: () => void;
    const installGame = vi.fn(() => new Promise<void>((resolve) => { finishInstall = resolve; }));
    const client = renderShelf({ gameInstallStatus: async () => "absent", installGame });
    const shelf = await screen.findByRole("region", { name: "Your games" });
    await within(shelf).findByRole("button", { name: "Gin Rummy" });
    expect(within(shelf).getAllByRole("button").map((button) => button.getAttribute("aria-label") ?? button.textContent)).toEqual([
      "Gin Rummy", "+Add a game",
    ]);
    expect(client.loadPack).not.toHaveBeenCalledWith({ kind: "onepiece" });

    const directory = await openDirectory();
    expect(within(directory).getByRole("heading", { name: "Unofficial One Piece TCG" })).toBeVisible();
    expect(within(directory).getByText(/Verified by TCGgym/)).toBeVisible();
    expect(within(directory).getByText("Built in")).toBeVisible();
    await userEvent.click(await within(directory).findByRole("button", { name: "Install" }));
    expect(within(directory).getByRole("button", { name: "Downloading…" })).toBeDisabled();
    expect(installGame).toHaveBeenCalledTimes(1);
    expect(client.loadPack).not.toHaveBeenCalledWith({ kind: "onepiece" });

    await act(async () => finishInstall());
    expect(await screen.findByRole("button", { name: "Unofficial One Piece TCG" })).toBeVisible();
    expect(screen.queryByRole("region", { name: "Game directory" })).toBeNull();
    expect(screen.getByRole("button", { name: "Add a game" })).toHaveFocus();
  });

  it("offers a restore to legacy users and lets them retry a failed download", async () => {
    const installGame = vi.fn<() => Promise<void>>()
      .mockRejectedValueOnce(new Error("Download interrupted"))
      .mockResolvedValueOnce(undefined);
    renderShelf({ gameInstallStatus: async () => "restore", installGame });

    const directory = await openDirectory();
    expect(within(directory).getByText(/Download the game again/)).toBeVisible();
    await userEvent.click(await within(directory).findByRole("button", { name: "Restore" }));
    expect(within(directory).getByRole("alert")).toHaveTextContent("Download interrupted");
    await userEvent.click(within(directory).getByRole("button", { name: "Restore" }));
    expect(await screen.findByRole("button", { name: "Unofficial One Piece TCG" })).toBeVisible();
    expect(installGame).toHaveBeenCalledTimes(2);
  });

  it("confirms removal and updates the shelf and directory after success", async () => {
    const removeGame = vi.fn(async () => {});
    renderShelf({ gameInstallStatus: async () => "installed", installGame: async () => {}, removeGame });
    expect(await screen.findByRole("button", { name: "Unofficial One Piece TCG" })).toBeVisible();

    const directory = await openDirectory();
    await userEvent.click(within(directory).getByRole("button", { name: "Remove" }));
    const confirmation = within(directory).getByRole("group", { name: "Confirm removal" });
    expect(confirmation).toHaveTextContent("Your saved data stays on this computer.");
    await userEvent.click(within(confirmation).getByRole("button", { name: "Cancel" }));
    expect(removeGame).not.toHaveBeenCalled();

    await userEvent.click(within(directory).getByRole("button", { name: "Remove" }));
    await userEvent.click(within(directory).getByRole("button", { name: "Remove game" }));
    expect(await within(directory).findByRole("button", { name: "Install" })).toBeEnabled();
    expect(removeGame).toHaveBeenCalledTimes(1);
    await userEvent.click(within(directory).getByRole("button", { name: "← Your games" }));
    expect(await screen.findByRole("button", { name: "Gin Rummy" })).toBeVisible();
    expect(screen.queryByRole("button", { name: "Unofficial One Piece TCG" })).toBeNull();
  });

  it("keeps the web client's existing bundled sources when installer methods are unavailable", async () => {
    const client = renderShelf({ native: false });
    expect(await screen.findByRole("button", { name: "One Piece TCG" })).toBeVisible();
    expect(client.loadPack).not.toHaveBeenCalledWith({ kind: "gin-rummy" });
    const directory = await openDirectory();
    expect(within(directory).getByText("Installed")).toBeVisible();
    expect(within(directory).queryByRole("button", { name: "Install" })).toBeNull();
  });
});
