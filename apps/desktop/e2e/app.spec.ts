import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

const SRV = "http://127.0.0.1:18090";
/** app URL with the dev-bridge address and token */
const APP = "/?bridge=http://127.0.0.1:17890&token=e2e";
const dl = () => path.join(process.env.VELOCITY_E2E_DIR!, "downloads");

async function nav(page: Page, name: string) {
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name }).click();
}

async function addUrl(page: Page, url: string) {
  await page.getByLabel("URL", { exact: true }).fill(url);
  await page.getByRole("button", { name: "Download", exact: true }).click();
}

test.describe.configure({ mode: "serial" });

test("settings persist and unlock local test server", async ({ page }) => {
  await page.goto(APP);
  await nav(page, "Settings");
  await page.getByLabel("Download folder").fill(dl());
  await page.getByRole("switch", { name: "Allow local network targets" }).click();
  await page.locator("#maxConcurrentDownloads").fill("2");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByText("Settings saved")).toBeVisible();
  await page.reload();
  await nav(page, "Settings");
  await expect(page.getByLabel("Download folder")).toHaveValue(dl());
  await expect(page.getByRole("switch", { name: "Allow local network targets" })).toHaveAttribute("data-state", "checked");
  await expect(page.locator("#maxConcurrentDownloads")).toHaveValue("2");
});

test("light theme is applied, kept after a restart, and can be undone", async ({ page }) => {
  await page.goto(APP);
  const light = () => page.evaluate(() => document.documentElement.classList.contains("light"));
  expect(await light()).toBe(false);
  for (const theme of ["light", "dark"]) {
    await nav(page, "Settings");
    await page.getByLabel("Theme").selectOption(theme);
    await page.getByRole("button", { name: "Save changes" }).click();
    await expect.poll(light).toBe(theme === "light");
    // before the engine has answered, so without a flash of the other theme
    await page.route("**/invoke/get_settings**", (r) => r.abort());
    await page.reload();
    expect(await light()).toBe(theme === "light");
    await page.unroute("**/invoke/get_settings**");
    await page.reload();
  }
});

test("every screen renders", async ({ page }) => {
  await page.goto(APP);
  for (const [nav_, heading] of [
    ["Dashboard", "Dashboard"],
    ["Downloads", "Downloads"],
    ["Video", "Video extractor"],
    ["Queue", "Queue"],
    ["History", "History"],
    ["Performance", "Performance"],
    ["Settings", "Settings"],
    ["Diagnostics", "Diagnostics"],
  ]) {
    await nav(page, nav_!);
    await expect(page.getByRole("heading", { level: 1, name: heading })).toBeVisible();
  }
  await expect(page.getByText("FFmpeg").first()).toBeVisible();
});

test("download with live progress, pause, resume, complete", async ({ page }) => {
  await page.goto(APP);
  await nav(page, "Downloads");
  await addUrl(page, `${SRV}/file/30000000?pool=d41&pool_rate=4000000&seed=41`);
  const row = page.getByTestId("download-row").filter({ hasText: "fixture-41-30000000.bin" });
  await expect(row).toHaveAttribute("data-state", "downloading", { timeout: 10_000 });
  await expect(row.getByText(/\/s$/).first()).toBeVisible(); // live speed rendered
  await expect(page.getByTestId("sidebar-speed")).not.toHaveText("0 B/s", { timeout: 5000 });
  await row.getByRole("button", { name: "Pause" }).click();
  await expect(row).toHaveAttribute("data-state", "paused", { timeout: 10_000 });
  await row.getByRole("button", { name: "Resume" }).click();
  await expect(row).toHaveAttribute("data-state", "completed", { timeout: 45_000 });
  await nav(page, "History");
  await expect(page.getByTestId("history-row").filter({ hasText: "fixture-41-30000000.bin" })).toBeVisible();
});

test("cancel and blocked URL error", async ({ page }) => {
  await page.goto(APP);
  await nav(page, "Downloads");
  await addUrl(page, `${SRV}/file/80000000?pool=c42&pool_rate=1000000&seed=42`);
  const row = page.getByTestId("download-row").filter({ hasText: "fixture-42-80000000.bin" });
  await expect(row).toHaveAttribute("data-state", "downloading", { timeout: 10_000 });
  await row.getByRole("button", { name: "Cancel" }).click();
  await expect(row).toHaveAttribute("data-state", "cancelled", { timeout: 10_000 });
  await page.getByLabel("URL", { exact: true }).fill("file:///etc/passwd"); // non-http is never submittable
  await expect(page.getByRole("button", { name: "Download", exact: true })).toBeDisabled();
});

test("queue respects concurrency and reorders", async ({ page }) => {
  await page.goto(APP);
  await nav(page, "Queue");
  await expect(page.getByLabel("Simultaneous downloads")).toBeEnabled();
  await page.getByLabel("Simultaneous downloads").selectOption("1");
  await expect(page.getByText("Up to 1 downloads at once")).toBeVisible();
  await nav(page, "Downloads");
  // Deliver the answer to the first add late, after its "downloading" event.
  // It must neither wipe a URL typed meanwhile nor put the row back to "queued".
  await page.route("**/invoke/add_download**", async (route) => {
    const response = await route.fetch();
    await new Promise((r) => setTimeout(r, 1000));
    await route.fulfill({ response });
  }, { times: 1 });
  await addUrl(page, `${SRV}/file/20000000?pool=q51&pool_rate=1000000&seed=51`);
  await addUrl(page, `${SRV}/file/20000001?pool=q52&pool_rate=1000000&seed=52`);
  await nav(page, "Queue");
  const rows = page.getByTestId("queue-row");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText("downloading");
  await expect(rows.nth(1)).toContainText("queued");
  await expect(rows.nth(1)).toContainText("20000001");
  await rows.nth(1).getByRole("button", { name: "Move up" }).click();
  await expect(rows.nth(0)).toContainText("20000001");
  // tidy up so later tests are not throttled by these
  await nav(page, "Downloads");
  await page.getByRole("button", { name: "Pause all" }).click();
});

test("video extractor lists real formats and queues a download", async ({ page }) => {
  await page.goto(APP);
  await nav(page, "Video");
  await page.getByLabel("Video URL").fill(`${SRV}/static/clip.mp4`);
  await page.getByRole("button", { name: "Inspect" }).click();
  await expect(page.getByTestId("media-title")).toBeVisible({ timeout: 30_000 });
  await expect(page.getByRole("radio", { name: "Best available" })).toBeVisible();
  await page.getByRole("radio", { name: "Audio only" }).click();
  await expect(page.getByTestId("media-download")).toContainText("Audio only");
});

test("playlist: choose videos and queue them in one folder", async ({ page }) => {
  await page.goto(APP);
  await nav(page, "Video");
  await page.getByLabel("Video URL").fill(`${SRV}/static/feed.xml`);
  await page.getByRole("button", { name: "Inspect" }).click();
  await expect(page.getByTestId("playlist-title")).toHaveText("Test show", { timeout: 30_000 });
  await expect(page.getByTestId("playlist-entry")).toHaveCount(3);
  await expect(page.getByTestId("playlist-download")).toContainText("Download 3 videos");
  await page.getByRole("checkbox", { name: /Second part/ }).uncheck();
  await page.getByLabel("Playlist quality").selectOption("p480");
  if (process.env.VELOCITY_E2E_SHOTS) await page.screenshot({ path: path.join(process.env.VELOCITY_E2E_SHOTS, "playlist.png") });
  await page.getByTestId("playlist-download").click();
  await expect(page.getByText("2 videos queued")).toBeVisible();
  const rows = page.getByTestId("download-row");
  await expect(rows.filter({ hasText: "First part" })).toHaveAttribute("data-state", "completed", { timeout: 45_000 });
  await expect(rows.filter({ hasText: "Third part" })).toHaveAttribute("data-state", "completed", { timeout: 45_000 });
  await expect(rows.filter({ hasText: "Second part" })).toHaveCount(0);
  expect(fs.readdirSync(path.join(dl(), "Test show"))).toHaveLength(2);
});

test("a web page is explained instead of failing silently", async ({ page }) => {
  await page.goto(APP);
  await nav(page, "Video");
  await page.getByLabel("Video URL").fill(`${SRV}/static/page.html`);
  await page.getByRole("button", { name: "Inspect" }).click();
  const box = page.getByTestId("media-error");
  await expect(box).toContainText("No video found", { timeout: 30_000 });
  await expect(box.getByRole("button", { name: "Save the link as a file" })).toBeVisible();
  if (process.env.VELOCITY_E2E_SHOTS) await page.screenshot({ path: path.join(process.env.VELOCITY_E2E_SHOTS, "error.png") });
  // the same kind of page pasted on the Downloads screen (no file extension) is not saved as a file
  await page.route("**/invoke/inspect_url**", (route) =>
    route.fulfill({ json: { filename: null, totalBytes: null, acceptsRanges: false, resumable: false, contentType: "text/html; charset=utf-8", host: "127.0.0.1", finalUrl: SRV } }),
  );
  await nav(page, "Downloads");
  await addUrl(page, `${SRV}/file/1000?seed=9`);
  await expect(page.getByRole("heading", { level: 1, name: "Video extractor" })).toBeVisible();
  await expect(page.getByLabel("Video URL")).toHaveValue(`${SRV}/file/1000?seed=9`);
});

test("a site that accepts only browsers: the phone points to the Windows version", async ({ browser }) => {
  const phone = "Mozilla/5.0 (Linux; Android 12; Pixel 6) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36";
  for (const [name, userAgent, hint] of [["phone", phone, "The Windows version of VELOCITY may be able to open this link."], ["desktop", undefined, "The yt-dlp that comes with VELOCITY may be able to open this link."]] as const) {
    for (const theme of ["dark", "light"]) {
      const context = await browser.newContext({ userAgent, viewport: name === "phone" ? { width: 360, height: 740 } : { width: 1360, height: 860 } });
      const page = await context.newPage();
      await page.route("**/invoke/media_probe**", (route) =>
        route.fulfill({ status: 400, json: { code: "browser_only", message: "the site refused the request and seems to accept only browsers" } }),
      );
      await page.goto(APP);
      await page.getByRole("navigation", { name: name === "phone" ? "Tabs" : "Main" }).getByRole("button", { name: "Video" }).click();
      await page.getByLabel("Video URL").fill("https://site.example/video/1");
      await page.getByRole("button", { name: "Inspect" }).click();
      const box = page.getByTestId("media-error");
      await expect(box).toContainText("This site refused VELOCITY");
      await expect(box).toContainText(hint);
      await page.evaluate((light) => document.documentElement.classList.toggle("light", light), theme === "light");
      await page.waitForTimeout(300);
      await page.screenshot({ path: `test-results/browser-only-${name}-${theme}.png` });
      await context.close();
    }
  }
});

test("UI stays responsive under concurrent downloads", async ({ page }) => {
  await page.goto(APP);
  await nav(page, "Queue");
  await expect(page.getByLabel("Simultaneous downloads")).toBeEnabled();
  await page.getByLabel("Simultaneous downloads").selectOption("4");
  await expect(page.getByText("Up to 4 downloads at once")).toBeVisible();
  await nav(page, "Downloads");
  for (const s of [61, 62, 63]) {
    await addUrl(page, `${SRV}/file/40000000?pool=r${s}&pool_rate=3000000&seed=${s}`);
    await expect(page.getByText("Added to queue").or(page.getByText("Could not add download")).first()).toBeVisible();
    await expect(page.getByText("Could not add download")).toHaveCount(0);
  }
  await expect(page.locator('[data-testid="download-row"][data-state="downloading"]')).toHaveCount(3, { timeout: 10_000 });
  const times: number[] = [];
  for (let i = 0; i < 6; i++) {
    const t = Date.now();
    await nav(page, i % 2 ? "Downloads" : "Performance");
    await page.getByRole("heading", { level: 1 }).first().waitFor();
    times.push(Date.now() - t);
  }
  times.sort((a, b) => a - b);
  console.log("navigation latency ms (sorted):", times.join(", "));
  expect(times[times.length - 1]).toBeLessThan(1000);
  await nav(page, "Performance");
  await expect(page.getByTestId("perf-download").first()).toBeVisible();
  await nav(page, "Downloads");
  await page.getByRole("button", { name: "Pause all" }).click();
});
