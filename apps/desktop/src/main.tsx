import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { RouterProvider } from "@tanstack/react-router";
import { TauriClient } from "@tcggym/engine-client";
import { createServices, ServicesProvider } from "./app/context.tsx";
import { makeRouter } from "./app/router.tsx";
import { isTauri, nativePlatform } from "./platform.ts";
import { blockBrowserControls } from "./lib/browserKeys.ts";
import "@fontsource/barlow-condensed/latin-700.css";
import "./styles.css";
import "./table-room.css";
import "./gym.css";

async function boot() {
  if (!isTauri()) {
    document.getElementById("root")!.textContent = "Open the TCGgym desktop app to play.";
    return;
  }
  if (import.meta.env.PROD) blockBrowserControls();
  const services = createServices(new TauriClient(), await nativePlatform());
  const router = makeRouter();
  // Load the bundled wordmark face before the first screen is painted.
  await document.fonts.load('700 26px "Barlow Condensed"', "TCGgym").catch(() => {});
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <ServicesProvider services={services}>
        <RouterProvider router={router} />
      </ServicesProvider>
    </StrictMode>,
  );
}
void boot();
