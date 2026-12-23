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

function readPrint(key: "donFront", suffix: string): DonFrontChoice;
function readPrint(key: "donPrint" | "backPrint", suffix: string): PrintChoice;
function readPrint(key: string, suffix: string): PrintChoice | DonFrontChoice {
  try {
    const value = scopedValue("tcggym.print." + key, suffix);
    if (key === "donFront" && value === "dusk") return value;
    if (value?.startsWith("data:image/jpeg;base64,") && value.length <= 600000) return value as PersonalPrint;
  } catch { /* The built-in print is always available. */ }
  return key === "donFront" ? "ink" : "tide";
}

export interface SettingsState {
  selectPack(id: string): void;
  soloClock: boolean;
  /** How the deck step shows decks. */
  deckView: "list" | "cards";
  /** The whole-deck view keeps its lower right corner free for a camera picture. */
  cameraSpace: boolean;
  allowUndo: boolean;
  autoHideTopBar: boolean;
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
  /** Keyed by pack so Home can check offers without switching the selected game. */
  pictureUpdates: Record<string, { automatic?: boolean; deferred?: { version: string; until: number } }>;
  /** Show the list of every legal move (the safety net) in the right bar. */
  showAllMoves: boolean;
  confirmEffectSkip: boolean;
  /** Show a small list of the game's phases inside each half of the board. */
  showPhaseStrip: boolean;
  /** Say the phase in the turn line between the halves ("Turn 3 · Your turn · main phase"). */
  showPhaseInTurn: boolean;
  /** The event log is open. The header button of the log changes this too, so the choice is remembered across games. */
  logExpanded: boolean;
  /** Shared boards can shorten the log and optionally reserve the rest of its column for a card. */
  logHeight: "full" | "three-quarters" | "half";
  logLayout: "full" | "split" | "adjustable";
  splitLogExpanded: boolean;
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
  /** False when a choice can only be kept for this session. */
  set(patch: Partial<Pick<SettingsState, "soloClock" | "deckView" | "cameraSpace" | "autoHideTopBar" | "allowUndo" | "timer" | "glass" | "cardDepth" | "donFront" | "donPrint" | "backPrint" | "theme" | "artFolder" | "programDelayMs" | "advanced" | "developerAccounts" | "casualFormats" | "pictureUpdates" | "showAllMoves" | "confirmEffectSkip" | "showPhaseStrip" | "showPhaseInTurn" | "chatName" | "chatAcknowledged" | "chat" | "logExpanded" | "logHeight" | "logLayout" | "splitLogExpanded" | "cardAnimations" | "animSpeed" | "showAttackArrow" | "updateServer" | "autoCheckUpdates" | "autoInstallUpdates" | "opponentSide" | "tableBackground" | "tableDim" | "tableImage">>): boolean;
}

const KEY = "tcggym.settings";
const DEFAULTS = { autoHideTopBar: false, deckView: "list" as SettingsState["deckView"], cameraSpace: false, soloClock: false, allowUndo: false, timer: defaultTimer, glass: defaultGlass, cardDepth: "flat" as CardDepth, theme: "system" as Theme, artFolder: "", programDelayMs: 450, advanced: false, developerAccounts: false, casualFormats: {} as Record<string, string>, pictureUpdates: {} as SettingsState["pictureUpdates"], showAllMoves: false, confirmEffectSkip: false, showPhaseStrip: false, showPhaseInTurn: true, logExpanded: true, logHeight: "three-quarters" as SettingsState["logHeight"], logLayout: "adjustable" as SettingsState["logLayout"], splitLogExpanded: false, chat: true, chatName: "", chatAcknowledged: false, cardAnimations: true, animSpeed: "normal" as AnimSpeed, showAttackArrow: true, updateServer: DEFAULT_UPDATE_SERVER, autoCheckUpdates: true, autoInstallUpdates: false, opponentSide: "upright" as OpponentSide, tableBackground: "midnight" as TableBackground, tableDim: 0 };
type Stored = typeof DEFAULTS;

const IMAGE_KEY = "tcggym.settings.tableImage";

// Existing keys are migration defaults. A new game inherits those values,
// never the last table the player edited.
const tableKeys = ["autoHideTopBar", "soloClock", "allowUndo", "timer", "glass", "cardDepth", "artFolder", "showAllMoves",
  "confirmEffectSkip", "showPhaseStrip", "showPhaseInTurn", "logExpanded", "logHeight", "logLayout", "splitLogExpanded", "cardAnimations", "animSpeed",
  "showAttackArrow", "opponentSide", "tableBackground", "tableDim"] as const;
const mediaKeys = ["tableImage", "donFront", "donPrint", "backPrint"] as const;
const scopedKeys = [...tableKeys, ...mediaKeys];

function pick<K extends keyof SettingsState>(values: Partial<SettingsState>, keys: readonly K[]) {
  return Object.fromEntries(keys.filter(k => k in values).map(k => [k, values[k]])) as Partial<Pick<SettingsState, K>>;
}

function scopedValue(key: string, suffix: string) {
  return localStorage.getItem(key + suffix) ?? localStorage.getItem(key);
}

function readImage(suffix: string): string {
  try {
    const v = scopedValue(IMAGE_KEY, suffix);
    return typeof v === "string" && v.startsWith("data:image/") ? v : "";
  } catch {
    return "";
  }
}

function read(suffix = ""): Stored & Pick<SettingsState, "tableImage" | "donFront" | "donPrint" | "backPrint"> {
  const base = readBase(suffix);
  const tableImage = readImage(suffix);
  return { ...base, donFront: readPrint("donFront", suffix), donPrint: readPrint("donPrint", suffix), backPrint: readPrint("backPrint", suffix), tableImage, tableBackground: base.tableBackground === "custom" && !tableImage ? "midnight" : base.tableBackground };
}

function readBase(suffix: string): Stored {
  try {
    const raw = localStorage.getItem(KEY);
    const v = localOptions(JSON.parse(raw ?? "{}") as Partial<Stored> & { previewBelowLog?: boolean; halfLog?: boolean });
    if (suffix) {
      try {
        const table = JSON.parse(localStorage.getItem(KEY + suffix) ?? "{}");
        Object.assign(v, pick(table, tableKeys));
        // Before the three layouts, a short log either left space or held the preview.
        if (!table.logLayout && ("logHeight" in table || "halfLog" in table || "previewBelowLog" in table)) {
          v.logLayout = undefined;
          v.previewBelowLog = table.previewBelowLog;
          v.halfLog = table.halfLog;
          v.logHeight = table.logHeight;
        }
      } catch { /* Ignore a damaged table without losing app preferences. */ }
    }
    // Only apply the new default when there is no saved height or legacy layout.
    const height = v.logHeight ?? (v.halfLog ? "half" :
      v.halfLog === false || v.previewBelowLog !== undefined || v.logLayout === "full" ? "full" : DEFAULTS.logHeight);
    const logHeight = height === "half" || height === "three-quarters" ? height : "full";
    const legacySplit = v.logLayout === undefined && v.previewBelowLog === true && logHeight !== "three-quarters";
    return {
      autoHideTopBar: v.autoHideTopBar === true,
      allowUndo: v.allowUndo === true,
      soloClock: v.soloClock === true,
      deckView: v.deckView === "cards" ? "cards" : "list",
      cameraSpace: v.cameraSpace === true,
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
      pictureUpdates: v.pictureUpdates && typeof v.pictureUpdates === "object" ? v.pictureUpdates : {},
      casualFormats: v.casualFormats && typeof v.casualFormats === "object" ? v.casualFormats : {},
      showAllMoves: v.showAllMoves === true,
      confirmEffectSkip: v.confirmEffectSkip === true,
      showPhaseStrip: v.showPhaseStrip === true,
      showPhaseInTurn: v.showPhaseInTurn !== false,
      chatName: typeof v.chatName === "string" && /^[a-zA-Z0-9_-]{1,24}$/.test(v.chatName) ? v.chatName : "",
      chat: v.chat !== false,
      chatAcknowledged: v.chatAcknowledged === true,
      logExpanded: v.logExpanded !== false,
      logHeight,
      logLayout: legacySplit || v.logLayout === "split" ? "split" :
        v.logLayout === "adjustable" || (!v.logLayout && logHeight !== "full") ? "adjustable" : "full",
      splitLogExpanded: legacySplit ? logHeight === "full" : v.splitLogExpanded === true,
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
  let suffix = "";
  const session = new Map<string, Partial<SettingsState>>();
  return createStore<SettingsState>((set, get) => ({
    ...read(),
    selectPack(id) {
      const next = ".game." + id;
      if (suffix === next) return;
      suffix = next;
      set(session.get(next) ?? pick(read(next), scopedKeys));
    },
    set(patch) {
      set(patch);
      const current = get();
      let stored = true;
      if (suffix) session.set(suffix, pick(current, scopedKeys));
      const globalKeys = (Object.keys(DEFAULTS) as (keyof Stored)[]).filter(k => !suffix || !tableKeys.some(t => t === k));
      if (globalKeys.some(k => k in patch)) {
        try {
          // Preserve the old table values when saving app-wide preferences.
          const legacy = suffix ? pick(readBase(""), tableKeys) : {};
          localStorage.setItem(KEY, JSON.stringify({ ...legacy, ...pick(current, globalKeys) }));
        } catch { stored = false; }
      }
      if (suffix && tableKeys.some(k => k in patch)) {
        try {
          localStorage.setItem(KEY + suffix, JSON.stringify(pick(current, tableKeys)));
        } catch { stored = false; }
      }
      // An empty scoped image overrides an inherited one. Store pictures
      // separately so a large image cannot prevent saving other choices.
      for (const key of mediaKeys) {
        if (!(key in patch)) continue;
        const name = (key === "tableImage" ? IMAGE_KEY : "tcggym.print." + key) + suffix;
        try {
          if (!suffix && !current[key]) localStorage.removeItem(name);
          else localStorage.setItem(name, current[key]);
        } catch { stored = false; }
      }
      return stored;
    },
  }));
}
