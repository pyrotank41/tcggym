import { useId } from "react";
import { useSettings } from "../app/context.tsx";
import type { DonFrontChoice } from "../stores/settings.ts";

/** An original ink burst and slanted block lettering for the face-up resource.
 * Render as one path per ink so ten overlapping cards remain cheap to draw. */
const burst = Array.from({ length: 96 }, (_, i) => {
  const angle = (i + 0.24 * Math.sin(i * 23)) * Math.PI / 48;
  const dx = Math.cos(angle), dy = Math.sin(angle);
  const edge = Math.min(120 / Math.abs(dx), 134 / Math.abs(dy));
  const tip = edge * (0.48 + 0.4 * ((i * 37) % 53) / 53);
  const thickness = i % 4 === 0 ? 4.4 : i % 3 === 0 ? 2.3 : 1.1;
  const point = (radius: number, offset: number) =>
    Math.round(120 + radius * dx - offset * dy) + " " + Math.round(134 + radius * dy + offset * dx);
  return "M" + point(edge + 3, -thickness) + "L" + point(tip, 0) + "L" + point(edge + 3, thickness) + "Z";
}).join("");

const letters = [
  "M0 0H27Q49 0 49 23V63Q49 86 27 86H0ZM18 16V70H23Q31 70 31 62V24Q31 16 23 16Z",
  "M54 22Q54 -2 79 -2Q104 -2 104 22V64Q104 88 79 88Q54 88 54 64ZM73 22V64Q73 72 79 72Q85 72 85 64V22Q85 14 79 14Q73 14 73 22Z",
  "M110 86V0H129L145 46V0H162V86H143L127 41V86Z",
  "M169 0H190L186 61H171ZM170 68H188V86H170Z",
  "M195 -4H216L211 60H197ZM196 67H214V86H196Z",
].join("");

/** `bonus`: the card's own attach bonus (a format's variant, for example +2000); `double`: draw the variant's distinct frame. */
export function DonFront({ bonus, double }: { bonus?: number; double?: boolean } = {}) {
  const design = useSettings(s => s.donFront);
  return <DonPrint design={design} bonus={bonus} double={double} />;
}

// The same print appears in the picker, on the table and during a flip. A format's variant DON!! (for example the Double DON!!)
// keeps the player's chosen print in a red frame and shows its own bonus.
export function DonPrint({ design, bonus = 1000, double = false }: { design: DonFrontChoice; bonus?: number; double?: boolean }) {
  const dusk = design === "dusk";
  const ink = dusk ? "#291944" : "#17141f";
  const paper = dusk ? "#382263" : "#fffcf3";
  const type = dusk ? "#fff3ff" : ink;
  const accent = dusk ? "#f589bf" : "#b79bff";
  // The ink burst's tips run past the paper; on the variant's red frame they would show, so they stay on the paper.
  const clip = useId().replace(/:/g, "");
  return <svg viewBox="0 0 240 336" width="100%" height="100%" preserveAspectRatio="none"
    role="img" aria-label={(double ? "Double DON!!" : "DON!!") + " · Your Turn +" + bonus} data-don-front="" data-don-double={double || undefined} fill={ink}>
    <rect width="240" height="336" rx="14" fill={double ? "var(--double-don-red)" : undefined} />
    {double && <rect x="2" y="2" width="236" height="332" rx="12" fill="none" stroke="var(--double-don-edge)" strokeWidth="2" data-don-double-frame="" />}
    <rect x="8" y="8" width="224" height="257" rx="7" fill={paper} />
    {double && <clipPath id={clip}><rect x="8" y="8" width="224" height="257" rx="7" /></clipPath>}
    {design === "ink" || dusk ? <>
      <path d={burst} fill={dusk ? "#b499ff" : ink} clipPath={double ? `url(#${clip})` : undefined} />
      <g transform="translate(120 132) rotate(-12) skewX(-9) translate(-108 -43)" fillRule="evenodd" strokeLinejoin="round">
        <path d={letters} transform="translate(3 8)" stroke={paper} strokeWidth="12" fill={accent} />
        <path d={letters} transform="translate(3 8)" fill={accent} />
        <path d={letters} fill={type} stroke={paper} strokeWidth="5" paintOrder="stroke" />
      </g>
    </> : <image x="8" y="8" width="224" height="257" href={design} preserveAspectRatio="xMidYMid slice" />}
    <g fill="#fffcf3" fontFamily="var(--display)" fontWeight="700">
      <text x="51" y="292" fontSize="25" textAnchor="middle">YOUR</text>
      <text x="51" y="317" fontSize="25" textAnchor="middle">TURN</text>
      <text x="93" y="319" fontSize="61" textLength="134" lengthAdjust="spacingAndGlyphs">+{bonus}</text>
    </g>
  </svg>;
}
