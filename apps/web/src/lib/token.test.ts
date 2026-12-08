import { describe, expect, it } from "vitest";
import { flagViews, interpolate, sizeFromSlider, sliderFromSize, snapToClean, windowEstimate } from "./token";

// Two real points from the VINE response shape, plus a far point.
const curve = [
  { size_usd: 10, exit_usd: 9.97, haircut_pct: 0.3, stuck_usd: 0, fees_usd: 0.03, price_impact_usd: 0.0 },
  { size_usd: 1000, exit_usd: 995.29, haircut_pct: 0.47, stuck_usd: 0, fees_usd: 3, price_impact_usd: 1.71 },
  { size_usd: 100000, exit_usd: 82000, haircut_pct: 18, stuck_usd: 0, fees_usd: 290, price_impact_usd: 17710 },
];

const baseFlags = { lp_removed_24h_pct: null, thin_pool: false, single_pool_dependence: false, churn: false, pool_age_under_3_days: false, holder_concentration: false, mint_authority_active: false, freeze_authority_active: false, tokenized_stock: false };

describe("token simulator", () => {
  it("returns curve points exactly and reconciles deductions", () => {
    const at = interpolate(curve, 1000);
    expect(at.exit).toBeCloseTo(995.29, 6);
    expect(at.size - at.exit).toBeCloseTo(at.fees + at.impact + at.stuck, 6);
  });
  it("interpolates between points in log size and never beats paper", () => {
    const mid = interpolate(curve, 10_000);
    expect(mid.exit).toBeLessThan(10_000);
    expect(mid.haircutPct).toBeGreaterThan(0.47);
    expect(mid.haircutPct).toBeLessThan(18);
  });
  it("clamps above the curve and scales below it", () => {
    expect(interpolate(curve, 1e9).size).toBe(100000);
    expect(interpolate(curve, 5).exit).toBeCloseTo(4.985, 6);
    expect(interpolate([], 100).exit).toBe(0);
  });
  it("maps the log slider both ways", () => {
    expect(sizeFromSlider(0, 10, 1e6)).toBeCloseTo(10);
    expect(sizeFromSlider(1000, 10, 1e6)).toBeCloseTo(1e6);
    expect(sizeFromSlider(500, 10, 1e6)).toBeCloseTo(3162.28, 1);
    expect(sliderFromSize(3162.28, 10, 1e6)).toBe(500);
  });
  it("snaps near the largest clean exit only", () => {
    expect(snapToClean(10_200, 10_119)).toBe(10_119);
    expect(snapToClean(12_000, 10_119)).toBe(12_000);
  });
  it("splits a slow exit into hourly slices and reports the volume cap", () => {
    const now = windowEstimate(curve, 100_000, 0, 791);
    expect(now.takeHome).toBeCloseTo(82_000);
    const six = windowEstimate(curve, 100_000, 6, 791);
    expect(six.slices).toBe(6);
    expect(six.takeHome).toBeGreaterThan(now.takeHome);
    expect(six.overCap).toBeCloseTo(100_000 / 6 / 791, 6);
    expect(six.hoursUnderCap).toBe(127);
  });
  it("lists raised flags first and treats tokenized stock authorities as neutral", () => {
    const views = flagViews({ ...baseFlags, single_pool_dependence: true, mint_authority_active: true, freeze_authority_active: true });
    expect(views[0].label).toBe("Single pool dependence");
    expect(views.find((view) => view.label === "Active mint and freeze authority")?.tone).toBe("warning");
    const stock = flagViews({ ...baseFlags, mint_authority_active: true, tokenized_stock: true });
    expect(stock.find((view) => view.label.startsWith("Issuer"))?.tone).toBe("neutral");
    expect(stock[0].label).toBe("No risk flags raised");
    expect(flagViews(baseFlags).map((view) => view.label)).toEqual(["No risk flags raised", "LP removal not tracked"]);
  });
});
