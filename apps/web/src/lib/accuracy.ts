export type SampleLike = { quote_at: string; error_bps: number };

/** Postgres text timestamps look like "2026-12-05 14:27:07+00". */
export function parseTime(value: string): number {
  const iso = value.includes("T") ? value : value.replace(" ", "T");
  const normalized = /[+-]\d\d$/.test(iso) ? `${iso}:00` : iso;
  return Date.parse(normalized);
}

/** Nearest rank percentile, the same rule the API uses: the value at rank ceil(p * n). */
export function percentile(values: number[], fraction: number): number {
  if (!values.length) return 0;
  const sorted = [...values].sort((left, right) => left - right);
  const rank = Math.max(1, Math.ceil(Math.round(fraction * 100) * sorted.length / 100));
  return sorted[Math.min(rank, sorted.length) - 1];
}

export type Run = { start: number; end: number; count: number; median: number; p90: number };

/** Splits samples into calibration runs wherever quotes are more than `gapMinutes` apart. */
export function groupRuns(samples: SampleLike[], gapMinutes = 3): Run[] {
  const sorted = [...samples].map((sample) => ({ at: parseTime(sample.quote_at), error: sample.error_bps })).filter((sample) => Number.isFinite(sample.at)).sort((left, right) => left.at - right.at);
  const runs: { at: number; error: number }[][] = [];
  for (const sample of sorted) {
    const current = runs[runs.length - 1];
    if (current && sample.at - current[current.length - 1].at <= gapMinutes * 60_000) current.push(sample);
    else runs.push([sample]);
  }
  return runs.map((run) => {
    const errors = run.map((sample) => sample.error);
    return { start: run[0].at, end: run[run.length - 1].at, count: run.length, median: percentile(errors, 0.5), p90: percentile(errors, 0.9) };
  });
}

/** Samples bucketed into fixed windows for the error over time chart. Empty windows are left out. */
export function binByTime(samples: SampleLike[], minutes: number): Run[] {
  const buckets = new Map<number, number[]>();
  for (const sample of samples) {
    const at = parseTime(sample.quote_at);
    if (!Number.isFinite(at)) continue;
    const key = Math.floor(at / (minutes * 60_000)) * minutes * 60_000;
    buckets.set(key, [...(buckets.get(key) ?? []), sample.error_bps]);
  }
  return [...buckets.entries()].sort(([left], [right]) => left - right).map(([start, errors]) => ({ start, end: start + minutes * 60_000, count: errors.length, median: percentile(errors, 0.5), p90: percentile(errors, 0.9) }));
}

/** "3 days 9 hours ago", "4 minutes 2 seconds ago". Two largest units only. */
export function timeAgo(from: number, now: number): string {
  let seconds = Math.max(0, Math.floor((now - from) / 1000));
  const units: [string, number][] = [["day", 86_400], ["hour", 3_600], ["minute", 60], ["second", 1]];
  const parts: string[] = [];
  for (const [name, size] of units) {
    const count = Math.floor(seconds / size);
    if (count > 0 || (name === "second" && !parts.length)) {
      parts.push(`${count} ${name}${count === 1 ? "" : "s"}`);
      seconds -= count * size;
    }
    if (parts.length === 2) break;
  }
  return `${parts.join(" ")} ago`;
}

/** The dollar amount in a size bucket label such as "$25,000", or Infinity for other labels. */
function bucketDollars(label: string): number {
  const value = Number(label.replace(/[$,]/g, ""));
  return label.startsWith("$") && Number.isFinite(value) ? value : Infinity;
}
export function sizeOrder(left: string, right: string): number {
  return bucketDollars(left) - bucketDollars(right) || left.localeCompare(right);
}
