import { defineConfig, devices } from "@playwright/test";

export default defineConfig({ testDir: "./tests", fullyParallel: true, reporter: "list", use: { baseURL: "http://127.0.0.1:3100", trace: "retain-on-failure" }, webServer: { command: "pnpm --filter @cashout/web dev -p 3100", url: "http://127.0.0.1:3100", reuseExistingServer: !process.env.CI, timeout: 120_000 }, projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }] });
