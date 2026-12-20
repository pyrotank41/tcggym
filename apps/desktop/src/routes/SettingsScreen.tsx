import { ReportProblem } from "../components/ReportProblem.tsx";
import { useNavigate } from "@tanstack/react-router";
import { useServices, useSettings } from "../app/context.tsx";
import { Button, Card, Page } from "../components/Ui.tsx";
import { AccountCard } from "../components/AccountCard.tsx";
import { UpdatesCard } from "../components/UpdatesCard.tsx";

export function SettingsScreen() {
  const { settings, platform } = useServices();
  const developerAccounts = useSettings(s => s.developerAccounts);
  const theme = useSettings((s) => s.theme);
  const delay = useSettings((s) => s.programDelayMs);
  const chatName = useSettings(s => s.chatName);
  const chat = useSettings(s => s.chat);
  const advanced = useSettings((s) => s.advanced);
  const nav = useNavigate();
  const set = settings.getState().set;
  return (
    <Page title="Settings" actions={<Button onClick={() => nav({ to: "/" })}>Home</Button>}>
      <p className="gym-sub">For card and table settings, open a game and choose Game settings.</p>
      <div className="settings-grid">
      <div>
      <Card title="Appearance">
        <label className="flex items-center gap-3 text-sm">
          Theme
          <select className="rounded-md border border-line bg-surface px-2 py-1.5" value={theme} onChange={(e) => set({ theme: e.target.value as typeof theme })}>
            <option value="system">Follow the system</option>
            <option value="light">Light</option>
            <option value="dark">Dark</option>
          </select>
        </label>
      </Card>
      <Card title="Play">
        <label className="delay-setting">
          Pause between program moves
          <input type="range" min={0} max={1500} step={50} value={delay} onChange={(e) => set({ programDelayMs: Number(e.target.value) })} aria-label="Pause between program moves" />
          <span>{delay} ms</span>
        </label>
        <label className="mt-3 flex items-center gap-2 text-sm">
          <input type="checkbox" checked={chat} onChange={e => set({ chat: e.target.checked })} />
          Chat
        </label>
        <p className="mt-1 text-xs text-muted">Your chat name appears in friend sessions. In-game messages are saved with the game.</p>
        {chat && <label className="mt-2 flex flex-wrap items-center gap-2 text-sm">
          Chat name
          <input className="min-w-0 rounded-md border border-line bg-surface px-2 py-1" autoComplete="off"
            placeholder="Use my seat number" value={chatName} maxLength={24}
            onChange={e => set({ chatName: e.target.value.replace(/[^a-zA-Z0-9_-]/g, "") })} />
        </label>}
        <label className="mt-3 flex items-center gap-2 text-sm">
          <input type="checkbox" checked={advanced} onChange={(e) => set({ advanced: e.target.checked })} />
          Show the advanced panel, private games and fixed seed options
        </label>
      </Card>
      {platform.art?.pictures && platform.account && <AccountCard account={platform.account} methods={platform.accountMethods} />}
      {!platform.art?.pictures && advanced && platform.account && <>
        <Card title="Advanced">
          <label className="flex items-center gap-2 text-sm">
            <input type="checkbox" checked={developerAccounts} onChange={e => set({ developerAccounts: e.target.checked })} />
            Show developer account controls
          </label>
        </Card>
        {developerAccounts && <AccountCard account={platform.account} methods={platform.accountMethods} email />}
      </>}
      </div>
      <div><UpdatesCard /><div className="mt-3"><ReportProblem /></div></div>
      </div>
    </Page>
  );
}
