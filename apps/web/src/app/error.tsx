"use client";

import Link from "next/link";
import { APP_NAME } from "@/brand";

export default function ErrorPage({ reset }: { error: Error & { digest?: string }; reset: () => void }) { return <main className="product-shell not-found"><p className="eyebrow">Something went wrong</p><h1>The data service missed a beat.</h1><p>Try the page again. No number is shown when the source cannot be checked.</p><div className="error-actions"><button className="input-row not-found-link" onClick={() => reset()}>Try again</button><Link className="back-link" href="/">Return home</Link></div><small>{APP_NAME} · Estimates only. Not financial advice.</small></main>; }
