import { expect, test } from "@playwright/test";

const NAV = ["/accuracy", "/registry", "/developers", "/about", "/"];

// One click on each header link must answer within 300 ms: the URL changes and the new page or
// its loading state shows, or the route progress bar starts while the server renders.
test("every nav link answers a single click within 300 ms", async ({ page }) => {
  test.setTimeout(120_000);
  await page.goto("/about");
  await page.waitForLoadState("networkidle");
  for (const href of NAV) {
    const link = page.locator(`nav.chrome-links a[href="${href}"]`);
    await expect(link).toBeVisible();
    const started = Date.now();
    await link.click();
    await page.waitForFunction((target) => {
      const moved = window.location.pathname === target && document.querySelector("main") !== null;
      return moved || document.querySelector(".route-progress.active") !== null;
    }, href, { timeout: 300, polling: 10 });
    const answered = Date.now() - started;
    await expect(page).toHaveURL((url) => url.pathname === href, { timeout: 30_000 });
    await expect(page.locator("main").first()).toBeVisible();
    expect(answered, `${href} answered in ${answered} ms`).toBeLessThan(300);
    await page.waitForLoadState("networkidle");
  }
});
