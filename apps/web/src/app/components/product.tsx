"use client";

import Link from "next/link";

export function PageHeader({ title, intro }: { title: string; intro: string }) { return <header className="product-header"><Link className="back-link" href="/">← Back to home</Link><p className="eyebrow">{title}</p><h1>{intro}</h1></header>; }
export function DataState({ state }: { state: "loading" | "error" }) { return <div className="data-state">{state === "loading" ? <><span className="state-line wide" /><span className="state-line" /><span className="state-line short" /></> : <><strong>We could not load this view.</strong><p>Check the API connection and try again.</p></>}</div>; }
