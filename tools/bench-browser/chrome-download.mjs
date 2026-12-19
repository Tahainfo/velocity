// Native Chrome download for the benchmark lab.
//   node chrome-download.mjs <url> <dir>
// Prints {"ok":true,"seconds":…} where seconds runs from the download being
// triggered to Chrome reporting it finished (browser start-up excluded).
// Uses an installed Google Chrome (channel "chrome") through Playwright.
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(path.join(here, "../../apps/desktop/package.json"));
const { chromium } = require("@playwright/test");

const [url, dir] = process.argv.slice(2);
if (!url || !dir) {
  console.log(JSON.stringify({ ok: false, error: "usage: chrome-download.mjs <url> <dir>" }));
  process.exit(2);
}
const browser = await chromium.launch({ channel: process.env.PW_CHANNEL || "chrome" });
try {
  const ctx = await browser.newContext({ acceptDownloads: true });
  const page = await ctx.newPage();
  const origin = new URL(url).origin;
  await page.goto(`${origin}/stats`); // same-origin page to start the download from
  const t0 = performance.now();
  const [dl] = await Promise.all([
    page.waitForEvent("download", { timeout: 600_000 }),
    page.evaluate((u) => {
      const a = document.createElement("a");
      a.href = u;
      a.download = "out.bin";
      document.body.appendChild(a);
      a.click();
    }, url),
  ]);
  const tmp = await dl.path(); // resolves when Chrome has finished the download
  const seconds = (performance.now() - t0) / 1000;
  const failure = await dl.failure();
  if (failure || !tmp) throw new Error(failure ?? "no file");
  await dl.saveAs(path.join(dir, "out.bin"));
  console.log(JSON.stringify({ ok: true, seconds }));
} catch (e) {
  console.log(JSON.stringify({ ok: false, error: String(e) }));
  process.exitCode = 1;
} finally {
  await browser.close();
}
