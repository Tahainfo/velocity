import { expect, test, type Page } from "@playwright/test";

const SRV = "http://127.0.0.1:18090";
const APP = "/?bridge=http://127.0.0.1:17890&token=e2e";

test.use({ viewport: { width: 360, height: 740 }, hasTouch: true, isMobile: true });

const tab = (page: Page, name: string) => page.getByRole("navigation", { name: "Tabs" }).getByRole("button", { name }).click();

/** Nothing may be wider than the screen (tables scroll inside their panel). */
async function fits(page: Page, what: string) {
  const w = await page.evaluate(() => {
    const m = document.querySelector("main")!;
    return [m.scrollWidth, m.clientWidth, document.documentElement.scrollWidth, window.innerWidth];
  });
  expect(w[0], `${what}: content width`).toBeLessThanOrEqual(w[1]!);
  expect(w[2], `${what}: page width`).toBeLessThanOrEqual(w[3]!);
}

test("every screen fits a phone and back returns to the last one", async ({ page }) => {
  await page.goto(APP);
  await expect(page.getByRole("navigation", { name: "Main" })).toBeHidden();
  const seen: string[] = [];
  const shot = async (h: string) => {
    await expect(page.getByRole("heading", { level: 1, name: h })).toBeVisible();
    await page.waitForTimeout(400);
    await fits(page, h);
    await page.screenshot({ path: `test-results/phone-${h.toLowerCase().replace(" ", "-")}.png` });
    seen.push(h);
  };
  await shot("Dashboard");
  for (const [name, h] of [["Downloads", "Downloads"], ["Video", "Video extractor"], ["History", "History"]]) {
    await tab(page, name!);
    await shot(h!);
  }
  for (const h of ["Queue", "Performance", "Settings", "Diagnostics"]) {
    await tab(page, "More");
    await tab(page, h);
    await shot(h);
  }
  for (const h of seen.slice(0, -1).reverse()) {
    await page.goBack();
    await expect(page.getByRole("heading", { level: 1, name: h })).toBeVisible();
  }
});

test("add and finish a download, then a video, on a phone", async ({ page }) => {
  await page.goto(APP);
  await tab(page, "Downloads");
  await page.getByLabel("URL", { exact: true }).fill(`${SRV}/file/3000000?seed=77`);
  await page.getByRole("button", { name: "Download", exact: true }).click();
  const row = page.getByTestId("download-row").filter({ hasText: "fixture-77-3000000.bin" });
  await expect(row).toHaveAttribute("data-state", "completed", { timeout: 20_000 });
  await fits(page, "Downloads with a row");
  await expect(row.getByRole("button", { name: "Remove" })).toBeHidden();
  await row.getByRole("button", { name: "More actions" }).click();
  await expect(row.getByRole("button", { name: "Remove" })).toBeVisible();
  await expect(row.getByRole("button", { name: "Show in folder" })).toBeVisible();
  await fits(page, "Downloads with all actions");
  await page.screenshot({ path: "test-results/phone-row.png" });

  await tab(page, "Video");
  await page.getByLabel("Video URL").fill(`${SRV}/static/clip.mp4`);
  await page.getByRole("button", { name: "Inspect" }).click();
  await expect(page.getByTestId("media-title")).toBeVisible({ timeout: 30_000 });
  await fits(page, "Video details");
  await page.screenshot({ path: "test-results/phone-video.png", fullPage: true });
});
