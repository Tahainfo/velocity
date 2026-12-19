/**
 * Captures product screenshots against the real engine (bridge + bench
 * server must be running). Not part of the test suite.
 *   node --experimental-strip-types e2e/screenshots.ts <outDir>
 */
import { chromium } from "@playwright/test";

const out = process.argv[2] ?? "screenshots";
const APP = "http://127.0.0.1:4173/?bridge=http://127.0.0.1:17890&token=shots";
const SRV = "http://127.0.0.1:18090";

const browser = await chromium.launch({ channel: process.env.PW_CHANNEL || undefined });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, colorScheme: "dark" });
const nav = (n: string) => page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: n }).click();
const add = async (url: string) => {
  await page.getByLabel("URL", { exact: true }).fill(url);
  await page.getByRole("button", { name: "Download", exact: true }).click();
  await page.waitForTimeout(250);
};

await page.goto(APP);
await nav("Settings");
await page.getByLabel("Download folder").fill(process.env.SHOTS_DL!);
const sw = page.getByRole("switch", { name: "Allow local network targets" });
if ((await sw.getAttribute("data-state")) !== "checked") await sw.click();
await page.locator("#maxConcurrentDownloads").fill("4");
await page.getByRole("button", { name: "Save changes" }).click();
await page.waitForTimeout(500);
await page.screenshot({ path: `${out}/settings.png` });

await nav("Downloads");
// a finished one for history, then live ones
await add(`${SRV}/file/52428800?seed=7`);
await page.waitForTimeout(3000);
await add(`${SRV}/file/734003200?pool=a&pool_rate=9000000&rate=1500000&latency_ms=30&seed=11`);
await add(`${SRV}/file/1610612736?pool=b&pool_rate=6000000&rate=900000&latency_ms=40&seed=12`);
await add(`${SRV}/file/314572800?pool=c&pool_rate=3000000&latency_ms=60&seed=13`);
await add(`${SRV}/file/2147483648?pool=d&pool_rate=2000000&seed=14`);
await add(`${SRV}/file/104857600?pool=e&pool_rate=2000000&seed=15`);
await page.waitForTimeout(9000);
await page.screenshot({ path: `${out}/downloads.png` });
await nav("Dashboard");
await page.waitForTimeout(5000);
await page.screenshot({ path: `${out}/dashboard.png` });
await nav("Performance");
await page.waitForTimeout(3500);
await page.screenshot({ path: `${out}/performance.png` });
await nav("Queue");
await page.waitForTimeout(800);
await page.screenshot({ path: `${out}/queue.png` });
await nav("Video");
await page.getByLabel("Video URL").fill(`${SRV}/static/clip.mp4`);
await page.getByRole("button", { name: "Inspect" }).click();
await page.getByTestId("media-title").waitFor({ timeout: 30000 });
await page.screenshot({ path: `${out}/extractor.png` });
await nav("History");
await page.waitForTimeout(800);
await page.screenshot({ path: `${out}/history.png` });
await nav("Diagnostics");
await page.waitForTimeout(1500);
await page.screenshot({ path: `${out}/diagnostics.png` });
await nav("Downloads");
await page.getByRole("button", { name: "Pause all" }).click();
await browser.close();
console.log("done");
