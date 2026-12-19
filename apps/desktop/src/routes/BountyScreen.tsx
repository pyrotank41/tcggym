import { useEffect } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useLibrary, usePackVisible, useProfile, useReplay, useServices } from "../app/context.tsx";
import { Button, Card, ErrorNote, Page } from "../components/Ui.tsx";
import { PROGRAM_LEVELS, currentBounty } from "../stores/profile.ts";
import { gameName } from "./Home.tsx";
import { modeName, useSelectedPack } from "./GameHub.tsx";

export function BountyScreen() {
  const pack = useSelectedPack();
  const { library, replay } = useServices();
  const nav = useNavigate();
  const visible = usePackVisible();
  const matches = useProfile((s) => s.matches).filter(m => visible(m.packId));
  const replays = useLibrary((s) => s.replays);
  const error = useReplay((s) => s.error);
  useEffect(() => { void library.getState().refresh(); }, [library]);
  const entries = pack ? matches.filter((match) => match.game === pack.game) : [];
  return (
    <Page title="Bounty log" actions={<Button onClick={() => nav({ to: "/hub" })}>Back to hub</Button>}>
      {!pack ? <p className="text-muted">Choose a game to see its bounty log.</p> : <>
        <Card title={`${gameName(pack)} bounty`}><strong className="text-3xl">{currentBounty(matches, pack.game).toLocaleString()}</strong></Card>
        <ErrorNote message={error} />
        {!entries.length && <Card><p className="text-muted">Finished matches will show up here.</p></Card>}
        {entries.map((entry) => {
          const available = entry.replayId && replays.some((item) => item.id === entry.replayId && visible(item.pack_id));
          return <Card key={entry.id}>
            <div className="flex flex-wrap items-start gap-3">
              <div className="min-w-0 flex-1">
                <p className="text-xs text-muted"><time dateTime={new Date(entry.date).toISOString()}>{new Date(entry.date).toLocaleString()}</time> · {modeName[entry.mode]} · {entry.mode === "friend" ? "Local friend" : `${PROGRAM_LEVELS[entry.level].label} program`}</p>
                <p className="wrap-anywhere font-semibold">{entry.leaders.some(Boolean) ? entry.leaders.map((leader) => leader ?? "—").join(" vs ") : "No Leaders"}</p>
                <p className="text-sm">{entry.result} · {entry.change > 0 ? "+" : ""}{entry.change} bounty</p>
              </div>
              {available && entry.replayId ? <Button onClick={async () => {
                if (await replay.getState().open({ kind: "saved", id: entry.replayId! })) void nav({ to: "/replay" });
              }}>Watch replay</Button> : <span className="text-sm text-muted">Replay unavailable</span>}
            </div>
          </Card>;
        })}
      </>}
    </Page>
  );
}
