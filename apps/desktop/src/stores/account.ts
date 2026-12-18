import { createStore } from "zustand/vanilla";
import type { Account, AccountStatus } from "../components/AccountCard.tsx";

export interface AccountState {
  /** `undefined` until the first answer; `null` when signed out. */
  status: AccountStatus | null | undefined;
  /** The sign-in popup is open (any Sign in button opens it; the shell draws it). */
  signInOpen: boolean;
}

/**
 * One place that knows who is signed in, for the top bar and the guest locks. It wraps the
 * native `account` command: every answer (status, sign-in, sign-out…) updates the store, and
 * status checks that overlap share one native call.
 */
export function createAccountStore(account: Account | undefined) {
  const store = createStore<AccountState>(() => ({ status: account ? undefined : null, signInOpen: false }));
  if (!account) return { store, account };
  let pending: Promise<AccountStatus | null> | null = null;
  const wrapped: Account = (action) => {
    if (action.type === "status" && pending) return pending;
    const call = account(action).then(status => {
      store.setState({ status });
      return status;
    });
    if (action.type === "status") {
      pending = call;
      const clear = () => { if (pending === call) pending = null; };
      call.then(clear, clear);
    }
    return call;
  };
  return { store, account: wrapped };
}

/** Initials for the avatar: the first letter, or first and last for two or more words. */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  const letters = words.length > 1 ? words[0]![0]! + words[words.length - 1]![0]! : (words[0] ?? "").slice(0, 1);
  return letters.toUpperCase() || "?";
}
