// Read old desktop keys only here. Normal saves write the current format.
// Preserve the original values until the player explicitly saves changes.
export function localOptions<T extends Record<string, unknown>>(data: T) {
  const fields: Record<string, unknown> = { ...data };
  for (const [old, current] of [["training", "allowUndo"], ["botDelayMs", "programDelayMs"]] as const) {
    if (!(current in fields) && old in fields) fields[current] = fields[old];
  }
  return fields as T;
}

export function localMode<T extends string>(mode: T): T | "program" {
  return mode === "ai" ? "program" : mode;
}

export function previousMatchKey(pack: string, version: string) {
  return JSON.stringify(["tcggym.match", pack, version, "ai"]);
}
