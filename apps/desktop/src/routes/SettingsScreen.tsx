import { useNavigate } from "@tanstack/react-router";
import { useServices, useSettings } from "../app/context.tsx";
import { Button, Card, Page } from "../components/Ui.tsx";
import { CardPrintSettings } from "../components/CardPrintSettings.tsx";
import { ArtCard } from "../components/ArtCard.tsx";
import { BoardLookSettings } from "../components/BoardLookSettings.tsx";
import { field, useSelectedPack } from "./GameHub.tsx";
import { AccountCard } from "../components/AccountCard.tsx";
import { UpdatesCard } from "../components/UpdatesCard.tsx";
import { CommunityCards } from "../components/OnePieceCards.tsx";

export function SettingsScreen() {
  const { settings, platform } = useServices();
  const developerAccounts = useSettings(s => s.developerAccounts);
  const theme = useSettings((s) => s.theme);
  const delay = useSettings((s) => s.programDelayMs);
  const chatName = useSettings(s => s.chatName);
  const chat = useSettings(s => s.chat);
  const advanced = useSettings((s) => s.advanced);
  const pack = useSelectedPack();
  const formats = useSettings((s) => s.casualFormats);
  const confirmEffectSkip = useSettings(s => s.confirmEffectSkip);
  const showAllMoves = useSettings((s) => s.showAllMoves);
  const showPhaseInTurn = useSettings((s) => s.showPhaseInTurn);
  const cardAnimations = useSettings((s) => s.cardAnimations);
  const animSpeed = useSettings((s) => s.animSpeed);
  const nav = useNavigate();
  const set = settings.getState().set;
  return (
    <Page title="Settings" actions={<Button onClick={() => nav({ to: "/" })}>Home</Button>}>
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
          <input type="checkbox" checked={confirmEffectSkip} onChange={e => set({ confirmEffectSkip: e.target.checked })} />
          Confirm before skipping an effect
        </label>
        <label className="mt-3 flex items-center gap-2 text-sm">
          <input type="checkbox" checked={chat} onChange={e => set({ chat: e.target.checked })} />
          Chat
        </label>
        <p className="mt-1 text-xs text-muted">Online messages and your chat name are saved with the game.</p>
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
      <UpdatesCard />
      {advanced && <Card title="Advanced">
        {pack && pack.game !== "onepiece" && (pack.formats?.some((f) => f.id !== pack.official_format) ?? false) ?
          <label className="block max-w-sm text-sm">Casual deck format
            <select className={field} value={formats[pack.pack_id] ?? ""} onChange={(e) => set({ casualFormats: { ...formats, [pack.pack_id]: e.target.value } })}>
              <option value="">Official rules default</option>
              {pack.formats?.filter((f) => f.id !== pack.official_format).map((f) => <option key={f.id} value={f.id}>{f.id} · {f.version}</option>)}
            </select>
          </label> : <p className="text-sm text-muted">Choose the format in game setup.</p>}
        <p className="mt-2 text-sm text-muted">Ranked games use the current format.</p>
        {!platform.art?.pictures && platform.account && <label className="mt-3 flex items-center gap-2 text-sm">
          <input type="checkbox" checked={developerAccounts} onChange={e => set({ developerAccounts: e.target.checked })} />
          Show developer account controls
        </label>}
      </Card>}
      {advanced && platform.art?.cardData && <CommunityCards />}
      {!platform.art?.pictures && advanced && developerAccounts && platform.account && <AccountCard account={platform.account} methods={platform.accountMethods} email />}
      </div>
      <div>
      <Card title="Card appearance"><CardPrintSettings /></Card>
      <ArtCard />
      <Card title="Board">
        {[
          ["Show all legal moves list", showAllMoves, "showAllMoves"],
          ["Show turn phases", showPhaseInTurn, "showPhaseInTurn"],
        ].map(([label, on, key]) => (
          <label key={key as string} className="mb-2 flex items-center gap-2 text-sm">
            <input type="checkbox" checked={on as boolean} onChange={(e) => set({ [key as string]: e.target.checked })} />
            {label as string}
          </label>
        ))}
        <BoardLookSettings />
      </Card>
      <Card title="Animations">
        <label className="mb-2 flex items-center gap-2 text-sm">
          <input type="checkbox" checked={cardAnimations} onChange={(e) => set({ cardAnimations: e.target.checked })} />
          Card animations (cards glide between zones when they move)
        </label>
        <label className="flex items-center gap-3 text-sm">
          Speed
          <select className="rounded-md border border-line bg-surface px-2 py-1.5" value={animSpeed} disabled={!cardAnimations} onChange={(e) => set({ animSpeed: e.target.value as typeof animSpeed })} aria-label="Animation speed">
            <option value="slow">Slow (1.2 s)</option>
            <option value="normal">Normal (0.8 s)</option>
            <option value="fast">Fast (0.4 s)</option>
          </select>
        </label>
        <p className="mt-2 text-xs text-muted">Only for looking at: cards can be used at once while one is still moving. Off by default when your system asks for reduced motion.</p>
      </Card>
      </div>
      </div>
    </Page>
  );
}
