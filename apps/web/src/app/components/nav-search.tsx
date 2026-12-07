"use client";

import { FormEvent, useState } from "react";
import { useRouter } from "next/navigation";

const base58 = /^[1-9A-HJ-NP-Za-km-z]+$/;
function validAddress(value: string) { return base58.test(value) && value.length >= 32 && value.length <= 44; }

export function NavSearch() {
  const router = useRouter();
  const [value, setValue] = useState("");
  const [kind, setKind] = useState<"wallet" | "token">("wallet");
  const [invalid, setInvalid] = useState(false);
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const address = value.trim();
    if (!validAddress(address)) { setInvalid(true); return; }
    setInvalid(false);
    router.push(`/${kind}/${encodeURIComponent(address)}`);
  }
  return <form className="nav-search" onSubmit={submit}><label className="sr-only" htmlFor="nav-address">Search an address</label><select aria-label="Address type" value={kind} onChange={(event) => setKind(event.target.value as "wallet" | "token")}><option value="wallet">Wallet</option><option value="token">Token</option></select><input id="nav-address" value={value} onChange={(event) => { setValue(event.target.value); setInvalid(false); }} placeholder="Search an address" autoComplete="off" aria-invalid={invalid} /><button type="submit">Go</button>{invalid ? <span className="nav-search-error">Enter a valid Solana address</span> : null}</form>;
}
