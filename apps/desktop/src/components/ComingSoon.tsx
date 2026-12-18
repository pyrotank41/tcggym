import type { ReactNode } from "react";

/**
 * The one look for a designed feature that isn't ready: its UI is shown, greyed and inert, with a
 * "Coming soon" label. Nothing inside can be clicked or focused, and screen readers hear the label.
 */
export function ComingSoon({ children, label = "Coming soon", className = "", inline = false }: {
  children?: ReactNode;
  label?: string;
  className?: string;
  /** For a chip or pill inside a line of text. */
  inline?: boolean;
}) {
  const Tag = inline ? "span" : "div";
  return <Tag className={`coming-soon ${inline ? "coming-soon-inline" : ""} ${className}`} aria-disabled="true" data-coming-soon="">
    {children && <Tag className="coming-soon-body" inert aria-hidden="true">{children}</Tag>}
    <span className="coming-soon-label">{label}</span>
  </Tag>;
}
