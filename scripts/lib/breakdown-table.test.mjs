import assert from "node:assert/strict";
import { test } from "node:test";
import { bySize, formatBias, formatComparison, formatTable } from "./breakdown-table.mjs";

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

test("comparison lists the overall row first, then sizes", () => {
  const metric = (count, median, p90) => ({ count, median_abs_error_bps: median, p90_abs_error_bps: p90 });
  const text = formatComparison({ samples: 2, current: metric(2, 20, 90), baseline: metric(2, 40, 300), by_size_bucket: { "$100,000": { current: metric(1, 90, 90), baseline: metric(1, 300, 300) }, "$100": { current: metric(1, 20, 20), baseline: metric(1, 40, 40) } } });
  const lines = text.split("\n");
  assert.equal(lines.length, 5);
  assert.match(lines[2], /^All\s+2\s+20\s+40\s+90\s+300$/);
  assert.match(lines[3], /^\$100\s/);
  assert.match(lines[4], /^\$100,000\s/);
});
