import { useEffect, useState, type ReactNode } from "react";

/** Shared, announced status for real waits and unavailable states across Play. */
export function PlayStatus({ children, state = "pending", className = "", immediate = false }: {
  immediate?: boolean;
  children: ReactNode; state?: "pending" | "unavailable" | "idle"; className?: string;
}) {
  const [visible, setVisible] = useState(state !== "pending");
  useEffect(() => {
    if (state !== "pending") { setVisible(true); return; }
    setVisible(false);
    const timer = window.setTimeout(() => setVisible(true), 180);
    return () => window.clearTimeout(timer);
  }, [state]);
  if (state === "idle") return <h3 role="status">{children}</h3>;
  if (state === "pending" && !immediate && !visible) return null;
  return <div role="status" aria-live="polite" aria-atomic="true"
    className={`play-status play-status-${state}${className ? ` ${className}` : ""}`}>
    <span className="play-status-icon" aria-hidden="true">{state === "pending" ? <span className="play-status-spinner" /> : "!"}</span>
    <div className="play-status-body">{children}</div>
  </div>;
}
