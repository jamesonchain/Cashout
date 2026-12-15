import { describe, expect, it } from "vitest";
import { bps, bpsInWords, compactMoney, dexName, money, percent, price, sharePercent } from "./format";

describe("format", () => {
  it("formats dollars for the payslip", () => {
    expect(money(1234.5)).toBe("$1,234.50");
    expect(money(250000.4)).toBe("$250,000");
    expect(money(Number.NaN)).toBe("$0.00");
    expect(compactMoney(3_520_818)).toBe("$3.5M");
    expect(compactMoney(10)).toBe("$10");
    expect(compactMoney(0)).toBe("$0");
  });
  it("keeps small token prices readable", () => {
    expect(price(0.006648)).toBe("$0.006648");
    expect(price(59.98)).toBe("$59.98");
  });
  it("names dexes without dashes", () => {
    expect(dexName("pump-fun")).toBe("Pump.fun");
    expect(dexName("raydium-clmm")).toBe("Raydium CLMM");
    expect(dexName("some-new_dex")).toBe("Some New Dex");
  });
  it("never shows a positive share as zero", () => {
    expect(sharePercent(0.01)).toBe("under 0.1%");
    expect(sharePercent(0)).toBe("0.0%");
    expect(sharePercent(97.86)).toBe("97.9%");
  });
  it("formats errors", () => {
    expect(percent(0.4708)).toBe("0.5%");
    expect(bps(773.6)).toBe("774 bps");
    expect(bpsInWords(63)).toBe("0.63 percent");
    expect(bpsInWords(774)).toBe("7.7 percent");
  });
});
