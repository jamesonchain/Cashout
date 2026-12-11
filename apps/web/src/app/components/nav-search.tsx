"use client";

import { FormEvent, useState } from "react";
import { useAddressRouter } from "./use-address-router";

export function NavSearch({ onOpenPalette }: { onOpenPalette: () => void }) {
  const [value, setValue] = useState("");
  const { state, submit, go, reset } = useAddressRouter(() => setValue(""));
  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void submit(value);
  }
  return (
    <form className="nav-search" onSubmit={onSubmit} role="search">
      <label className="sr-only" htmlFor="nav-address">Wallet or token address</label>
      <input
        id="nav-address"
        value={value}
        onChange={(event) => { setValue(event.target.value); reset(); }}
        placeholder="Wallet or token address"
        autoComplete="off"
        spellCheck={false}
        aria-invalid={state.status === "invalid"}
        aria-describedby="nav-address-status"
      />
      <button type="button" className="kbd-hint" onClick={onOpenPalette} aria-label="⌘K Open command palette">⌘K</button>
      <span id="nav-address-status" className="nav-search-status" aria-live="polite">
        {state.status === "invalid" ? "That is not a Solana address." : null}
        {state.status === "checking" ? "Checking the address." : null}
        {state.status === "unresolved" ? (
          <>We could not check it. Open as <button type="button" onClick={() => go("wallet", state.address)}>wallet</button> or <button type="button" onClick={() => go("token", state.address)}>token</button>.</>
        ) : null}
      </span>
    </form>
  );
}
