import Link from "next/link";
import { APP_NAME } from "@/brand";

export default function NotFound() { return <main className="product-shell not-found"><p className="eyebrow">404</p><h1>This page left the pool.</h1><p>The address does not point to a view here.</p><Link className="input-row not-found-link" href="/">Return home</Link><small>{APP_NAME} · Estimates only. Not financial advice.</small></main>; }
