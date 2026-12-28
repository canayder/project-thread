import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "tests",
  forbidOnly: !!process.env.CI,
  use: {
    baseURL: "http://127.0.0.1:4173",
    // The size the app's window opens at.
    viewport: { width: 680, height: 520 },
    contextOptions: { reducedMotion: "reduce" },
    // On Windows the app runs on the engine of Edge, which is part of the system.
    channel: process.env.CI ? "msedge" : undefined,
  },
  webServer: {
    command: "npm run build && npm run preview -- --host 127.0.0.1 --port 4173 --strictPort",
    url: "http://127.0.0.1:4173",
    reuseExistingServer: false,
  },
});
