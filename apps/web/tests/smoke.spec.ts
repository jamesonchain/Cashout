import { expect, test } from "@playwright/test";

test("landing page has a wallet lookup and attribution", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(page.getByLabel("Check any Solana wallet")).toBeVisible();
  await expect(page.getByText("Powered by CoinGecko API").first()).toBeVisible();
});

test("product navigation reaches accuracy and developers", async ({ page }) => {
  await page.goto("/accuracy");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await page.goto("/developers");
  await expect(page.getByRole("heading", { name: "Main endpoints" })).toBeVisible();
});

test("pasting a wallet shows the payslip", async ({ page }) => {
  await page.goto("/");
  await page.getByLabel("Check any Solana wallet").fill("8CxUEpkDR1orYnk71te4yZDaTXAHi9cxoBC2D8Lwsi8L");
  await page.getByRole("button", { name: "Cash out" }).click();
  await expect(page.locator(".melt")).toBeVisible();
  await expect(page.getByText("Paper value").first()).toBeVisible();
});

test("opening a token and dragging the slider updates the estimate", async ({ page }) => {
  await page.goto("/token/6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump");
  const slider = page.getByRole("slider", { name: /sale size/i });
  await expect(slider).toBeVisible();
  const before = await page.locator(".sim-numbers strong").first().textContent();
  const box = await slider.boundingBox();
  if (!box) throw new Error("slider is not measurable");
  await page.mouse.move(box.x + box.width * 0.2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.9, box.y + box.height / 2);
  await page.mouse.up();
  await expect(slider).not.toHaveAttribute("aria-valuetext", /1,000/);
  await expect(page.locator(".sim-numbers strong").first()).not.toHaveText(before ?? "");
});

test("accuracy page opens", async ({ page }) => {
  await page.goto("/accuracy");
  await expect(page.getByRole("heading", { name: "Can you trust the number?" })).toBeVisible();
});
