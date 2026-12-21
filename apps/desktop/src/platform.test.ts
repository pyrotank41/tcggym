import { describe, expect, it, vi } from "vitest";

const calls: unknown[][] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (...a: unknown[]) => (calls.push(a), null),
  Channel: class {
    onmessage: (m: unknown) => void = () => undefined;
  },
}));

import { nativePlatform } from "./platform.ts";

describe("nativePlatform", () => {
  it("asks the Rust side to open every dialog (the page holds no dialog permission)", async () => {
    const p = await nativePlatform();
    await p.pickFolder("Pick", "art");
    await p.pickReplayFile();
    await p.pickReplaySavePath("x.replay.json");
    expect(calls).toEqual([
      ["pick_folder", { title: "Pick", purpose: "art" }],
      ["pick_replay_file"],
      ["pick_replay_save_path", { defaultName: "x.replay.json" }],
    ]);
  });

  it("sends the update server address to the Rust updater", async () => {
    calls.length = 0;
    const p = await nativePlatform();
    await p.updater!.check("https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json");
    await p.updater!.restart();
    expect(calls).toEqual([["update_check", { endpoint: "https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json" }], ["update_restart"]]);
  });

  it("sends card art requests to the Rust side by pack id only: the page never holds an address", async () => {
    calls.length = 0;
    const p = await nativePlatform();
    await p.art!.status("pk", "/art");
    await p.art!.start("pk", "", true, () => undefined);
    await p.art!.cancel();
    expect(calls.map((c) => c[0])).toEqual(["art_status", "art_download_start", "art_download_cancel"]);
    expect(calls[0]![1]).toEqual({ packId: "pk", folder: "/art" });
    expect(Object.keys(calls[1]![1] as object).sort()).toEqual(["again", "folder", "onProgress", "packId"]);
  });

  it("syncs shortcut edits through native IPC using listing IDs", async () => {
    calls.length = 0;
    const p = await nativePlatform();
    await p.playShortcuts!("owner");
    await p.playShortcuts!("owner", { listing: "club-table", added: true });
    await p.playShortcuts!("owner", { listing: "club-table", added: false });
    expect(calls).toEqual([
      ["play_shortcuts", { owner: "owner", edit: null }],
      ["play_shortcuts", { owner: "owner", edit: { listing: "club-table", added: true } }],
      ["play_shortcuts", { owner: "owner", edit: { listing: "club-table", added: false } }],
    ]);
  });

  it("asks the Rust side to open a link by its full address (the Rust side checks the allowlist)", async () => {
    calls.length = 0;
    const p = await nativePlatform();
    await p.openLink!("https://tcggym.org/");
    await p.appsDirectory!();
    expect(calls).toEqual([["open_link", { url: "https://tcggym.org/" }], ["apps_directory"]]);
  });
});
