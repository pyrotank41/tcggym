import { DEFAULT_FILTERS as DEFAULT, type Filters } from "../../lib/decks.ts";
import { Button } from "../Ui.tsx";

const field = "hub-field";

function FilterSelect({ label, value, options, onChange }: { label: string; value: string; options: string[]; onChange(value: string): void }) {
  return <label>{label}<select className={field} value={value} onChange={(e) => onChange(e.target.value)}>
    <option value="">Any</option>
    {options.map((value) => <option key={value}>{value}</option>)}
  </select></label>;
}

export interface FilterMetadata { colors: string[]; kinds: string[]; sets: string[]; rarities: string[]; counters: string[]; costs: number[] }

const COST_CAP = 10;
const costActive = (f: Filters, n: number) => f.minCost === String(n) && f.maxCost === (n >= COST_CAP ? "" : String(n));

/** Colour, cost, kind and search are always visible (as in other deck builders); the rest sit in "More filters". */
export function FilterBar({ filters, change, reset, meta, leaderPicker, count, outsideCount }: {
  filters: Filters; change<K extends keyof Filters>(key: K, value: Filters[K]): void; reset(): void; meta: FilterMetadata; leaderPicker: boolean; count: number; outsideCount: number;
}) {
  const costs = [...new Set(meta.costs.map((n) => Math.min(n, COST_CAP)))].sort((a, b) => a - b);
  const pickCost = (n: number) => {
    const on = costActive(filters, n);
    change("minCost", on ? "" : String(n));
    change("maxCost", on || n >= COST_CAP ? "" : String(n));
  };
  const dirty = JSON.stringify({ ...filters, sort: "" }) !== JSON.stringify({ ...DEFAULT, sort: "" });
  return <div className="deck-filterbar">
    <div className="deck-search-row">
      <label className="deck-search">Search cards<input className={field} type="search" placeholder="Name, type or card text" value={filters.search} onChange={(e) => change("search", e.target.value)} /></label>
      <label className="deck-sort">Sort<select className={field} value={filters.sort} onChange={(e) => change("sort", e.target.value as Filters["sort"])}>
        <option value="cost">Cost</option><option value="name">Name</option><option value="number">Card number</option>
      </select></label>
    </div>
    {!!meta.colors.length && <fieldset className="deck-colors"><legend>Colours</legend>
      {meta.colors.map((color) => <label key={color} className="filter-chip"><input type="checkbox" checked={filters.colors.includes(color)}
        onChange={() => change("colors", filters.colors.includes(color) ? filters.colors.filter((x) => x !== color) : [...filters.colors, color])} /><span>{color}</span></label>)}
      {!!filters.colors.length && <button type="button" onClick={() => change("colors", [])} className="px-1 text-sm text-muted underline">Any colour</button>}
    </fieldset>}
    {!leaderPicker && costs.length > 0 && <div role="group" aria-label="Cost" className="deck-chips"><span className="deck-chips-label">Cost</span>
      {costs.map((n) => <button key={n} type="button" aria-label={`Cost ${n >= COST_CAP ? `${COST_CAP} or more` : n}`} aria-pressed={costActive(filters, n)} className="filter-chip filter-chip-btn" onClick={() => pickCost(n)}>{n >= COST_CAP ? `${COST_CAP}+` : n}</button>)}
    </div>}
    {!leaderPicker && meta.kinds.length > 1 && <div role="group" aria-label="Card kind" className="deck-chips"><span className="deck-chips-label">Kind</span>
      {meta.kinds.map((kind) => <button key={kind} type="button" aria-pressed={filters.kind === kind} className="filter-chip filter-chip-btn" onClick={() => change("kind", filters.kind === kind ? "" : kind)}>{kind}</button>)}
    </div>}
    <details className="deck-filters">
      <summary>More filters</summary>
      <div className="hub-form mt-2">
        {(["minPower", "maxPower"] as const).map((key, i) => <label key={key}>{["Min power", "Max power"][i]}
          <input className={field} type="number" value={filters[key]} onChange={(e) => change(key, e.target.value)} /></label>)}
        {!leaderPicker && (["minCost", "maxCost"] as const).map((key, i) => <label key={key}>{["Min cost", "Max cost"][i]}
          <input className={field} type="number" value={filters[key]} onChange={(e) => change(key, e.target.value)} /></label>)}
        <FilterSelect label="Counter" value={filters.counter} options={meta.counters} onChange={(x) => change("counter", x)} />
        <label>Type or trait<input className={field} value={filters.trait} onChange={(e) => change("trait", e.target.value)} /></label>
        {!!meta.sets.length && <FilterSelect label="Set" value={filters.set} options={meta.sets} onChange={(x) => change("set", x)} />}
        {!!meta.rarities.length && <FilterSelect label="Rarity" value={filters.rarity} options={meta.rarities} onChange={(x) => change("rarity", x)} />}
      </div>
      <div className="mt-3 flex flex-wrap gap-2">
        <label className="filter-chip"><input type="checkbox" checked={filters.trigger} onChange={(e) => change("trigger", e.target.checked)} />Has [Trigger]</label>
        <label className="filter-chip"><input type="checkbox" checked={filters.playable} onChange={(e) => change("playable", e.target.checked)} />Playable in the engine only</label>
      </div>
    </details>
    <div className="deck-result-row">
      <p role="status" className="text-sm text-muted">{count.toLocaleString()} {count === 1 ? "card" : "cards"}
        {outsideCount > 0 && ` · ${outsideCount.toLocaleString()} outside this format`}</p>
      <Button onClick={reset} disabled={!dirty}>Clear filters</Button>
    </div>
  </div>;
}
