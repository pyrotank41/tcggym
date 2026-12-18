import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { render } from "@testing-library/react";
import { RouterProvider } from "@tanstack/react-router";
import { FakeClient, type EngineClient } from "@tcggym/engine-client";
import { createServices, ServicesProvider, type Platform, type Services } from "../app/context.tsx";
import { createMemoryHistory, makeRouter } from "../app/router.tsx";

export const testPlatform = (over: Partial<Platform> = {}): Platform => ({
  native: true,
  pickFolder: async () => null,
  pickReplayFile: async () => null,
  pickReplaySavePath: async () => null,
  ...over,
});

export function renderApp(opts: { path?: string; client?: EngineClient; platform?: Partial<Platform> } = {}) {
  const client = opts.client ?? new FakeClient();
  const services = createServices(client, testPlatform(opts.platform), { programDelayMs: 0 });
  const router = makeRouter(createMemoryHistory({ initialEntries: [opts.path ?? "/"] }));
  const utils = render(
    <ServicesProvider services={services}>
      <RouterProvider router={router} />
    </ServicesProvider>,
  );
  return { ...utils, services, client: client as FakeClient, router };
}

export function renderWith(ui: React.ReactNode, services?: Services) {
  const s = services ?? createServices(new FakeClient(), testPlatform(), { programDelayMs: 0 });
  return { ...render(<ServicesProvider services={s}>{ui}</ServicesProvider>), services: s };
}

export async function enterTestGame() {
  await userEvent.click(await screen.findByRole("button", { name: "Test game" }));
  await screen.findByRole("heading", { name: "Program match" });
}
