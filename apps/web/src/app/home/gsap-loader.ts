"use client";

import { useEffect, useState } from "react";

type Gsap = typeof import("gsap").gsap;
type ScrollTriggerType = typeof import("gsap/ScrollTrigger").ScrollTrigger;
export type GsapLib = { gsap: Gsap; ScrollTrigger: ScrollTriggerType };

let loading: Promise<GsapLib> | null = null;

/** GSAP and ScrollTrigger load after first paint, once, and are shared by every scene. */
export function loadGsap(): Promise<GsapLib> {
  loading ??= Promise.all([import("gsap"), import("gsap/ScrollTrigger")]).then(([core, plugin]) => {
    core.gsap.registerPlugin(plugin.ScrollTrigger);
    return { gsap: core.gsap, ScrollTrigger: plugin.ScrollTrigger };
  });
  return loading;
}

export function useGsap(enabled: boolean): GsapLib | null {
  const [lib, setLib] = useState<GsapLib | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    void loadGsap().then((loaded) => { if (alive) setLib(loaded); });
    return () => { alive = false; };
  }, [enabled]);
  return lib;
}

/** prefers-reduced-motion without pulling in a motion library. */
export function useReducedMotionPreference(): boolean {
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    const query = window.matchMedia("(prefers-reduced-motion: reduce)");
    setReduced(query.matches);
    const change = () => setReduced(query.matches);
    query.addEventListener("change", change);
    return () => query.removeEventListener("change", change);
  }, []);
  return reduced;
}
