"use client";

import dynamic from "next/dynamic";
import { Component, MutableRefObject, ReactNode, useEffect, useState } from "react";
import type { ExitPoint } from "@/app/components/api";
import { RibbonSvg } from "./ribbon-svg";

const RibbonGl = dynamic(() => import("./ribbon-gl").then((module) => module.RibbonGl), { ssr: false, loading: () => null });

/** WebGL only on devices likely to hold 60 fps: no small touch screens, enough cores and memory. */
function capable(): boolean {
  if (typeof window === "undefined") return false;
  const smallTouch = window.matchMedia("(pointer: coarse)").matches && window.innerWidth < 900;
  const cores = navigator.hardwareConcurrency ?? 2;
  const memory = (navigator as Navigator & { deviceMemory?: number }).deviceMemory;
  if (smallTouch || cores < 4 || (memory !== undefined && memory < 4)) return false;
  try {
    const canvas = document.createElement("canvas");
    return Boolean(canvas.getContext("webgl2") ?? canvas.getContext("webgl"));
  } catch {
    return false;
  }
}

class GlBoundary extends Component<{ fallback: ReactNode; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? this.props.fallback : this.props.children;
  }
}

/** The depth ribbon behind the Melt: SVG first, WebGL swapped in after idle when the device can take it. */
export function Ribbon({ curve, progressRef, reduced }: { curve: ExitPoint[]; progressRef: MutableRefObject<number>; reduced: boolean }) {
  const [useGl, setUseGl] = useState(false);
  useEffect(() => {
    if (reduced || !capable()) return;
    const start = () => setUseGl(true);
    // Safari has no requestIdleCallback; wait a moment instead.
    if ("requestIdleCallback" in window) {
      const handle = window.requestIdleCallback(start, { timeout: 2500 });
      return () => window.cancelIdleCallback(handle);
    }
    const timer = globalThis.setTimeout(start, 1200);
    return () => globalThis.clearTimeout(timer);
  }, [reduced]);
  const svg = <RibbonSvg curve={curve} progressRef={progressRef} staticProgress={reduced ? 1 : null} />;
  return (
    <div className="ribbon" aria-hidden="true">
      {useGl ? <GlBoundary fallback={svg}><RibbonGl curve={curve} progressRef={progressRef} /></GlBoundary> : svg}
    </div>
  );
}
