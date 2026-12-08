"use client";

import { AxisBottom, AxisLeft } from "@visx/axis";
import { Group } from "@visx/group";
import { Measured } from "@/app/components/use-width";
import { scaleBand, scaleLinear, scaleLog, scaleTime } from "@visx/scale";
import { Line, LinePath } from "@visx/shape";
import { useMemo, useState } from "react";
import type { AccuracySample } from "@/app/components/api";
import type { Run } from "@/lib/accuracy";
import { bps, compactMoney, money } from "@/lib/format";
import { shortAddress } from "@/lib/address";

const AXIS = { stroke: "#2a2f38", tickStroke: "#2a2f38" };
const tickLabel = () => ({ fill: "#8a93a0", fontSize: 11, fontFamily: "var(--font-geist-mono), monospace" });
const BUCKET_FILL: Record<string, string> = { "$100": "rgba(244,241,234,.35)", "$1,000": "rgba(244,241,234,.62)", "$10,000": "rgba(244,241,234,.95)" };

/** Readable log ticks: 1, 3, 10, 30, ... inside the domain. */
function logTicks(low: number, high: number): number[] {
  const ticks: number[] = [];
  for (let power = Math.floor(Math.log10(low)); power <= Math.ceil(Math.log10(high)); power += 1) {
    for (const step of [1, 3]) {
      const value = step * 10 ** power;
      if (value >= low && value <= high) ticks.push(value);
    }
  }
  return ticks;
}

function sampleName(sample: AccuracySample): string {
  return sample.symbol ?? shortAddress(sample.mint);
}

function Scatter({ samples, width }: { samples: AccuracySample[]; width: number }) {
  const height = Math.min(460, Math.max(300, width * 0.62));
  const margin = { top: 16, right: 16, bottom: 48, left: 78 };
  const inner = { width: Math.max(10, width - margin.left - margin.right), height: height - margin.top - margin.bottom };
  const values = samples.flatMap((sample) => [sample.predicted_exit_usd, sample.quoted_exit_usd]).filter((value) => value > 0);
  const low = Math.max(1, Math.min(...values) * 0.7);
  const high = Math.max(...values) * 1.3;
  const x = scaleLog({ domain: [low, high], range: [0, inner.width] });
  const y = scaleLog({ domain: [low, high], range: [inner.height, 0] });
  const [active, setActive] = useState<AccuracySample | null>(null);
  const points = useMemo(() => samples.filter((sample) => sample.predicted_exit_usd > 0 && sample.quoted_exit_usd > 0).map((sample) => ({ sample, cx: x(sample.predicted_exit_usd), cy: y(sample.quoted_exit_usd) })), [samples, x, y]);
  function onMove(event: React.PointerEvent<SVGRectElement>) {
    const box = event.currentTarget.getBoundingClientRect();
    const px = event.clientX - box.left;
    const py = event.clientY - box.top;
    let best: AccuracySample | null = null;
    let bestDistance = 24 * 24;
    for (const point of points) {
      const distance = (point.cx - px) ** 2 + (point.cy - py) ** 2;
      if (distance < bestDistance) { bestDistance = distance; best = point.sample; }
    }
    setActive(best);
  }
  return (
    <>
      <svg width={width} height={height} role="img" aria-label={`Scatter of ${samples.length} predictions against Jupiter quotes on log scales. Points on the dashed line are exact.`}>
        <Group left={margin.left} top={margin.top}>
          <Line from={{ x: x(low), y: y(low) }} to={{ x: x(high), y: y(high) }} stroke="#8a93a0" strokeDasharray="5 6" strokeWidth={1} />
          {points.map(({ sample, cx, cy }) => (
            <circle key={`${sample.mint}-${sample.size_usd}-${sample.quote_at}`} cx={cx} cy={cy} r={active === sample ? 6 : 3.6} fill={BUCKET_FILL[sample.size_usd >= 10_000 ? "$10,000" : sample.size_usd >= 1_000 ? "$1,000" : "$100"]} stroke={active === sample ? "#f4f1ea" : "none"} />
          ))}
          <AxisBottom top={inner.height} scale={x} tickValues={logTicks(low, high).filter((_, index, list) => width >= 500 || index % 2 === 0 || index === list.length - 1)} tickFormat={(value) => compactMoney(Number(value))} {...AXIS} tickLabelProps={tickLabel} label="Our prediction" labelOffset={14} labelProps={{ fill: "#8a93a0", fontSize: 11, textAnchor: "middle" }} />
          <AxisLeft scale={y} tickValues={logTicks(low, high)} tickFormat={(value) => compactMoney(Number(value))} {...AXIS} tickLabelProps={() => ({ ...tickLabel(), textAnchor: "end", dx: -4, dy: 3 })} label="Jupiter quote" labelOffset={44} labelProps={{ fill: "#8a93a0", fontSize: 11, textAnchor: "middle" }} />
          <rect width={inner.width} height={inner.height} fill="transparent" onPointerMove={onMove} onPointerLeave={() => setActive(null)} />
        </Group>
      </svg>
      <p className="chart-readout" aria-live="polite">
        {active ? <>{sampleName(active)} at {money(active.size_usd)}: we said <b>{money(active.predicted_exit_usd)}</b>, Jupiter quoted <b>{money(active.quoted_exit_usd)}</b>. Off by {bps(active.error_bps)}.</> : "Point at a dot to read it. Above the line, Jupiter paid more than we predicted. Below it, less."}
      </p>
      <div className="chart-legend" aria-hidden="true">
        {Object.entries(BUCKET_FILL).map(([label, fill]) => <span key={label}><i style={{ background: fill }} />{label} sale</span>)}
      </div>
    </>
  );
}

export function ScatterChart({ samples }: { samples: AccuracySample[] }) {
  return <Measured minHeight={320}>{(width) => <Scatter samples={samples} width={width} />}</Measured>;
}

export type BarRow = { label: string; count: number; median: number; p90: number };

function Bars({ rows, width }: { rows: BarRow[]; width: number }) {
  const rowHeight = 38;
  const margin = { top: 6, right: 70, bottom: 26, left: Math.min(150, Math.max(90, width * 0.26)) };
  const height = rows.length * rowHeight + margin.top + margin.bottom;
  const inner = { width: Math.max(10, width - margin.left - margin.right), height: rows.length * rowHeight };
  const x = scaleLinear({ domain: [0, Math.max(10, ...rows.map((row) => row.p90)) * 1.05], range: [0, inner.width], nice: true });
  const y = scaleBand({ domain: rows.map((row) => row.label), range: [0, inner.height], padding: 0.38 });
  return (
    <svg width={width} height={height} role="img" aria-label={rows.map((row) => `${row.label}: median ${bps(row.median)}, p90 ${bps(row.p90)}, ${row.count} samples`).join(". ")}>
      <Group left={margin.left} top={margin.top}>
        {rows.map((row) => {
          const top = y(row.label) ?? 0;
          const band = y.bandwidth();
          return (
            <g key={row.label}>
              <text x={-12} y={top + band / 2} dy={4} textAnchor="end" fill="#f4f1ea" fontSize={12}>{row.label}</text>
              <text x={-12} y={top + band / 2 + 14} dy={4} textAnchor="end" fill="#8a93a0" fontSize={10} fontFamily="var(--font-geist-mono), monospace">n {row.count}</text>
              <rect x={0} y={top} width={Math.max(2, x(row.p90))} height={band} fill="rgba(244,241,234,.1)" rx={2} />
              <rect x={0} y={top} width={Math.max(2, x(row.median))} height={band} fill="#f4f1ea" rx={2} />
              <text x={Math.max(x(row.p90), x(row.median)) + 8} y={top + band / 2} dy={4} fill="#8a93a0" fontSize={11} fontFamily="var(--font-geist-mono), monospace">{Math.round(row.median)} / {Math.round(row.p90)}</text>
            </g>
          );
        })}
        <AxisBottom top={inner.height} scale={x} numTicks={width < 500 ? 3 : 5} tickFormat={(value) => `${Number(value)}`} {...AXIS} tickLabelProps={tickLabel} />
      </Group>
    </svg>
  );
}

export function BarChart({ rows }: { rows: BarRow[] }) {
  return <Measured minHeight={140}>{(width) => <Bars rows={rows} width={width} />}</Measured>;
}

function Timeline({ bins, width }: { bins: Run[]; width: number }) {
  const height = 240;
  const margin = { top: 14, right: 18, bottom: 44, left: 72 };
  const inner = { width: Math.max(10, width - margin.left - margin.right), height: height - margin.top - margin.bottom };
  const start = Math.min(...bins.map((bin) => bin.start));
  const end = Math.max(...bins.map((bin) => bin.end));
  const x = scaleTime({ domain: [new Date(start), new Date(end)], range: [0, inner.width] });
  const y = scaleLinear({ domain: [0, Math.max(10, ...bins.map((bin) => bin.p90)) * 1.1], range: [inner.height, 0], nice: true });
  const mid = (bin: Run) => x(new Date((bin.start + bin.end) / 2));
  return (
    <svg width={width} height={height} role="img" aria-label={bins.map((bin) => `${new Date(bin.start).toUTCString()}: median ${bps(bin.median)}, p90 ${bps(bin.p90)}, ${bin.count} samples`).join(". ")}>
      <Group left={margin.left} top={margin.top}>
        {bins.map((bin) => <Line key={`r${bin.start}`} from={{ x: mid(bin), y: y(bin.median) }} to={{ x: mid(bin), y: y(bin.p90) }} stroke="rgba(244,241,234,.22)" strokeWidth={2} />)}
        <LinePath data={bins} x={mid} y={(bin) => y(bin.median)} stroke="#f4f1ea" strokeWidth={1.5} />
        {bins.map((bin) => (
          <g key={bin.start}>
            <circle cx={mid(bin)} cy={y(bin.median)} r={4.5} fill="#f4f1ea" />
            <circle cx={mid(bin)} cy={y(bin.p90)} r={3.5} fill="none" stroke="#8a93a0" />
          </g>
        ))}
        <AxisBottom top={inner.height} scale={x} numTicks={width < 500 ? 3 : 6} tickFormat={(value) => (value instanceof Date ? value.toISOString().slice(11, 16) : "")} {...AXIS} tickLabelProps={tickLabel} label="UTC" labelOffset={12} labelProps={{ fill: "#8a93a0", fontSize: 11, textAnchor: "middle" }} />
        <AxisLeft scale={y} numTicks={4} {...AXIS} tickLabelProps={() => ({ ...tickLabel(), textAnchor: "end", dx: -4, dy: 3 })} label="Error, bps" labelOffset={42} labelProps={{ fill: "#8a93a0", fontSize: 11, textAnchor: "middle" }} />
      </Group>
    </svg>
  );
}

export function TimeChart({ bins }: { bins: Run[] }) {
  return <Measured minHeight={240}>{(width) => (bins.length ? <Timeline bins={bins} width={width} /> : null)}</Measured>;
}
