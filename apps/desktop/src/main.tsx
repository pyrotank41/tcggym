import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { RouterProvider } from "@tanstack/react-router";
import { TauriClient } from "@tcggym/engine-client";
import { createServices, ServicesProvider } from "./app/context.tsx";
import { makeRouter } from "./app/router.tsx";
import { isTauri, nativePlatform } from "./platform.ts";
import "@fontsource/barlow-condensed/latin-700.css";
import "./styles.css";
import "./table-room.css";

async function boot() {
  if (!isTauri()) {
    document.getElementById("root")!.textContent = "Open the TCG Gym desktop app to play.";
    return;
  }
  const services = createServices(new TauriClient(), await nativePlatform());
  const router = makeRouter();
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <ServicesProvider services={services}>
        <RouterProvider router={router} />
      </ServicesProvider>
    </StrictMode>,
  );
}
void boot();
