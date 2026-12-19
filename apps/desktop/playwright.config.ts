import { defineConfig } from "@playwright/test";
import path from "node:path";
import os from "node:os";

/**
 * End-to-end UI tests against the REAL engine: the React build is served by
 * `vite preview`, talks to `velocity-bridge` (same command contract as the
 * Tauri shell) which downloads from the local fault-injecting bench server.
 */
const root = path.resolve(import.meta.dirname, "../..");
// computed once in the runner process; workers inherit it
process.env.VELOCITY_E2E_DIR ??= path.join(os.tmpdir(), `velocity-e2e-${process.pid}`);
const run = process.env.VELOCITY_E2E_DIR;
const exe = (n: string) => path.join(root, "target", "debug", process.platform === "win32" ? `${n}.exe` : n);

export default defineConfig({
  testDir: "./e2e",
  timeout: 60_000,
  workers: 1,
  fullyParallel: false,
  reporter: [["list"]],
  globalSetup: "./e2e/global-setup.ts",
  use: {
    baseURL: "http://127.0.0.1:4173",
    viewport: { width: 1360, height: 860 },
    screenshot: "only-on-failure",
    colorScheme: "dark",
    // PW_CHANNEL=chrome uses an installed Google Chrome instead of the downloaded Chromium
    ...(process.env.PW_CHANNEL ? { channel: process.env.PW_CHANNEL } : {}),
  },
  webServer: [
    { command: `"${exe("velocity-bench-server")}" --addr 127.0.0.1:18090 --static-root "${path.join(run, "static")}"`, url: "http://127.0.0.1:18090/stats", reuseExistingServer: false },
    { command: `"${exe("velocity-bridge")}" --port 17890 --token e2e --data-dir "${path.join(run, "data")}"`, url: "http://127.0.0.1:17890/invoke/app_info?token=e2e", reuseExistingServer: false, ignoreHTTPSErrors: true },
    { command: "pnpm preview", url: "http://127.0.0.1:4173", reuseExistingServer: false },
  ],
});
