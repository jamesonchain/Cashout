"use client";

import { useEffect, useRef, useState } from "react";

/** Measures an element's content width with ResizeObserver. Height is left to the content. */
export function useWidth<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => setWidth(Math.floor(entry.contentRect.width)));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, width] as const;
}

export function Measured({ children, minHeight }: { children: (width: number) => React.ReactNode; minHeight: number }) {
  const [ref, width] = useWidth<HTMLDivElement>();
  return <div ref={ref} style={{ width: "100%", minHeight: width ? undefined : minHeight }}>{width > 0 ? children(width) : null}</div>;
}
