import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { createServices, ServicesProvider } from "../app/context.tsx";
import { testPlatform } from "../test/helpers.tsx";
import { render } from "@testing-library/react";
import { SharedDeckImport } from "./SharedDeckImport.tsx";

const list = "4xF-001\n3xF-002\n2xF-003\n3xF-005";
async function fixture(ready = true) {
  let receive: ((text: string) => void) | undefined;
  const client = new FakeClient();
  const load = vi.spyOn(client, "loadPack").mockResolvedValue({ ...FAKE_PACK, game: "onepiece" });
  const status = vi.fn(async (): Promise<"installed" | "absent"> => "installed");
  const services = createServices(client, testPlatform({
    gameInstallStatus: status, watchDeckLinks: async cb => { receive = cb; },
  }));
  const view = (safe: boolean) => <ServicesProvider services={services}><SharedDeckImport ready={safe}/></ServicesProvider>;
  const ui = render(view(ready));
  await waitFor(() => expect(receive).toBeDefined());
  return { load, status, send: (text: string) => act(() => receive!(text)),
    resume: () => ui.rerender(view(true)), decks: () => services.profile.getState().decks.onepiece ?? [] };
}

it("defers during play and writes only after Save deck", async () => {
  const ui = await fixture(false);
  ui.send(list);
  expect(ui.status).not.toHaveBeenCalled();
  ui.resume();
  expect(await screen.findByLabelText("Deck list")).toHaveValue(list);
  expect(ui.decks()).toHaveLength(0);
  await userEvent.click(screen.getByText("Save deck"));
  expect(ui.decks()).toHaveLength(1);
  expect(screen.queryByLabelText("Deck list")).toBeNull();
});

it("preserves the first preview, cancels safely and blocks unknown cards", async () => {
  const ui = await fixture();
  ui.send(list);
  await screen.findByLabelText("Deck list");
  ui.send("1xUNKNOWN-012");
  expect(screen.getByLabelText("Deck list")).toHaveValue(list);
  await userEvent.click(screen.getByText("Cancel"));
  expect(await screen.findByText("Save deck")).toBeDisabled();
  expect(ui.decks()).toHaveLength(0);
});

it("waits for manual installation and supports retry", async () => {
  const ui = await fixture();
  ui.status.mockResolvedValueOnce("absent");
  ui.send(list);
  const retry = await screen.findByText("Try again");
  expect(ui.load).not.toHaveBeenCalled();
  await userEvent.click(retry);
  expect(await screen.findByLabelText("Deck list")).toHaveValue(list);
});
