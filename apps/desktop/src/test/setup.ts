import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach } from "vitest";

afterEach(() => {
  cleanup();
  try {
    localStorage.clear();
  } catch {
    /* no storage in this environment */
  }
});

// jsdom does not implement scrolling; the router asks for it on navigation.
window.scrollTo = () => undefined;

// jsdom has no modal dialogs. Close them on Escape and give focus back, as browsers do.
const opened = new WeakMap<HTMLDialogElement, { before: Element | null; key: (e: KeyboardEvent) => void }>();
beforeEach(() => {
  Object.defineProperties(HTMLDialogElement.prototype, {
    showModal: { configurable: true, writable: true, value(this: HTMLDialogElement) {
      const key = (e: KeyboardEvent) => { if (e.key === "Escape" && !e.defaultPrevented) this.close(); };
      opened.set(this, { before: document.activeElement, key });
      this.addEventListener("keydown", key);
      this.open = true;
    } },
    close: { configurable: true, writable: true, value(this: HTMLDialogElement) {
      if (!this.open) return;
      const { before, key } = opened.get(this) ?? {};
      if (key) this.removeEventListener("keydown", key);
      this.open = false;
      if (before instanceof HTMLElement) before.focus();
      this.dispatchEvent(new Event("close"));
    } },
  });
});
