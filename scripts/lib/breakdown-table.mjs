// Plain text tables for the accuracy breakdown script.

const SIZE = /^\$([\d,]+)$/;

/** Orders size bucket labels by their dollar amount, other labels last. */
export function bySize(left, right) {
  const value = (label) => (SIZE.test(label) ? Number(label.slice(1).replaceAll(",", "")) : Infinity);
  return value(left) - value(right) || left.localeCompare(right);
}

/**
 * Formats a map of group name to { count, median_abs_error_bps, p90_abs_error_bps } as an aligned
 * table, largest group first unless an order function is given.
 */
export function formatTable(title, groups, order) {
  const entries = Object.entries(groups);
  entries.sort(order ? ([a], [b]) => order(a, b) : ([, a], [, b]) => b.count - a.count);
  const rows = [["Group", "Samples", "Median bps", "p90 bps"], ...entries.map(([name, metric]) => [name, String(metric.count), String(Math.round(metric.median_abs_error_bps)), String(Math.round(metric.p90_abs_error_bps))])];
  const widths = rows[0].map((_, column) => Math.max(...rows.map((row) => row[column].length)));
  const line = (row) => row.map((cell, column) => (column === 0 ? cell.padEnd(widths[column]) : cell.padStart(widths[column]))).join("  ");
  return [title, line(rows[0]), ...rows.slice(1).map(line)].join("\n");
}

/** Formats size bucket to median signed error in bps, smallest size first. */
export function formatBias(title, sizes) {
  const entries = Object.entries(sizes).sort(([a], [b]) => bySize(a, b));
  const rows = [["Size", "Median signed bps"], ...entries.map(([size, value]) => [size, `${value > 0 ? "+" : ""}${Math.round(value)}`])];
  const widths = rows[0].map((_, column) => Math.max(...rows.map((row) => row[column].length)));
  return [title, ...rows.map((row) => `${row[0].padEnd(widths[0])}  ${row[1].padStart(widths[1])}`)].join("\n");
}

/** Formats the current model against the baseline, overall and by size. */
export function formatComparison(comparison) {
  const rows = [["Size", "Samples", "Current median", "Baseline median", "Current p90", "Baseline p90"]];
  const add = (label, pair) => rows.push([label, String(pair.current.count), ...[pair.current.median_abs_error_bps, pair.baseline.median_abs_error_bps, pair.current.p90_abs_error_bps, pair.baseline.p90_abs_error_bps].map((value) => String(Math.round(value)))]);
  add("All", comparison);
  for (const [size, pair] of Object.entries(comparison.by_size_bucket).sort(([a], [b]) => bySize(a, b))) add(size, pair);
  const widths = rows[0].map((_, column) => Math.max(...rows.map((row) => row[column].length)));
  return ["Current model against the baseline, same quotes (bps)", ...rows.map((row) => row.map((cell, column) => (column === 0 ? cell.padEnd(widths[column]) : cell.padStart(widths[column]))).join("  "))].join("\n");
}
