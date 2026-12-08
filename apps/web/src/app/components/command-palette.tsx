"use client";

import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useRouter } from "next/navigation";
import { KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { isSolanaAddress, shortAddress } from "@/lib/address";
import { NAV_ITEMS } from "./nav-items";
import { useAddressRouter } from "./use-address-router";

type Action = { id: string; label: string; hint: string; run: () => void };

export function CommandPalette({ open, onClose }: { open: boolean; onClose: () => void }) {
  const router = useRouter();
  const reduce = useReducedMotion() ?? false;
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const returnFocus = useRef<Element | null>(null);
  const { state, submit, go, reset } = useAddressRouter(onClose);

  useEffect(() => {
    if (!open) return;
    returnFocus.current = document.activeElement;
    setQuery("");
    setActive(0);
    reset();
    const frame = window.requestAnimationFrame(() => input.current?.focus());
    return () => {
      window.cancelAnimationFrame(frame);
      (returnFocus.current as HTMLElement | null)?.focus?.();
    };
  }, [open, reset]);

  const actions = useMemo<Action[]>(() => {
    const text = query.trim();
    const list: Action[] = [];
    if (isSolanaAddress(text)) list.push({ id: "address", label: `Open ${shortAddress(text, 6)}`, hint: "Wallet or token", run: () => void submit(text) });
    for (const item of NAV_ITEMS) {
      if (!text || item.label.toLowerCase().includes(text.toLowerCase())) list.push({ id: item.href, label: item.label, hint: "Page", run: () => { router.push(item.href); onClose(); } });
    }
    return list;
  }, [query, router, onClose, submit]);

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === "Escape") { event.preventDefault(); onClose(); return; }
    if (event.key === "ArrowDown") { event.preventDefault(); setActive((index) => Math.min(actions.length - 1, index + 1)); return; }
    if (event.key === "ArrowUp") { event.preventDefault(); setActive((index) => Math.max(0, index - 1)); return; }
    if (event.key === "Enter") {
      event.preventDefault();
      const text = query.trim();
      if (actions[active]) actions[active].run();
      else if (text) void submit(text);
      return;
    }
    if (event.key === "Tab") {
      // Keep focus inside the dialog.
      const focusable = [...event.currentTarget.querySelectorAll<HTMLElement>("input, button")];
      if (!focusable.length) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
      else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
    }
  }

  return (
    <AnimatePresence>
      {open ? (
        <motion.div className="palette-backdrop" onMouseDown={onClose} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: reduce ? 0 : 0.15 }}>
          <motion.div
            className="palette"
            role="dialog"
            aria-modal="true"
            aria-label="Command palette"
            onMouseDown={(event) => event.stopPropagation()}
            onKeyDown={onKeyDown}
            initial={reduce ? false : { opacity: 0, y: -8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={reduce ? { opacity: 0 } : { opacity: 0, y: -8, scale: 0.98 }}
            transition={{ duration: reduce ? 0 : 0.16 }}
          >
            <label className="sr-only" htmlFor="palette-input">Paste an address or go to a page</label>
            <input
              ref={input}
              id="palette-input"
              value={query}
              onChange={(event) => { setQuery(event.target.value); setActive(0); reset(); }}
              placeholder="Paste a wallet or token address, or type a page"
              autoComplete="off"
              spellCheck={false}
              role="combobox"
              aria-expanded="true"
              aria-controls="palette-list"
              aria-activedescendant={actions[active] ? `palette-${actions[active].id}` : undefined}
            />
            <ul id="palette-list" role="listbox" className="palette-list">
              {actions.map((action, index) => (
                <li key={action.id} id={`palette-${action.id}`} role="option" aria-selected={index === active} className={index === active ? "active" : ""} onMouseEnter={() => setActive(index)} onClick={action.run}>
                  <span>{action.label}</span>
                  <small>{action.hint}</small>
                </li>
              ))}
              {!actions.length ? <li className="palette-empty" role="option" aria-selected="false">No match. Paste a full Solana address.</li> : null}
            </ul>
            <p className="palette-status" aria-live="polite">
              {state.status === "invalid" ? "That is not a Solana address." : null}
              {state.status === "checking" ? "Checking whether this is a wallet or a token." : null}
              {state.status === "unresolved" ? (
                <>We could not check it. Open as <button type="button" onClick={() => go("wallet", state.address)}>wallet</button> or <button type="button" onClick={() => go("token", state.address)}>token</button>.</>
              ) : null}
              {state.status === "idle" ? "Enter to open. Escape to close." : null}
            </p>
          </motion.div>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}
