"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { getApi } from "@/app/components/api";
import { DataState, PageHeader } from "@/app/components/product";

type RegistryToken = { mint: string; last_confirmed: { signature: string; slot: number; updated_at: string } | null };
type RegistryRow = { mint: string; signature: string; slot: number; updated_at: string };

export default function RegistryPage() {
  const [rows, setRows] = useState<RegistryRow[]>([]);
  const [state, setState] = useState<"loading" | "error" | "ready">("loading");
  useEffect(() => { getApi<{ tokens: RegistryToken[] }>("/v1/registry").then((value) => { setRows(value.tokens.flatMap((token) => (token.last_confirmed ? [{ mint: token.mint, ...token.last_confirmed }] : []))); setState("ready"); }).catch(() => setState("error")); }, []);
  return <main className="product-shell"><PageHeader title="Depth registry" intro="On chain depth snapshots for builders." /><p className="muted-copy registry-note">The devnet registry mirrors mainnet tokens with real mainnet depth data.</p>{state !== "ready" ? <DataState state={state} /> : <section className="registry-list">{rows.length ? rows.map((row) => <div className="registry-row" key={`${row.mint}-${row.signature}`}><div><strong>{row.mint.slice(0, 8)}…{row.mint.slice(-8)}</strong><small>Slot {row.slot.toLocaleString("en-US")}</small></div><span>{new Date(row.updated_at).toLocaleString()}</span><a href={`https://solscan.io/tx/${row.signature}?cluster=devnet`} target="_blank" rel="noreferrer">View on Solscan</a><Link href={`/token/${row.mint}`}>View exit</Link></div>) : <div className="empty-panel"><strong>No registry updates yet.</strong><p>The keeper will list depth accounts after its first signed update.</p></div>}</section>}</main>;
}
