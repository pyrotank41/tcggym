import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Tauri expects a fixed port and no screen clearing so its own messages stay visible.
export default defineConfig(({ mode }) => ({
  plugins: [{
    name: "signed-desktop-runtime",
    generateBundle() {
      const runtime = process.env.TCGGYM_NATIVE_ID;
      if (runtime && mode === "production") this.emitFile({ type: "asset", fileName: "runtime.txt", source: runtime });
    },
  }, react(), tailwindcss()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1" },
  build: { target: "safari15", sourcemap: false },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    css: false,
  },
}));
