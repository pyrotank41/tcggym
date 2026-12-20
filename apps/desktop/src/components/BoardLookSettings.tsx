import { useRef, useState } from "react";
import { useServices, useSettings } from "../app/context.tsx";
import { MAX_DIM, TABLE_BACKGROUNDS, type OpponentSide, type TableBackground } from "../stores/settings.ts";
import { PRESETS, checkImage, toDataUrl, backgroundLayers } from "../lib/backgrounds.ts";
import { defaultGlass, glassControls, glassKeys, glassStyle } from "../lib/glass.ts";
import { CardBack } from "./CardFace.tsx";
import { DonFront } from "./DonFront.tsx";
import { useIsDark, useSolidSurfaces } from "./TableBackdrop.tsx";

/** The file's bytes (Blob.arrayBuffer where it exists, a FileReader otherwise). */
function readBytes(f: Blob): Promise<Uint8Array> {
  if (typeof f.arrayBuffer === "function") return f.arrayBuffer().then((b) => new Uint8Array(b));
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(new Uint8Array(r.result as ArrayBuffer));
    r.onerror = () => reject(r.error);
    r.readAsArrayBuffer(f);
  });
}

/** Game settings > Board: the table background (original presets or the player's own picture) and which way the opponent's side faces. */
export function BoardLookSettings({ onePiece = true }: { onePiece?: boolean }) {
  const { settings } = useServices();
  const set = settings.getState().set;
  const bg = useSettings((s) => s.tableBackground);
  const dim = useSettings((s) => s.tableDim);
  const image = useSettings((s) => s.tableImage);
  const side = useSettings((s) => s.opponentSide);
  const arrow = useSettings((s) => s.showAttackArrow);
  const dark = useIsDark();
  const [error, setError] = useState<string | null>(null);
  const file = useRef<HTMLInputElement>(null);

  const choose = async (f: File | undefined) => {
    setError(null);
    if (!f) return;
    // The size is checked before anything is read into memory.
    if (f.size > 5 * 1024 * 1024) return setError("That picture is bigger than 5 MB. Choose a smaller one.");
    let bytes: Uint8Array;
    try {
      bytes = await readBytes(f);
    } catch {
      return setError("That file could not be read.");
    }
    const r = checkImage(bytes);
    if (!r.ok) return setError(r.reason);
    set({ tableImage: toDataUrl(bytes, r.kind), tableBackground: "custom", tableDim: dim === 0 ? 35 : dim });
  };

  return (
    <div data-testid="board-look">
      <fieldset className="mb-3">
        <legend className="mb-1 text-sm font-semibold">Background</legend>
        <div role="radiogroup" aria-label="Background" className="flex flex-wrap gap-2">
          {TABLE_BACKGROUNDS.map((id: TableBackground) => {
            const label = id === "custom" ? "My own picture" : PRESETS.find((p) => p.id === id)!.label;
            const swatch = id === "custom" ? (image ? backgroundLayers("custom", dark, 0, image) : null) : (backgroundLayers(id, dark, 0, "") ?? null);
            const on = bg === id;
            return (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={on}
                data-background-choice={id}
                disabled={id === "custom" && !image}
                title={id === "custom" && !image ? "Choose a picture first" : label}
                onClick={() => set({ tableBackground: id })}
                className={`flex h-[62px] w-[104px] flex-col justify-end rounded-lg border-2 p-1 text-left text-xs font-semibold ${on ? "border-accent" : "border-line"} bg-surface disabled:opacity-50`}
                style={swatch ? { background: swatch } : undefined}
              >
                <span className="rounded bg-surface px-1 text-ink">{label}</span>
              </button>
            );
          })}
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-2 text-sm">
          <button type="button" className="rounded-md border border-line bg-surface px-3 py-1.5 font-semibold" onClick={() => file.current?.click()}>
            Choose a picture
          </button>
          <input ref={file} type="file" accept="image/png,image/jpeg,image/webp" className="sr-only" aria-label="Choose a picture file" data-testid="bg-file" onChange={(e) => void choose(e.target.files?.[0])} />
          {image && (
            <button type="button" className="rounded-md border border-line bg-surface px-3 py-1.5" onClick={() => set({ tableImage: "", tableBackground: bg === "custom" ? "midnight" : bg })}>
              Remove my picture
            </button>
          )}
          <span className="text-xs text-muted">png, jpeg or webp, up to 5 MB. It stays on this computer and is never uploaded.</span>
        </div>
        {error && (
          <p role="alert" className="mt-1 text-sm text-bad">
            {error}
          </p>
        )}
        <label className="mt-3 flex flex-wrap items-center gap-3 text-sm">
          Dim
          <input type="range" min={0} max={MAX_DIM} step={5} value={dim} onChange={(e) => set({ tableDim: Number(e.target.value) })} aria-label="Dim the background" />
          <span>{dim}%</span>
        </label>
      </fieldset>
      <label className="flex items-center gap-3 text-sm">
        Opponent's side
        <select className="rounded-md border border-line bg-surface px-2 py-1.5" value={side} onChange={(e) => set({ opponentSide: e.target.value as OpponentSide })} aria-label="Opponent's side">
          <option value="upright">Upright (default)</option>
          <option value="upside-down">Upside-down, like a real table</option>
        </select>
      </label>
      <label className="mt-3 flex items-center gap-2 text-sm">
        <input type="checkbox" checked={arrow} onChange={(e) => set({ showAttackArrow: e.target.checked })} />
        Show attack arrow
      </label>
      <p className="ml-6 mt-1 text-xs text-muted">The red frame marks the current target, including a blocker.</p>
      <details className="advanced-look text-sm">
        <summary>Advanced appearance</summary>
        <GlassSettings onePiece={onePiece} />
      </details>
    </div>
  );
}

function GlassSettings({ onePiece }: { onePiece: boolean }) {
  const { settings } = useServices();
  const glass = useSettings(s => s.glass);
  const bg = useSettings(s => s.tableBackground);
  const dim = useSettings(s => s.tableDim);
  const image = useSettings(s => s.tableImage);
  const solid = useSolidSurfaces();
  const active = glass.enabled && !solid;
  const background = backgroundLayers(bg, useIsDark(), dim, image, active) ?? "var(--bg)";
  const apply = (patch: Partial<typeof glass>) => settings.getState().set({ glass: { ...glass, ...patch } });

  return <div className="glass-settings">
    <div className="flex items-center justify-between gap-2">
      <label className="flex items-center gap-2 text-sm font-semibold">
        <input type="checkbox" checked={glass.enabled} onChange={e => apply({ enabled: e.target.checked })} />
        Frosted glass
      </label>
      <button type="button" className="text-xs font-semibold text-accent hover:underline"
        onClick={() => apply(defaultGlass)}>Reset glass</button>
    </div>
    {solid && <p className="text-xs text-muted">Your system accessibility settings keep the table opaque.</p>}
    <div aria-hidden="true" className="glass-preview" data-glass={active || undefined} style={{ background, ...glassStyle(glass) }}>
      <div className="glass-sample-mat">
        <div><CardBack size="fill" /></div>
        <div>{onePiece ? <DonFront /> : <CardBack size="fill" />}</div>
        <div />
      </div>
      <div className="glass-sample-panel"><strong>Your turn</strong><span>Main phase</span></div>
    </div>
    <fieldset disabled={!active} className="glass-sliders">
      <legend className="sr-only">Glass appearance</legend>
      {glassKeys.map(key => {
        const { label, min, max, unit } = glassControls[key];
        return <label key={key}>
          {label}
          <input type="range" min={min} max={max} value={glass[key]} aria-label={label}
            aria-valuetext={glass[key] + (unit === "px" ? " pixels" : unit)}
            onChange={e => apply({ [key]: e.target.valueAsNumber })} />
          <span>{glass[key]}{unit}</span>
        </label>;
      })}
    </fieldset>
  </div>;
}
