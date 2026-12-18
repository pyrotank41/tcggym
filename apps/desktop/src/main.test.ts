import { expect, it } from "vitest";

it("does not start a game client or router outside the desktop app", async () => {
  const root = document.createElement("div");
  root.id = "root";
  document.body.appendChild(root);
  try {
    await import("./main.tsx");
    expect(root).toHaveTextContent("Open the TCG Gym desktop app to play.");
    expect(root.children).toHaveLength(0);
  } finally {
    root.remove();
  }
});
