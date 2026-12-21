import { useEffect, useRef, useState } from "react";
import { useAccount, useServices } from "../app/context.tsx";
import { loadApps, type AppListing } from "./apps.ts";

export function useAppsDirectory() {
  const { platform } = useServices();
  const [directory, setDirectory] = useState<{ apps: AppListing[]; online: boolean }>();
  useEffect(() => {
    let live = true;
    void loadApps(platform.appsDirectory).then(result => { if (live) setDirectory(result); });
    return () => { live = false; };
  }, [platform]);
  return directory;
}

export function usePlayShortcuts() {
  const { account, platform } = useServices();
  const owner = useAccount(s => s.status?.public_id);
  const transport = platform.playShortcuts;
  const [ids, setIds] = useState<{ owner: string; listings: string[] }>();
  const [failedOwner, setFailedOwner] = useState<string>();
  const [pending, setPending] = useState(false);
  const mounted = useRef(false);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => {
    setIds(undefined);
    setFailedOwner(undefined);
    if (!transport || !owner) return;
    let live = true;
    transport(owner).then(
      listings => { if (live) setIds({ owner, listings }); },
      () => { if (live) setFailedOwner(owner); },
    );
    return () => { live = false; };
  }, [owner, transport, attempt]);

  const listings = ids?.owner === owner ? ids?.listings : undefined;
  async function save(listing: string, added: boolean) {
    if (!transport || !owner || !listings || pending || account.getState().status?.public_id !== owner) return false;
    setPending(true);
    setFailedOwner(undefined);
    try {
      const next = await transport(owner, { listing, added });
      if (!mounted.current || account.getState().status?.public_id !== owner) return false;
      setIds({ owner, listings: next });
      return true;
    } catch {
      if (mounted.current && account.getState().status?.public_id === owner) setFailedOwner(owner);
      return false;
    } finally {
      if (mounted.current) setPending(false);
    }
  }

  return {
    owner, listings, available: !!transport, busy: pending, save,
    error: !!owner && failedOwner === owner,
    retry: () => setAttempt(n => n + 1),
  };
}
