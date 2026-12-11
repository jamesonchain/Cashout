"use client";

import { Canvas, useFrame } from "@react-three/fiber";
import { MutableRefObject, useMemo, useRef } from "react";
import * as THREE from "three";
import type { ExitPoint } from "@/app/components/api";
import { ribbonRates, ribbonWidth } from "@/lib/melt";

const SAMPLES = 160;
const LENGTH = 16;
const BASE = 1.05;

/** Positions for a triangle strip: two vertices per sample, top and bottom edge. */
function fillPositions(target: Float32Array, rates: number[], progress: number, scale: number) {
  rates.forEach((rate, index) => {
    const t = index / (rates.length - 1);
    const x = (t - 0.5) * LENGTH;
    const centre = Math.sin(t * Math.PI * 1.4) * 1.4;
    const half = ribbonWidth(rate, progress, BASE) * scale;
    target.set([x, centre + half, -Math.cos(t * Math.PI) * 0.6, x, centre - half, -Math.cos(t * Math.PI) * 0.6], index * 6);
  });
}

function stripIndices(samples: number): number[] {
  const indices: number[] = [];
  for (let index = 0; index < samples - 1; index += 1) {
    const a = index * 2;
    indices.push(a, a + 1, a + 2, a + 1, a + 3, a + 2);
  }
  return indices;
}

function RibbonMesh({ rates, progressRef, scale, opacity }: { rates: number[]; progressRef: MutableRefObject<number>; scale: number; opacity: number }) {
  const geometry = useMemo(() => {
    const built = new THREE.BufferGeometry();
    const positions = new Float32Array(rates.length * 6);
    fillPositions(positions, rates, 0, scale);
    built.setAttribute("position", new THREE.BufferAttribute(positions, 3));
    const colors = new Float32Array(rates.length * 6);
    rates.forEach((_, index) => {
      const t = index / (rates.length - 1);
      const color = new THREE.Color("#7c5cff").lerp(new THREE.Color("#f4f1ea"), t);
      colors.set([color.r, color.g, color.b, color.r, color.g, color.b], index * 6);
    });
    built.setAttribute("color", new THREE.BufferAttribute(colors, 3));
    built.setIndex(stripIndices(rates.length));
    return built;
  }, [rates, scale]);
  const last = useRef(-1);
  useFrame(() => {
    const progress = Math.round(progressRef.current * 300) / 300;
    if (progress === last.current) return;
    last.current = progress;
    const attribute = geometry.getAttribute("position") as THREE.BufferAttribute;
    fillPositions(attribute.array as Float32Array, rates, progress, scale);
    attribute.needsUpdate = true;
  });
  return (
    <mesh geometry={geometry}>
      <meshBasicMaterial vertexColors transparent opacity={opacity} blending={THREE.AdditiveBlending} depthWrite={false} side={THREE.DoubleSide} />
    </mesh>
  );
}

/** WebGL ribbon. A wide faint pass gives the glow, a narrow pass the core. */
export function RibbonGl({ curve, progressRef }: { curve: ExitPoint[]; progressRef: MutableRefObject<number> }) {
  const rates = useMemo(() => ribbonRates(curve, SAMPLES), [curve]);
  return (
    <Canvas className="ribbon-gl" dpr={[1, 2]} gl={{ antialias: true, alpha: true, powerPreference: "low-power" }} camera={{ position: [0, 0, 9], fov: 50 }} frameloop="always">
      <RibbonMesh rates={rates} progressRef={progressRef} scale={2.2} opacity={0.12} />
      <RibbonMesh rates={rates} progressRef={progressRef} scale={1} opacity={0.42} />
    </Canvas>
  );
}
