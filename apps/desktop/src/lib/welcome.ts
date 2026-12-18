const KEY = "tcggym.welcomeSeen";

/** Whether this computer has been past the first-launch Welcome (signed in, or chose to play as a guest). */
export function welcomeSeen(): boolean {
  try { return localStorage.getItem(KEY) === "1"; } catch { return true; }
}
export function markWelcomeSeen(): void {
  try { localStorage.setItem(KEY, "1"); } catch { /* Without storage, Welcome simply shows again next time. */ }
}
