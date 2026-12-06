import { expect, test } from "@playwright/test";

test("landing page has a wallet lookup and attribution", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(page.getByLabel("Check any Solana wallet")).toBeVisible();
  await expect(page.getByText("Data by CoinGecko API").first()).toBeVisible();
});

test("product navigation reaches accuracy and developers", async ({ page }) => {
  await page.goto("/accuracy");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await page.goto("/developers");
  await expect(page.getByText("Endpoints")).toBeVisible();
});
