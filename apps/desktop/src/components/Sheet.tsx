import { useEffect, useId, useRef, type ReactNode } from "react";

const FOCUSABLE = "a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])";

/**
 * The shared popup. Clicking outside, the ✕ and Esc all close it; Tab stays inside while it's open,
 * and focus goes back to where it was when it closes.
 */
export function Sheet({ title, onClose, children, actions, wide = false, className = "" }: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  /** Buttons along the bottom (Cancel, the main action…). */
  actions?: ReactNode;
  /** The deck viewer's width (about seven cards a row). */
  wide?: boolean;
  className?: string;
}) {
  const panel = useRef<HTMLElement>(null);
  const titleId = useId();
  const close = useRef(onClose);
  close.current = onClose;

  useEffect(() => {
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const first = panel.current?.querySelector<HTMLElement>(FOCUSABLE);
    (first ?? panel.current)?.focus();
    const key = (e: KeyboardEvent) => {
      // When previewing a deck over setup, only the inner dialog owns Tab and Escape.
      if (panel.current?.querySelector('dialog[open], [role="dialog"][aria-modal="true"]')) return;
      if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close.current(); return; }
      if (e.key !== "Tab" || !panel.current) return;
      const items = [...panel.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
      if (!items.length) { e.preventDefault(); return; }
      const [head, tail] = [items[0]!, items[items.length - 1]!];
      if (e.shiftKey && document.activeElement === head) { e.preventDefault(); tail.focus(); }
      else if (!e.shiftKey && document.activeElement === tail) { e.preventDefault(); head.focus(); }
    };
    document.addEventListener("keydown", key, true);
    return () => {
      document.removeEventListener("keydown", key, true);
      if (before?.isConnected) before.focus();
    };
  }, []);

  return <div className="sheet-backdrop" data-testid="sheet-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
    <section ref={panel} role="dialog" aria-modal="true" aria-labelledby={titleId} tabIndex={-1}
      className={`sheet ${wide ? "sheet-wide" : ""} ${className}`}>
      <header className="sheet-head">
        <h2 id={titleId}>{title}</h2>
        <button type="button" className="sheet-close" aria-label="Close" onClick={onClose}>✕</button>
      </header>
      <div className="sheet-body">{children}</div>
      {actions && <footer className="sheet-actions">{actions}</footer>}
    </section>
  </div>;
}
