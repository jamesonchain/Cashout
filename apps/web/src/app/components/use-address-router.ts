"use client";

import { useRouter } from "next/navigation";
import { useCallback, useState } from "react";
import { AddressKind, isSolanaAddress, resolveAddress, routeFor } from "@/lib/address";
import { API_URL } from "./api";

export type RouteState =
  | { status: "idle" }
  | { status: "checking" }
  | { status: "invalid" }
  | { status: "unresolved"; address: string };

/**
 * One routing rule for the nav box and the command palette: validate the address, ask the
 * API whether it is a mint or a wallet, then route. If the API cannot answer, the caller
 * offers both routes instead of guessing.
 */
export function useAddressRouter(onRouted?: () => void) {
  const router = useRouter();
  const [state, setState] = useState<RouteState>({ status: "idle" });
  const go = useCallback((kind: AddressKind, address: string) => {
    setState({ status: "idle" });
    router.push(routeFor(kind, address));
    onRouted?.();
  }, [router, onRouted]);
  const submit = useCallback(async (raw: string) => {
    const address = raw.trim();
    if (!isSolanaAddress(address)) {
      setState({ status: "invalid" });
      return;
    }
    setState({ status: "checking" });
    try {
      go(await resolveAddress(API_URL, address), address);
    } catch {
      setState({ status: "unresolved", address });
    }
  }, [go]);
  const reset = useCallback(() => setState({ status: "idle" }), []);
  return { state, submit, go, reset };
}
