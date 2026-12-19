import { localOptions } from "../lib/localStorageUpgrade.ts";
import { defaultTimer, readTimer, type TimerSettings } from "../lib/matchTimer.ts";
import { defaultGlass, readGlass, type Glass } from "../lib/glass.ts";
import { createStore } from "zustand/vanilla";

export type Theme = "system" | "light" | "dark";
export type OpponentSide = "upright" | "upside-down";
export type TableBackground = "midnight" | "lavender" | "ocean" | "sunset" | "paper" | "custom";
export const TABLE_BACKGROUNDS: TableBackground[] = ["midnight", "lavender", "ocean", "sunset", "paper", "custom"];
export const MAX_DIM = 70;
export type AnimSpeed = "slow" | "normal" | "fast";
/** Length of one card move for each speed (ms). Normal is just under a second. */
export const ANIM_MS: Record<AnimSpeed, number> = { slow: 1200, normal: 800, fast: 400 };

/** Cards animate by default, unless the system asks for reduced motion. */
export function defaultAnimations(): boolean {
  try {
    return !(typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches);
  } catch {
    return true;
  }
}

/** The signed release channel. A custom HTTPS feed can be selected in Settings. */
export const DEFAULT_UPDATE_SERVER = import.meta.env.VITE_TCGGYM_UPDATE_URL || "https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json";

// Test builds saved addresses on this computer or the local network (for example `http://mac-mini.local:8767/...`).
const LOCAL_HOST = /^(localhost|.+\.local|127\.\d+\.\d+\.\d+|10\.\d+\.\d+\.\d+|192\.168\.\d+\.\d+|172\.(1[6-9]|2\d|3[01])\.\d+\.\d+|\[::1\])$/i;

/** A saved update server: an https address on the internet is kept, anything else returns to the public release channel. */
export function readUpdateServer(saved: unknown): string {
  if (typeof saved !== "string") return DEFAULT_UPDATE_SERVER;
  const address = saved.trim();
  try {
    const url = new URL(address);
    if (url.protocol !== "https:" || !url.hostname || LOCAL_HOST.test(url.hostname)) return DEFAULT_UPDATE_SERVER;
    return address;
  } catch {
    return DEFAULT_UPDATE_SERVER;
  }
}

export type PersonalPrint = `data:image/jpeg;base64,${string}`;

export type PrintChoice = "tide" | PersonalPrint;
export type DonFrontChoice = "ink" | "dusk" | PersonalPrint;
export type CardDepth = "flat" | "subtle" | "bold" | "3d";

function readPrint(key: "donFront"): DonFrontChoice;
function readPrint(key: "donPrint" | "backPrint"): PrintChoice;
function readPrint(key: string): PrintChoice | DonFrontChoice {
  try {
    const value = localStorage.getItem("tcggym.print." + key);
    if (key === "donFront" && value === "dusk") return value;
    if (value?.startsWith("data:image/jpeg;base64,") && value.length <= 600000) return value as PersonalPrint;
  } catch { /* The built-in print is always available. */ }
  return key === "donFront" ? "ink" : "tide";
}

export interface SettingsState {
  soloClock: boolean;
  allowUndo: boolean;
  timer: TimerSettings;
  glass: Glass;
  cardDepth: CardDepth;
  donFront: DonFrontChoice;
  donPrint: PrintChoice;
  backPrint: PrintChoice;
  theme: Theme;
  /** Folder with the player's own card art (read from disk only; used when a pack asks for it). */
  artFolder: string;
  /** Pause between program moves, in milliseconds, so the table can be followed. */
  programDelayMs: number;
  /** Advanced panel: show the seed field when starting a game. */
  advanced: boolean;
  developerAccounts: boolean;
  casualFormats: Record<string, string>;
  /** Show the list of every legal move (the safety net) in the right bar. */
  showAllMoves: boolean;
  confirmEffectSkip: boolean;
  /** Show a small list of the game's phases inside each half of the board. */
  showPhaseStrip: boolean;
  /** Say the phase in the turn line between the halves ("Turn 3 · Your turn · main phase"). */
  showPhaseInTurn: boolean;
  /** The event log is open. The header button of the log changes this too, so the choice is remembered across games. */
  logExpanded: boolean;
  chat: boolean;
  chatName: string;
  chatAcknowledged: boolean;
  /** Cards glide between zones when they move (cosmetic only; never delays a choice). */
  cardAnimations: boolean;
  animSpeed: AnimSpeed;
  /** Draw an arrow from the attacker to what it attacks while a battle is in progress. */
  showAttackArrow: boolean;
  /** Which way the opponent's cards and labels face on the board (a real table: upside-down). The zones never move. */
  opponentSide: OpponentSide;
  /** The picture behind the game screen. "custom" uses `tableImage`. */
  tableBackground: TableBackground;
  /** Darkening laid over the background, 0 to 70 (per cent), to keep cards readable. */
  tableDim: number;
  /** The player's own background picture as a data URL (png, jpeg or webp, checked and size-capped; it never leaves the computer). Kept under its own storage key so a big picture cannot break the other settings. */
  tableImage: string;
  /** Address of the update server (installed app only). */
  updateServer: string;
  /** Check quietly on launch, periodically and after reconnecting. */
  autoCheckUpdates: boolean;
  /** Apply background offers between matches, reopening for native changes. */
  autoInstallUpdates: boolean;
  set(patch: Partial<Pick<SettingsState, "soloClock" | "allowUndo" | "timer" | "glass" | "cardDepth" | "donFront" | "donPrint" | "backPrint" | "theme" | "artFolder" | "programDelayMs" | "advanced" | "developerAccounts" | "casualFormats" | "showAllMoves" | "confirmEffectSkip" | "showPhaseStrip" | "showPhaseInTurn" | "chatName" | "chatAcknowledged" | "chat" | "logExpanded" | "cardAnimations" | "animSpeed" | "showAttackArrow" | "updateServer" | "autoCheckUpdates" | "autoInstallUpdates" | "opponentSide" | "tableBackground" | "tableDim" | "tableImage">>): void;
}

const KEY = "tcggym.settings";
const DEFAULTS = { soloClock: false, allowUndo: false, timer: defaultTimer, glass: defaultGlass, cardDepth: "flat" as CardDepth, theme: "system" as Theme, artFolder: "", programDelayMs: 450, advanced: false, developerAccounts: false, casualFormats: {} as Record<string, string>, showAllMoves: false, confirmEffectSkip: false, showPhaseStrip: false, showPhaseInTurn: true, logExpanded: true, chat: true, chatName: "", chatAcknowledged: false, cardAnimations: true, animSpeed: "normal" as AnimSpeed, showAttackArrow: true, updateServer: DEFAULT_UPDATE_SERVER, autoCheckUpdates: true, autoInstallUpdates: false, opponentSide: "upright" as OpponentSide, tableBackground: "midnight" as TableBackground, tableDim: 0 };
type Stored = typeof DEFAULTS;

const IMAGE_KEY = "tcggym.settings.tableImage";

function readImage(): string {
  try {
    const v = localStorage.getItem(IMAGE_KEY);
    return typeof v === "string" && v.startsWith("data:image/") ? v : "";
  } catch {
    return "";
  }
}

function read(): Stored & Pick<SettingsState, "tableImage" | "donFront" | "donPrint" | "backPrint"> {
  const base = readBase();
  return { ...base, donFront: readPrint("donFront"), donPrint: readPrint("donPrint"), backPrint: readPrint("backPrint"), tableImage: readImage(), tableBackground: base.tableBackground === "custom" && !readImage() ? "midnight" : base.tableBackground };
}

function readBase(): Stored {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return { ...DEFAULTS, theme: "dark", cardAnimations: defaultAnimations() };
    const v = localOptions(JSON.parse(raw) as Partial<Stored>);
    return {
      allowUndo: v.allowUndo === true,
      soloClock: v.soloClock === true,
      // 0.1.37 wrote the old 15-minute default on every preference change.
      // Only migrate that preset. Match saves retain their original limits.
      timer: readTimer(v.allowUndo === undefined && v.timer ? {
        ...v.timer, playerMinutes: v.timer.playerMinutes === 15 ? defaultTimer.playerMinutes : v.timer.playerMinutes,
        roundMinutes: v.timer.roundMinutes === 35 ? defaultTimer.roundMinutes : v.timer.roundMinutes,
      } : v.timer),
      glass: readGlass(v.glass),
      cardDepth: v.cardDepth === "subtle" || v.cardDepth === "bold" || v.cardDepth === "3d" ? v.cardDepth : DEFAULTS.cardDepth,
      theme: v.theme === undefined ? "dark" : v.theme === "light" || v.theme === "dark" || v.theme === "system" ? v.theme : DEFAULTS.theme,
      artFolder: typeof v.artFolder === "string" ? v.artFolder : "",
      programDelayMs: typeof v.programDelayMs === "number" && v.programDelayMs >= 0 && v.programDelayMs <= 3000 ? v.programDelayMs : DEFAULTS.programDelayMs,
      advanced: v.advanced === true,
      developerAccounts: v.developerAccounts === true,
      casualFormats: v.casualFormats && typeof v.casualFormats === "object" ? v.casualFormats : {},
      showAllMoves: v.showAllMoves === true,
      confirmEffectSkip: v.confirmEffectSkip === true,
      showPhaseStrip: v.showPhaseStrip === true,
      showPhaseInTurn: v.showPhaseInTurn !== false,
      chatName: typeof v.chatName === "string" && /^[a-zA-Z0-9_-]{1,24}$/.test(v.chatName) ? v.chatName : "",
      chat: v.chat !== false,
      chatAcknowledged: v.chatAcknowledged === true,
      logExpanded: v.logExpanded !== false,
      cardAnimations: typeof v.cardAnimations === "boolean" ? v.cardAnimations : defaultAnimations(),
      animSpeed: v.animSpeed === "slow" || v.animSpeed === "fast" || v.animSpeed === "normal" ? v.animSpeed : DEFAULTS.animSpeed,
      showAttackArrow: v.showAttackArrow !== false,
      updateServer: readUpdateServer(v.updateServer),
      autoCheckUpdates: v.autoCheckUpdates !== false,
      autoInstallUpdates: v.autoInstallUpdates === true,
      opponentSide: v.opponentSide === "upside-down" ? "upside-down" : "upright",
      tableBackground: TABLE_BACKGROUNDS.includes(v.tableBackground as TableBackground) ? (v.tableBackground as TableBackground) : "midnight",
      tableDim: typeof v.tableDim === "number" && v.tableDim >= 0 && v.tableDim <= MAX_DIM ? Math.round(v.tableDim) : 0,
    };
  } catch {
    return { ...DEFAULTS, cardAnimations: defaultAnimations() };
  }
}

/** Per-viewer conveniences only; the app works the same with storage blocked. */
export function createSettingsStore() {
  return createStore<SettingsState>((set, get) => ({
    ...read(),
    set(patch) {
      set(patch);
      const { soloClock, allowUndo, timer, glass, cardDepth, theme, artFolder, programDelayMs, advanced, developerAccounts, casualFormats, showAllMoves, confirmEffectSkip, showPhaseStrip, showPhaseInTurn, logExpanded, chat, chatName, chatAcknowledged, cardAnimations, animSpeed, showAttackArrow, updateServer, autoCheckUpdates, autoInstallUpdates, opponentSide, tableBackground, tableDim, tableImage } = get();
      try {
        localStorage.setItem(KEY, JSON.stringify({ soloClock, allowUndo, timer, glass, cardDepth, theme, artFolder, programDelayMs, advanced, developerAccounts, casualFormats, showAllMoves, confirmEffectSkip, showPhaseStrip, showPhaseInTurn, logExpanded, chat, chatName, chatAcknowledged, cardAnimations, animSpeed, showAttackArrow, updateServer, autoCheckUpdates, autoInstallUpdates, opponentSide, tableBackground, tableDim }));
      } catch {
        /* storage unavailable: the choice lasts until the window closes */
      }
      for (const key of ["donFront", "donPrint", "backPrint"] as const) {
        const value = patch[key];
        if (!value) continue;
        try {
          localStorage.setItem("tcggym.print." + key, value);
        } catch { /* Storage blocked or full. Keep this session's choice. */ }
      }
      if ("tableImage" in patch) {
        try {
          if (tableImage) localStorage.setItem(IMAGE_KEY, tableImage);
          else localStorage.removeItem(IMAGE_KEY);
        } catch {
          /* too big to keep or storage blocked: the picture lasts until the window closes */
        }
      }
    },
  }));
}
