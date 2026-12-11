import { describe, expect, it } from "vitest";
import fixture from "../fixtures/demo-wallet.json";
import { meltSteps, odometer, priceVersusExit, ribbonRates, ribbonWidth } from "./melt";
import { money } from "./format";

describe("melt", () => {
  it("peels deductions in order and lands exactly on take home", () => {
    const steps = meltSteps(fixture.wallet);
    expect(steps.map((step) => step.label)).toEqual(["Price impact", "Pool fees", "Stuck value"]);
    expect(steps[0].before).toBe(fixture.wallet.paper_total_usd);
    expect(steps[1].before).toBeCloseTo(steps[0].after, 9);
    expect(steps[2].after).toBe(fixture.wallet.take_home_total_usd);
  });

  it("builds a ribbon that thins where the haircut grows", () => {
    const rates = ribbonRates(fixture.depth.curve, 50);
    expect(rates).toHaveLength(50);
    expect(rates[0]).toBeGreaterThan(0.99);
    expect(rates[49]).toBeLessThan(rates[0]);
    for (let index = 1; index < rates.length; index += 1) expect(rates[index]).toBeLessThanOrEqual(rates[index - 1] + 1e-9);
    expect(ribbonWidth(rates[49], 0, 10)).toBe(10);
    expect(ribbonWidth(rates[49], 1, 10)).toBeCloseTo(10 * rates[49], 9);
  });

  it("compares price with real exit from the same curve", () => {
    const result = priceVersusExit(fixture.depth.curve, 25_000);
    expect(result.exit).toBeLessThan(25_000);
    expect(result.lost + result.exit).toBeCloseTo(25_000, 6);
  });
});

describe("odometer", () => {
  it("keeps the final shape from zero to the end", () => {
    const template = money(144_788.4);
    expect(template).toBe("$144,788");
    expect(odometer(template, 0)).toBe("$000,000");
    expect(odometer(template, 3_120.5)).toBe("$003,121");
    expect(odometer(template, 144_788.4)).toBe("$144,788");
    const cents = money(9_797.34);
    expect(odometer(cents, 0)).toBe("$0,000.00");
    expect(odometer(cents, 9_797.34)).toBe("$9,797.34");
  });
});
