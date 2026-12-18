import assert from "node:assert/strict";
import { test } from "node:test";
import { bySize, formatBias, formatTable } from "./breakdown-table.mjs";

test("size buckets sort by dollars with other labels last", () => {
  assert.deepEqual(["$100,000", "other", "$5,000", "$100"].sort(bySize), ["$100", "$5,000", "$100,000", "other"]);
});

test("tables align and put the largest group first", () => {
  const table = formatTable("By DEX", { orca: { count: 2, median_abs_error_bps: 10.4, p90_abs_error_bps: 30 }, pumpswap: { count: 40, median_abs_error_bps: 120.6, p90_abs_error_bps: 1800 } });
  assert.equal(table, ["By DEX", "Group     Samples  Median bps  p90 bps", "pumpswap       40         121     1800", "orca            2          10       30"].join("\n"));
});

test("bias tables show the sign and sort by size", () => {
  const table = formatBias("Bias", { "$100,000": 659.4, "$100": -17 });
  assert.equal(table, ["Bias", "Size      Median signed bps", "$100                    -17", "$100,000               +659"].join("\n"));
});
