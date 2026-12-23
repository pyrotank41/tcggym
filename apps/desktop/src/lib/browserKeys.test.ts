import { createEvent, fireEvent } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { blockBrowserControls } from "./browserKeys.ts";

let stop = () => {};
afterEach(() => { stop(); document.body.innerHTML = ""; });

const blocked = (target: Element, event: Event) => { fireEvent(target, event); return event.defaultPrevented; };

it("stops a reload and the browser menu, and leaves typing alone", () => {
  document.body.innerHTML = "<p>Table</p><input>";
  stop = blockBrowserControls();
  const table = document.querySelector("p")!, field = document.querySelector("input")!;
  for (const init of [{ key: "F5" }, { key: "F5", ctrlKey: true }, { key: "r", ctrlKey: true }, { key: "R", ctrlKey: true, shiftKey: true }, { key: "r", metaKey: true }])
    expect(blocked(table, createEvent.keyDown(table, init))).toBe(true);
  for (const init of [{ key: "r" }, { key: "c", ctrlKey: true }, { key: "v", ctrlKey: true }])
    expect(blocked(field, createEvent.keyDown(field, init))).toBe(false);
  expect(blocked(table, createEvent.contextMenu(table))).toBe(true);
  expect(blocked(field, createEvent.contextMenu(field))).toBe(false);
});

it("ignores a file dropped on the window, and leaves dragged cards alone", () => {
  document.body.innerHTML = "<p>Table</p>";
  stop = blockBrowserControls();
  const table = document.querySelector("p")!;
  for (const type of ["dragOver", "drop"] as const) {
    expect(blocked(table, createEvent[type](table, { dataTransfer: { types: ["Files"] } }))).toBe(true);
    expect(blocked(table, createEvent[type](table, { dataTransfer: { types: ["text/plain"] } }))).toBe(false);
  }
});
