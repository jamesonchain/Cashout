import { createRequire } from "node:module";
import { mkdir } from "node:fs/promises";
import { resolve } from "node:path";
import type { Page } from "@playwright/test";

const require = createRequire(import.meta.url);
const { chromium } = require(resolve(process.cwd(), "apps/web/node_modules/@playwright/test")) as typeof import("@playwright/test");

const app = process.env.NEXT_PUBLIC_SITE_URL;
const api = process.env.NEXT_PUBLIC_API_URL;
const output = resolve(process.cwd(), "docs/clips");
const wallet = process.env.DEMO_WALLET;
const mint = "6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump";
const sizes = [
  { name: "1920x1080", width: 1920, height: 1080 },
  { name: "1080x1350", width: 1080, height: 1350 },
] as const;

type Clip = { name: string; path: string; prepare: (page: Page) => Promise<void> };

if (!app || !api || !wallet) throw new Error("Set NEXT_PUBLIC_SITE_URL, NEXT_PUBLIC_API_URL, and DEMO_WALLET before capturing clips.");

const clips: Clip[] = [
  { name: "melt", path: "/", prepare: async (page) => { await page.locator("section.melt").waitFor(); await page.waitForTimeout(1500); await page.mouse.wheel(0, await page.evaluate(() => window.innerHeight * 2.2)); await page.waitForTimeout(3500); } },
  { name: "payslip", path: `/wallet/${wallet}`, prepare: async (page) => { await page.locator("section.payslip").waitFor(); await page.waitForTimeout(2500); } },
  { name: "slider", path: `/token/${mint}`, prepare: async (page) => { const slider = page.locator("#size-slider"); await slider.waitFor(); const box = await slider.boundingBox(); if (!box) throw new Error("The token slider has no layout box."); await page.mouse.move(box.x + box.width * 0.2, box.y + box.height / 2); await page.mouse.down(); await page.mouse.move(box.x + box.width * 0.9, box.y + box.height / 2, { steps: 20 }); await page.mouse.up(); await page.waitForTimeout(1000); } },
  { name: "accuracy", path: "/accuracy", prepare: async (page) => { await page.locator("main.accuracy-page").waitFor(); await page.waitForTimeout(1000); } },
];

async function capture(clip: Clip, size: (typeof sizes)[number]) {
  const browser = await chromium.launch();
  const context = await browser.newContext({ viewport: { width: size.width, height: size.height }, recordVideo: { dir: output, size: { width: size.width, height: size.height } } });
  const page = await context.newPage();
  await page.goto(`${app}${clip.path}`, { waitUntil: "networkidle" });
  await clip.prepare(page);
  await page.waitForTimeout(500);
  const video = page.video();
  await context.close();
  await browser.close();
  if (!video) throw new Error(`No video was recorded for ${clip.name}.`);
  await video.saveAs(resolve(output, `${clip.name}-${size.name}.webm`));
  console.log(`${clip.name}-${size.name}.webm`);
}

async function main() {
  await mkdir(output, { recursive: true });
  const health = await fetch(`${api.replace(/\/$/, "")}/healthz`);
  if (!health.ok) throw new Error("The configured API health check did not pass.");
  for (const size of sizes) for (const clip of clips) await capture(clip, size);
}

void main();
