"use client";

import { AxisBottom, AxisLeft } from "@visx/axis";
import { curveMonotoneX } from "@visx/curve";
import { Group } from "@visx/group";
import { scaleLog } from "@visx/scale";
import { AreaClosed, LinePath } from "@visx/shape";
import { motion, useReducedMotion } from "motion/react";
import { memo, useMemo, useState } from "react";
import type { ExitData, ExitPoint } from "@/app/components/api";
import { Tooltip } from "@/app/components/shared";
import { Measured } from "@/app/components/use-width";
import { compactMoney, money, percent } from "@/lib/format";
import { interpolate, SLIDER_STEPS, sizeFromSlider, sliderFromSize, snapToClean } from "@/lib/token";

const AXIS = { stroke: "#2a2f38", tickStroke: "#2a2f38" };
const tickLabel = () => ({ fill: "#8a93a0", fontSize: 11, fontFamily: "var(--font-geist-mono), monospace" });
const MARGIN = { top: 18, right: 22, bottom: 40, left: 64 };

type Scales = { x: ReturnType<typeof scaleLog<number>>; y: ReturnType<typeof scaleLog<number>>; innerWidth: number; innerHeight: number };

function ticksFor(low: number, high: number): number[] {
  const ticks: number[] = [];
  for (let power = Math.floor(Math.log10(low)); power <= Math.ceil(Math.log10(high)); power += 1) {
    const value = 10 ** power;
    if (value >= low && value <= high) ticks.push(value);
  }
  return ticks;
}

/** Axes, clean zone, paper line and the exit curve. Static while the slider moves. */
const StaticLayers = memo(function StaticLayers({ curve, scales, clean, min, max }: { curve: ExitPoint[]; scales: Scales; clean: number; min: number; max: number }) {
  const reduce = useReducedMotion() ?? false;
  const { x, y, innerWidth, innerHeight } = scales;
  const cleanRight = Math.min(x(Math.min(clean, max)), innerWidth);
  return (
    <>
      {clean > min ? (
        <g>
          <rect x={0} y={0} width={Math.max(0, cleanRight)} height={innerHeight} fill="rgba(244,241,234,.045)" />
          <text x={6} y={14} fill="#8a93a0" fontSize={11}>Clean exit zone</text>
        </g>
      ) : null}
      <LinePath data={[min, max]} x={(value) => x(value)} y={(value) => y(value)} stroke="#8a93a0" strokeWidth={1.2} strokeDasharray="5 6" />
      <text x={x(max) - 4} y={y(max) - 8} textAnchor="end" fill="#8a93a0" fontSize={11}>Paper value</text>
      <LinePath data={curve} x={(point) => x(point.size_usd)} y={(point) => y(Math.max(point.exit_usd, y.domain()[0]))} curve={curveMonotoneX}>
        {({ path }) => (
          <motion.path
            d={path(curve) ?? ""}
            fill="none"
            stroke="#f4f1ea"
            strokeWidth={2}
            initial={reduce ? false : { pathLength: 0 }}
            whileInView={{ pathLength: 1 }}
            viewport={{ once: true, amount: 0.4 }}
            transition={{ duration: reduce ? 0 : 1.1, ease: [0.22, 1, 0.36, 1] }}
          />
        )}
      </LinePath>
      <AxisBottom top={innerHeight} scale={x} tickValues={ticksFor(min, max)} tickFormat={(value) => compactMoney(Number(value))} {...AXIS} tickLabelProps={tickLabel} label="Sale size" labelOffset={12} labelProps={{ fill: "#8a93a0", fontSize: 11, textAnchor: "middle" }} />
      <AxisLeft scale={y} tickValues={ticksFor(y.domain()[0], y.domain()[1])} tickFormat={(value) => compactMoney(Number(value))} {...AXIS} tickLabelProps={() => ({ ...tickLabel(), textAnchor: "end", dx: -4, dy: 3 })} label="You get" labelOffset={40} labelProps={{ fill: "#8a93a0", fontSize: 11, textAnchor: "middle" }} />
    </>
  );
});

function ExitChart({ data, size, width }: { data: ExitData; size: number; width: number }) {
  const height = Math.min(420, Math.max(280, width * 0.46));
  const min = data.curve_min_usd;
  const max = data.curve[data.curve.length - 1]?.size_usd ?? data.curve_max_usd;
  const scales = useMemo<Scales>(() => {
    const innerWidth = Math.max(10, width - MARGIN.left - MARGIN.right);
    const innerHeight = height - MARGIN.top - MARGIN.bottom;
    const lowest = Math.max(1, Math.min(min, ...data.curve.map((point) => point.exit_usd).filter((value) => value > 0)) * 0.8);
    return { innerWidth, innerHeight, x: scaleLog<number>({ domain: [min, max], range: [0, innerWidth] }), y: scaleLog<number>({ domain: [lowest, max], range: [innerHeight, 0] }) };
  }, [width, height, min, max, data.curve]);
  const clean = data.largest_clean_exit_usd;
  const at = interpolate(data.curve, size);
  const cleanAt = interpolate(data.curve, clean);
  const filled = useMemo(() => [...data.curve.filter((point) => point.size_usd < size), { ...data.curve[0], size_usd: size, exit_usd: at.exit }], [data.curve, size, at.exit]);
  const { x, y } = scales;
  const floor = y.domain()[0];
  return (
    <svg width={width} height={height} role="img" aria-label={`Exit curve. At ${money(size)} you get about ${money(at.exit)}. The largest clean exit is ${money(clean)}.`}>
      <defs>
        <linearGradient id="fill-gain" x1="0" x2="0" y1="0" y2="1">
          <stop offset="0%" stopColor="#4fc3a1" stopOpacity={0.28} />
          <stop offset="100%" stopColor="#4fc3a1" stopOpacity={0.02} />
        </linearGradient>
      </defs>
      <Group left={MARGIN.left} top={MARGIN.top}>
        <AreaClosed data={filled} x={(point) => x(point.size_usd)} y={(point) => y(Math.max(point.exit_usd, floor))} yScale={y} curve={curveMonotoneX} fill="url(#fill-gain)" />
        <StaticLayers curve={data.curve} scales={scales} clean={clean} min={min} max={max} />
        <line x1={x(size)} x2={x(size)} y1={y(Math.max(at.exit, floor))} y2={y(size)} stroke="#ff5a4f" strokeWidth={1.5} strokeDasharray="2 3" />
        <line x1={x(size)} x2={x(size)} y1={y(Math.max(at.exit, floor))} y2={scales.innerHeight} stroke="rgba(244,241,234,.18)" />
        {clean > min && clean <= max ? (
          <g transform={`translate(${x(clean)},${y(Math.max(cleanAt.exit, floor))})`}>
            <rect x={-5} y={-5} width={10} height={10} transform="rotate(45)" fill="#0b0d10" stroke="#f4f1ea" strokeWidth={1.5} />
          </g>
        ) : null}
        <circle cx={x(size)} cy={y(Math.max(at.exit, floor))} r={6} fill="#4fc3a1" stroke="#0b0d10" strokeWidth={2} />
      </Group>
    </svg>
  );
}

const DEDUCTIONS = [
  { key: "impact", label: "Price impact", explain: "Your sale pushes the price down as it works through each pool." },
  { key: "fees", label: "Pool fees", explain: "Each pool keeps a small cut of every swap." },
  { key: "stuck", label: "Stuck value", explain: "The part no pool can take at a fair price right now." },
] as const;

export function Simulator({ data, size, onSize }: { data: ExitData; size: number; onSize: (size: number) => void }) {
  const min = data.curve_min_usd;
  const max = data.curve[data.curve.length - 1]?.size_usd ?? data.curve_max_usd;
  const clean = data.largest_clean_exit_usd;
  const [typed, setTyped] = useState<string | null>(null);
  const at = interpolate(data.curve, size);
  function fromSlider(position: number) {
    setTyped(null);
    onSize(snapToClean(sizeFromSlider(position, min, max), clean));
  }
  function commitTyped(value: string) {
    const parsed = Number(value.replace(/[$,\s]/g, ""));
    if (Number.isFinite(parsed) && parsed > 0) onSize(Math.min(max, Math.max(min, parsed)));
    setTyped(null);
  }
  return (
    <section className="simulator" aria-labelledby="sim-title">
      <div className="sim-head">
        <h2 id="sim-title">Exit simulator</h2>
        <span>Drag to any size. Every number below comes from one live curve.</span>
      </div>
      <div className="sim-numbers" aria-live="polite">
        <div><span className="field-label">Paper value</span><strong className="num">{money(at.size)}</strong></div>
        <div><span className="field-label gain-label">You get</span><strong className="num gain">{money(at.exit)}</strong></div>
        <div><span className="field-label">Haircut</span><strong className="num">{percent(at.haircutPct, 2)}</strong></div>
      </div>
      <dl className="sim-deductions">
        {DEDUCTIONS.map((item) => (
          <div key={item.key}>
            <dt>{item.label}<Tooltip label={item.label}>{item.explain}</Tooltip></dt>
            <dd className="num deduction">−{money(at[item.key])}</dd>
          </div>
        ))}
      </dl>
      <div className="sim-controls">
        <label className="sr-only" htmlFor="size-slider">Sale size</label>
        <input
          id="size-slider"
          className="size-slider"
          type="range"
          min={0}
          max={SLIDER_STEPS}
          step={1}
          value={sliderFromSize(size, min, max)}
          onChange={(event) => fromSlider(Number(event.target.value))}
          aria-valuetext={`${money(size)} sale, you get ${money(at.exit)}`}
          style={{ "--fill": `${(sliderFromSize(size, min, max) / SLIDER_STEPS) * 100}%`, "--clean": `${(sliderFromSize(clean, min, max) / SLIDER_STEPS) * 100}%` } as React.CSSProperties}
        />
        <div className="slider-scale" aria-hidden="true"><span>{compactMoney(min)}</span><span>{compactMoney(max)}</span></div>
        <div className="typed-size">
          <label htmlFor="typed-size">Or type a size in dollars</label>
          <input
            id="typed-size"
            inputMode="decimal"
            value={typed ?? Math.round(size).toLocaleString("en-US")}
            onChange={(event) => setTyped(event.target.value)}
            onBlur={(event) => commitTyped(event.target.value)}
            onKeyDown={(event) => { if (event.key === "Enter") commitTyped(event.currentTarget.value); }}
          />
          <button type="button" className="quiet-button" onClick={() => onSize(clean)} disabled={!(clean > min)}>Largest clean exit {compactMoney(clean)}</button>
        </div>
      </div>
      <Measured minHeight={300}>{(width) => <ExitChart data={data} size={size} width={width} />}</Measured>
      <p className="chart-note">Dashed line is paper value. The gap down to the curve is what the market keeps. The shaded zone keeps at least 98 percent of spot; the diamond marks its edge at {money(clean)}.</p>
    </section>
  );
}
