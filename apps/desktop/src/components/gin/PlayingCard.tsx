import { useId, type CSSProperties } from "react";
import { cardName, parseCard, type ParsedCard, type Suit } from "./cards.ts";

// Our own drawing of the standard deck: corner indices, the traditional pip
// layouts and original court panels. Everything sits in a 250 x 350 box.

const W = 250;
const H = 350;
export const RED_INK = "#bc2757";
export const BLACK_INK = "#20232a";
const PAPER = "#fbfaf6";
const FONT = "'Barlow Condensed', 'Arial Narrow', sans-serif";

/** One suit symbol in a 100 x 100 box. */
function SuitShape({ suit }: { suit: Suit }) {
  switch (suit) {
    case "H":
      return <path d="M50 95C41 80 4 59 4 31C4 15 15 5 29 5C39 5 46 11 50 21C54 11 61 5 71 5C85 5 96 15 96 31C96 59 59 80 50 95Z" />;
    case "D":
      return <path d="M50 2C61 20 74 36 89 50C74 64 61 80 50 98C39 80 26 64 11 50C26 36 39 20 50 2Z" />;
    case "S":
      return <path d="M50 3C58 20 95 40 95 64C95 79 84 88 72 88C63 88 56 84 53 78C54 87 58 92 67 97H33C42 92 46 87 47 78C44 84 37 88 28 88C16 88 5 79 5 64C5 40 42 20 50 3Z" />;
    case "C":
      return (
        <>
          <circle cx="50" cy="28" r="21" />
          <circle cx="27" cy="61" r="21" />
          <circle cx="73" cy="61" r="21" />
          <circle cx="50" cy="55" r="12" />
          <path d="M46 56C46 77 41 89 31 97H69C59 89 54 77 54 56Z" />
        </>
      );
  }
}

/** A suit symbol of `size` centred on (x, y); `flip` turns it upside down, as on the lower half of a card. */
function Pip({ suit, x, y, size, flip = false, body = false }: { suit: Suit; x: number; y: number; size: number; flip?: boolean; body?: boolean }) {
  return (
    <g data-pip={body ? "" : undefined} transform={`translate(${x} ${y})${flip ? " rotate(180)" : ""} scale(${size / 100}) translate(-50 -50)`}>
      <SuitShape suit={suit} />
    </g>
  );
}

const L = 82;
const C = 125;
const R = 168;
const TOP = 74;
const LOW = 276;
const MID = 175;
const Q1 = 141;
const Q3 = 209;
type Spot = [number, number];

/** The traditional pip positions of the number cards (2-10). */
export const PIP_LAYOUTS: Record<number, Spot[]> = {
  2: [[C, TOP], [C, LOW]],
  3: [[C, TOP], [C, MID], [C, LOW]],
  4: [[L, TOP], [R, TOP], [L, LOW], [R, LOW]],
  5: [[L, TOP], [R, TOP], [C, MID], [L, LOW], [R, LOW]],
  6: [[L, TOP], [R, TOP], [L, MID], [R, MID], [L, LOW], [R, LOW]],
  7: [[L, TOP], [R, TOP], [C, (TOP + MID) / 2], [L, MID], [R, MID], [L, LOW], [R, LOW]],
  8: [[L, TOP], [R, TOP], [C, (TOP + MID) / 2], [L, MID], [R, MID], [C, (MID + LOW) / 2], [L, LOW], [R, LOW]],
  9: [[L, TOP], [R, TOP], [L, Q1], [R, Q1], [C, MID], [L, Q3], [R, Q3], [L, LOW], [R, LOW]],
  10: [[L, TOP], [R, TOP], [C, (TOP + Q1) / 2], [L, Q1], [R, Q1], [L, Q3], [R, Q3], [C, (Q3 + LOW) / 2], [L, LOW], [R, LOW]],
};

function Index({ card }: { card: ParsedCard }) {
  const ten = card.rankLabel === "10";
  return (
    <g>
      <text x="27" y="58" textAnchor="middle" fontFamily={FONT} fontWeight="700" fontSize="50"
        {...(ten ? { textLength: 42, lengthAdjust: "spacingAndGlyphs" } : {})}>{card.rankLabel}</text>
      <Pip suit={card.suit} x={27} y={80} size={26} />
    </g>
  );
}

function Crown({ rank, tone, ink }: { rank: number; tone: string; ink: string }) {
  if (rank === 13) {
    const peaks: Spot[] = [[88, 78], [106.5, 70], [125, 63], [143.5, 70], [162, 78]];
    return (
      <g>
        <polygon points="93,112 88,78 101,98 106.5,70 116,96 125,63 134,96 143.5,70 149,98 162,78 157,112" fill={tone} stroke={ink} strokeWidth="2.2" strokeLinejoin="round" />
        {peaks.map(([x, y]) => <circle key={x} cx={x} cy={y} r="4.6" fill={ink} />)}
        <rect x="91" y="110" width="68" height="13" rx="2.5" fill={ink} />
        {[106, 125, 144].map((x) => <path key={x} d={`M${x} 112.5l4 4-4 4-4-4z`} fill={PAPER} />)}
      </g>
    );
  }
  if (rank === 12) {
    return (
      <g>
        <path d="M97 112C93 97 99 86 108 83C110 94 114 100 118 104C116 90 119 79 125 72C131 79 134 90 132 104C136 100 140 94 142 83C151 86 157 97 153 112Z"
          fill={tone} stroke={ink} strokeWidth="2.2" strokeLinejoin="round" />
        <circle cx="125" cy="66" r="5.4" fill={ink} />
        <circle cx="107.5" cy="78" r="3.6" fill={ink} />
        <circle cx="142.5" cy="78" r="3.6" fill={ink} />
        <rect x="95" y="110" width="60" height="12" rx="6" fill={ink} />
        {[110, 125, 140].map((x) => <circle key={x} cx={x} cy="116" r="2.6" fill={PAPER} />)}
      </g>
    );
  }
  return (
    <g>
      <path d="M138 90C145 72 159 64 173 65C162 71 154 80 148 94Z" fill={tone} stroke={ink} strokeWidth="2" strokeLinejoin="round" />
      <path d="M100 112C100 93 111 84 125 84C139 84 150 93 150 112Z" fill={tone} stroke={ink} strokeWidth="2.2" strokeLinejoin="round" />
      <path d="M125 92l6 7-6 7-6-7z" fill={ink} />
      <rect x="97" y="110" width="56" height="12" rx="2.5" fill={ink} />
      {[111, 139].map((x) => <path key={x} d={`M${x} 112.5l3.5 3.5-3.5 3.5-3.5-3.5z`} fill={PAPER} />)}
    </g>
  );
}

/** Jack, queen and king: a framed, double-ended panel with a crown and a monogram medallion (our own design). */
function Court({ card, ink, uid }: { card: ParsedCard; ink: string; uid: string }) {
  const tint = card.red ? "#fbe9ef" : "#eeeaf8";
  const tone = card.red ? "#f3bccd" : "#cbbff0";
  const pattern = `${uid}-lattice`;
  return (
    <g data-court={card.rankLabel}>
      <defs>
        <pattern id={pattern} width="18" height="18" patternUnits="userSpaceOnUse" x="58" y="46">
          <path d="M9 0L18 9L9 18L0 9Z" fill="none" stroke={ink} strokeOpacity=".13" strokeWidth=".9" />
        </pattern>
      </defs>
      <rect x="52" y="40" width="146" height="270" rx="10" fill={tint} stroke={ink} strokeWidth="1.8" />
      <rect x="58" y="46" width="134" height="258" rx="6" fill={`url(#${pattern})`} stroke={ink} strokeOpacity=".5" strokeWidth=".8" />
      <line x1="58" x2="192" y1={MID} y2={MID} stroke={ink} strokeOpacity=".45" strokeWidth=".9" />
      <Pip suit={card.suit} x={71} y={60} size={18} />
      <Pip suit={card.suit} x={179} y={290} size={18} flip />
      <Crown rank={card.rank} tone={tone} ink={ink} />
      <g transform={`rotate(180 ${C} ${MID})`}><Crown rank={card.rank} tone={tone} ink={ink} /></g>
      <circle cx={C} cy={MID} r="42" fill={PAPER} stroke={ink} strokeWidth="2.4" />
      <circle cx={C} cy={MID} r="36" fill="none" stroke={ink} strokeOpacity=".55" strokeWidth=".8" />
      <text x={C} y="197" textAnchor="middle" fontFamily={FONT} fontWeight="700" fontSize="62">{card.rankLabel}</text>
    </g>
  );
}

function Body({ card, ink, uid }: { card: ParsedCard; ink: string; uid: string }) {
  if (card.rank === 1) {
    return (
      <g>
        <circle cx={C} cy={MID} r="78" fill="none" stroke={ink} strokeOpacity=".22" strokeWidth="1.4" />
        <circle cx={C} cy={MID} r="72" fill="none" stroke={ink} strokeOpacity=".14" strokeWidth=".8" />
        <Pip suit={card.suit} x={C} y={MID} size={card.suit === "S" ? 118 : 104} body />
      </g>
    );
  }
  if (card.rank > 10) return <Court card={card} ink={ink} uid={uid} />;
  const size = card.rank >= 9 ? 38 : 43;
  return (
    <g>
      {PIP_LAYOUTS[card.rank]!.map(([x, y], i) => <Pip key={i} suit={card.suit} x={x} y={y} size={size} flip={y > MID} body />)}
    </g>
  );
}

const useUid = () => "pc" + useId().replace(/[^a-zA-Z0-9_-]/g, "");

export interface PlayingCardProps {
  id: string;
  /** CSS width (number: pixels). Left out: the `--cw` custom property of the surroundings, else 100px. Height follows at 5:7. */
  width?: number | string;
  className?: string;
  /** The card is described elsewhere (for example by the button around it). */
  decorative?: boolean;
  style?: CSSProperties;
}

/** The face of a standard playing card, drawn in SVG; crisp at every size. */
export function PlayingCard({ id, width, className, decorative = false, style }: PlayingCardProps) {
  const uid = useUid();
  const card = parseCard(id);
  const ink = card?.red ? RED_INK : BLACK_INK;
  const label = cardName(id);
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className={["pc", className].filter(Boolean).join(" ")} data-card={id}
      style={{ ...(width !== undefined ? { width } : {}), ...style }}
      {...(decorative ? { "aria-hidden": true } : { role: "img", "aria-label": label })}>
      <rect x=".75" y=".75" width={W - 1.5} height={H - 1.5} rx="15" fill={PAPER} stroke="#d8d3c8" strokeWidth="1.5" />
      {card ? (
        <g fill={ink}>
          <Index card={card} />
          <g transform={`rotate(180 ${C} ${MID})`}><Index card={card} /></g>
          <Body card={card} ink={ink} uid={uid} />
        </g>
      ) : (
        <text x={C} y={MID} textAnchor="middle" fontFamily={FONT} fontSize="40" fill={BLACK_INK}>{id}</text>
      )}
    </svg>
  );
}

/** The back of a card in the TCG Gym sleeve: lavender edge, plum field, a fine foil frame, lattice, rings, ellipses and a four-point star. */
export function CardBackFace({ width, className, label = "Face-down card", decorative = false, style }: Omit<PlayingCardProps, "id"> & { label?: string }) {
  const uid = useUid();
  const foil = "#dfd3ff";
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className={["pc pc-back", className].filter(Boolean).join(" ")} data-card-back=""
      style={{ ...(width !== undefined ? { width } : {}), ...style }}
      {...(decorative ? { "aria-hidden": true } : { role: "img", "aria-label": label })}>
      <defs>
        <radialGradient id={`${uid}-field`} cx="50%" cy="46%" r="70%">
          <stop stopColor="#5b4393" />
          <stop offset=".3" stopColor="#47337a" />
          <stop offset="1" stopColor="#1b1430" />
        </radialGradient>
        <pattern id={`${uid}-lattice`} width="22" height="22" patternUnits="userSpaceOnUse" x="3" y="9">
          <path d="M11 0L22 11L11 22L0 11Z" fill="none" stroke={foil} strokeOpacity=".13" strokeWidth="1" />
        </pattern>
      </defs>
      <rect width={W} height={H} rx="16" fill="#cab7ff" />
      <rect x="7" y="7" width={W - 14} height={H - 14} rx="11" fill={`url(#${uid}-field)`} />
      <rect x="22" y="22" width={W - 44} height={H - 44} rx="4" fill={`url(#${uid}-lattice)`} />
      <rect x="17" y="17" width={W - 34} height={H - 34} rx="7" fill="none" stroke={foil} strokeOpacity=".6" strokeWidth="1.5" />
      <rect x="22" y="22" width={W - 44} height={H - 44} rx="4" fill="none" stroke={foil} strokeOpacity=".28" strokeWidth=".8" />
      {[[C, 17], [C, H - 17], [17, MID], [W - 17, MID]].map(([x, y]) => (
        <path key={`${x}-${y}`} d={`M${x} ${y! - 7}l7 7-7 7-7-7z`} fill={foil} fillOpacity=".8" />
      ))}
      <g transform={`translate(${C} ${MID})`}>
        <circle r="62" fill="none" stroke={foil} strokeOpacity=".32" strokeWidth="1" strokeDasharray="2 5" />
        <circle r="52" fill="#1b1430" fillOpacity=".55" stroke={foil} strokeOpacity=".6" strokeWidth="1.4" />
        {[0, 30, 60, 90, 120, 150].map((a) => (
          <ellipse key={a} rx="46" ry="14" transform={`rotate(${a})`} fill="none" stroke={foil} strokeOpacity=".34" strokeWidth="1" />
        ))}
        <path d="M0-31C3-7 7-3 31 0C7 3 3 7 0 31C-3 7-7 3-31 0C-7-3-3-7 0-31Z" fill="#f4efff" />
      </g>
    </svg>
  );
}
