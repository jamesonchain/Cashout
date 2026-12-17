"use client";

import { PrefetchKind } from "next/dist/client/components/router-reducer/router-reducer-types";
import { useRouter } from "next/navigation";
import { useEffect } from "react";

const MAX_ROUTES = 60;
const BATCH = 6;

/**
 * Prefetches every listed route while the browser is idle, a few at a time, so a row far down a
 * long table changes the URL at once when clicked, even before it scrolled into view. Links still
 * prefetch on viewport entry and hover; this only starts earlier.
 */
export function usePrefetchRoutes(hrefs: string[]) {
  const router = useRouter();
  const key = hrefs.join("|");
  useEffect(() => {
    const queue = [...new Set(hrefs)].slice(0, MAX_ROUTES);
    const idle = window.requestIdleCallback ?? ((run: () => void) => window.setTimeout(run, 200));
    const cancel = window.cancelIdleCallback ?? window.clearTimeout;
    let handle = 0;
    const next = () => {
      // AUTO, like a Link: only down to the route's loading.tsx, so no data is fetched. The
      // router's default here is FULL, which would render every page and call the API.
      queue.splice(0, BATCH).forEach((href) => router.prefetch(href, { kind: PrefetchKind.AUTO }));
      if (queue.length) handle = idle(next);
    };
    handle = idle(next);
    return () => cancel(handle);
    // The joined key stands for the list; the router is stable.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
}
