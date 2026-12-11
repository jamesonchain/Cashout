"use client";

import { MutableRefObject, useEffect, useMemo, useRef } from "react";
import type { ExitPoint } from "@/app/components/api";
import { ribbonRates, ribbonWidth } from "@/lib/melt";

const WIDTH = 1000;
const HEIGHT = 400;
const SAMPLES = 80;
const BASE = 46;

/** Upper then lower edge around a gentle centre line, as an SVG path. */
function ribbonPath(rates: number[], progress: number): string {
  const top: string[] = [];
  const bottom: string[] = [];
  rates.forEach((rate, index) => {
    const x = (index / (rates.length - 1)) * WIDTH;
    const centre = HEIGHT / 2 + Math.sin((index / (rates.length - 1)) * Math.PI * 1.4) * 70;
    const half = ribbonWidth(rate, progress, BASE);
    top.push(`${x.toFixed(1)},${(centre - half).toFixed(1)}`);
    bottom.unshift(`${x.toFixed(1)},${(centre + half).toFixed(1)}`);
  });
  return `M${top.join("L")}L${bottom.join("L")}Z`;
}

/** 2D ribbon: its width at each sale size follows the real exit rate as the melt progresses. */
export function RibbonSvg({ curve, progressRef, staticProgress }: { curve: ExitPoint[]; progressRef: MutableRefObject<number>; staticProgress: number | null }) {
  const rates = useMemo(() => ribbonRates(curve, SAMPLES), [curve]);
  const glow = useRef<SVGPathElement>(null);
  const core = useRef<SVGPathElement>(null);
  useEffect(() => {
    if (staticProgress !== null) {
      const d = ribbonPath(rates, staticProgress);
      glow.current?.setAttribute("d", d);
      core.current?.setAttribute("d", d);
      return;
    }
    let frame = 0;
    let last = -1;
    const draw = () => {
      const progress = Math.round(progressRef.current * 200) / 200;
      if (progress !== last) {
        last = progress;
        const d = ribbonPath(rates, progress);
        glow.current?.setAttribute("d", d);
        core.current?.setAttribute("d", d);
      }
      frame = window.requestAnimationFrame(draw);
    };
    frame = window.requestAnimationFrame(draw);
    return () => window.cancelAnimationFrame(frame);
  }, [rates, progressRef, staticProgress]);
  const initial = ribbonPath(rates, staticProgress ?? 0);
  return (
    <svg className="ribbon-svg" viewBox={`0 0 ${WIDTH} ${HEIGHT}`} preserveAspectRatio="none">
      <defs>
        <linearGradient id="ribbon-fill" x1="0" x2="1" y1="0" y2="0">
          <stop offset="0%" stopColor="#7c5cff" stopOpacity="0.55" />
          <stop offset="100%" stopColor="#f4f1ea" stopOpacity="0.35" />
        </linearGradient>
      </defs>
      <path ref={glow} d={initial} fill="url(#ribbon-fill)" opacity="0.35" className="ribbon-glow" />
      <path ref={core} d={initial} fill="url(#ribbon-fill)" opacity="0.5" />
    </svg>
  );
}
