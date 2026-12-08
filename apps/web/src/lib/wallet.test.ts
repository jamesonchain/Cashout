import { describe, expect, it } from "vitest";
import { haircutPct, positionFlag, sortByHaircut } from "./wallet";

const token = (mint: string, paper: number, haircut: number, stuck = 0, status: "priced" | "unpriced" = "priced") => ({ mint, status, paper_usd: paper, haircut_usd: haircut, stuck_usd: stuck });

describe("wallet positions", () => {
  it("labels positions from their own numbers", () => {
    expect(positionFlag(token("So11111111111111111111111111111111111111112", 100, 0)).label).toBe("No haircut by rule");
    expect(positionFlag(token("A", 100, 50, 10)).label).toBe("Stuck value");
    expect(positionFlag(token("A", 100, 20)).tone).toBe("warning");
    expect(positionFlag(token("A", 100, 3)).tone).toBe("caution");
    expect(positionFlag(token("A", 100, 0.5)).label).toBe("Clean exit");
  });
  it("sorts priced positions by dollar haircut and drops unpriced", () => {
    const sorted = sortByHaircut([token("small", 10, 1), token("big", 100, 30), token("x", 0, 0, 0, "unpriced"), token("tie", 200, 1)]);
    expect(sorted.map((item) => item.mint)).toEqual(["big", "tie", "small"]);
  });
  it("handles zero paper value", () => {
    expect(haircutPct({ paper_usd: 0, haircut_usd: 0 })).toBe(0);
  });
});
