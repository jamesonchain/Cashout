import { describe, expect, it } from "vitest";
import { binByTime, groupRuns, parseTime, percentile, sizeOrder, timeAgo } from "./accuracy";

const sample = (time: string, error: number) => ({ quote_at: `2026-12-05 ${time}+00`, error_bps: error });

describe("accuracy helpers", () => {
  it("parses Postgres text timestamps as UTC", () => {
    expect(parseTime("2026-12-05 14:27:07+00")).toBe(Date.UTC(2026, 11, 5, 14, 27, 7));
  });
  it("uses the API nearest rank percentiles", () => {
    expect(percentile([5, 1, 3, 2, 4], 0.5)).toBe(3);
    expect(percentile([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 0.9)).toBe(9);
    expect(percentile([561, 529], 0.5)).toBe(529);
    expect(percentile([561, 529], 0.9)).toBe(561);
    expect(percentile([], 0.5)).toBe(0);
  });
  it("splits runs on gaps", () => {
    const runs = groupRuns([sample("14:12:00", 10), sample("14:13:00", 30), sample("14:20:30", 50), sample("14:21:00", 70), sample("14:22:00", 90)]);
    expect(runs.map((run) => run.count)).toEqual([2, 3]);
    expect(runs[1].median).toBe(70);
  });
  it("bins by window and skips empty windows", () => {
    const bins = binByTime([sample("14:12:00", 10), sample("14:14:59", 30), sample("14:26:00", 50)], 5);
    expect(bins.map((bin) => bin.count)).toEqual([2, 1]);
  });
  it("says how long ago in two units", () => {
    const now = Date.UTC(2026, 11, 8, 23, 30, 0);
    expect(timeAgo(Date.UTC(2026, 11, 5, 14, 29, 3), now)).toBe("3 days 9 hours ago");
    expect(timeAgo(now - 61_000, now)).toBe("1 minute 1 second ago");
    expect(timeAgo(now, now)).toBe("0 seconds ago");
  });
  it("orders size buckets by size", () => {
    expect(["$10,000", "$100", "$1,000"].sort(sizeOrder)).toEqual(["$100", "$1,000", "$10,000"]);
    expect(["$100,000", "unknown", "$5,000", "$25,000", "$100"].sort(sizeOrder)).toEqual(["$100", "$5,000", "$25,000", "$100,000", "unknown"]);
  });
});
