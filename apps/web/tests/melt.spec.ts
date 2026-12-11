import { expect, test } from "@playwright/test";

const API = process.env.NEXT_PUBLIC_API_URL ?? "http://localhost:8080";
const money = (value: number) => new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", minimumFractionDigits: Math.abs(value) >= 100_000 ? 0 : 2, maximumFractionDigits: Math.abs(value) >= 100_000 ? 0 : 2 }).format(value);

test("the Melt mounts, counts to the API paper value and lands on take home", async ({ page }) => {
  const errors: string[] = [];
  page.on("console", (message) => { if (message.type() === "error") errors.push(message.text()); });
  page.on("pageerror", (error) => errors.push(String(error)));
  await page.goto("/", { waitUntil: "networkidle" });
  const melt = page.locator("section.melt");
  await expect(melt).toBeVisible();
  const paper = Number(await melt.getAttribute("data-paper"));
  const takeHome = Number(await melt.getAttribute("data-take-home"));
  const source = await melt.getAttribute("data-source");
  const address = await melt.getAttribute("data-address");
  expect(paper).toBeGreaterThan(0);

  // When the page used the live API, the number it shows must match what the API says now.
  if (source === "live") {
    const response = await page.request.get(`${API}/v1/wallet/${address}`);
    expect(response.ok()).toBe(true);
    const wallet = (await response.json()) as { paper_total_usd: number };
    // Prices move between the server render and this request; allow two percent.
    expect(Math.abs(wallet.paper_total_usd - paper) / paper).toBeLessThan(0.02);
  }

  // Count up ends at the paper value after 1.2 seconds.
  await page.waitForTimeout(1600);
  await expect(page.locator(".melt-number")).toHaveText(money(paper));

  // Scrolling through the pinned scene melts the number down to take home.
  const height = await page.evaluate(() => window.innerHeight);
  for (let step = 0; step < 16; step += 1) {
    await page.mouse.wheel(0, height * 0.2);
    await page.waitForTimeout(120);
  }
  await page.waitForTimeout(900);
  await expect(page.locator(".melt-number")).toHaveText(money(takeHome));
  await expect(page.locator(".ledger-row.total")).toBeVisible();
  expect(errors).toEqual([]);
});

test("reduced motion shows the final ledger without scrolling", async ({ browser }) => {
  const context = await browser.newContext({ reducedMotion: "reduce" });
  const page = await context.newPage();
  await page.goto("/", { waitUntil: "networkidle" });
  const takeHome = Number(await page.locator("section.melt").getAttribute("data-take-home"));
  await expect(page.locator(".melt-number")).toHaveText(money(takeHome));
  await expect(page.locator(".ledger-row.total")).toBeVisible();
  await context.close();
});
