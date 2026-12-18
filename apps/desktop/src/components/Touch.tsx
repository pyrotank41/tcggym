import { createContext, useContext } from "react";
import type { Handle } from "@tcggym/engine-client";

/**
 * Touch has no hover, and no hidden second tap. With a coarse pointer on the phone page a tap on any card SELECTS it: the sheet then
 * shows the card large with one button per legal move involving it. Only a card that is a target in target mode (an attack, a given
 * resource, a card an open question picks) acts on the tap itself. A long press (about 0.45 s) opens the layout’s large card preview.
 * The value is null for a mouse, in the desktop page and in the replay viewer: cards behave exactly as before there.
 */
export interface TouchTap {
  /** The selected card. */
  tapped: Handle | null;
  select(handle: Handle): void;
  /** A long press began on this card. */
  zoom(handle: Handle): void;
}
export const TouchTapContext = createContext<TouchTap | null>(null);
export const useTouchTap = () => useContext(TouchTapContext);

/** How long a finger must stay on a card for the large view (ms), and how far it may wander (px). */
export const LONG_PRESS_MS = 450;
export const LONG_PRESS_SLOP = 10;
