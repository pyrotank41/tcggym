import { createContext, useContext, type ReactNode } from "react";

/**
 * Inside a game page tab the game bar names the game. "named": the screen's own title (Decks,
 * Deck builder…) stays as a heading for screen readers; "plain": no heading (the Play tab, whose
 * title would repeat the game's name).
 */
export const InTab = createContext<false | "named" | "plain">(false);

export function Page({ title, children, actions }: { title: string; children: ReactNode; actions?: ReactNode }) {
  const inTab = useContext(InTab);
  if (inTab) return (
    <section aria-label={title} className="room-page tab-page mx-auto flex w-full max-w-6xl flex-col gap-4 p-4">
      {inTab === "named" && <h2 className="sr-only">{title}</h2>}
      {actions && <div className="flex flex-wrap items-center gap-3"><div className="ml-auto flex gap-2">{actions}</div></div>}
      {children}
    </section>
  );
  return (
    <main className="room-page mx-auto flex w-full max-w-6xl flex-col gap-4 p-4">
      <div className="flex flex-wrap items-center gap-3">
        <h1 className="text-2xl font-semibold">{title}</h1>
        <div className="ml-auto flex gap-2">{actions}</div>
      </div>
      {children}
    </main>
  );
}

export function Button({ kind = "plain", ...p }: React.ButtonHTMLAttributes<HTMLButtonElement> & { kind?: "primary" | "plain" | "danger"; ref?: React.Ref<HTMLButtonElement> }) {
  const k = kind === "primary" ? "bg-accent text-accent-ink" : kind === "danger" ? "bg-bad text-accent-ink" : "border border-line bg-surface text-ink";
  return <button type="button" {...p} className={`room-button rounded-md px-3.5 py-2 text-sm font-semibold hover:opacity-90 disabled:opacity-50 ${k} ${p.className ?? ""}`} />;
}

export function ErrorNote({ message, onClose }: { message: string | null; onClose?: () => void }) {
  if (!message) return null;
  return (
    <div role="alert" className="flex items-start gap-3 rounded-lg border border-bad bg-surface px-3 py-2 text-sm">
      <span className="flex-1 text-bad">{message}</span>
      {onClose && (
        <button type="button" onClick={onClose} className="text-muted underline">
          Dismiss
        </button>
      )}
    </div>
  );
}

export function Card({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="rounded-xl border border-line bg-surface p-4">
      {title && <h2 className="mb-2 text-lg font-semibold">{title}</h2>}
      {children}
    </section>
  );
}
