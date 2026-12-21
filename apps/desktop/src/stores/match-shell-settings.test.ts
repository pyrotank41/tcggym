import { beforeEach, expect, it } from "vitest";
import { createSettingsStore } from "./settings.ts";

beforeEach(() => localStorage.clear());
it("defaults to a visible top bar and three-quarter layout C, preserving saved choices", () => {
  const settings = createSettingsStore();
  settings.getState().selectPack("onepiece");
  expect(settings.getState()).toMatchObject({ autoHideTopBar: false, allowUndo: false, logLayout: "adjustable", logHeight: "three-quarters" });
  settings.getState().set({ autoHideTopBar: true, logLayout: "split", logHeight: "half" });
  const restored = createSettingsStore();
  restored.getState().selectPack("onepiece");
  expect(restored.getState()).toMatchObject({ autoHideTopBar: true, logLayout: "split", logHeight: "half" });
  restored.getState().selectPack("another");
  expect(restored.getState()).toMatchObject({ autoHideTopBar: false, logLayout: "adjustable", logHeight: "three-quarters" });
});
it("keeps explicit full-log and older short-log preferences", () => {
  localStorage.setItem("tcggym.settings.game.full", JSON.stringify({ logLayout: "full", logHeight: "full" }));
  localStorage.setItem("tcggym.settings.game.legacy", JSON.stringify({ halfLog: true, previewBelowLog: true }));
  const settings = createSettingsStore();
  settings.getState().selectPack("full");
  expect(settings.getState()).toMatchObject({ logLayout: "full", logHeight: "full" });
  settings.getState().selectPack("legacy");
  expect(settings.getState()).toMatchObject({ logLayout: "split", logHeight: "half" });
});
