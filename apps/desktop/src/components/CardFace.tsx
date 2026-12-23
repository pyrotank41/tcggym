import { OnePieceFace } from "./OnePieceFace.tsx";
import { DonFront } from "./DonFront.tsx";
import { tide } from "../prints/tide.ts";
import { useEffect, useState } from "react";
import type { CardInfo, CardView, PackInfo } from "@tcggym/engine-client";
import { cardRules, effectiveStat, hash, infoOf, offBoardKind, otherStats } from "../lib/cards.ts";
import { faceLayout } from "../lib/cardface.ts";
import { useArt, useServices, useSettings } from "../app/context.tsx";

/** `fill`: the card takes the size of its parent box (the board layout sizes cards from the window); text scales with the card. */
export type CardSize = "xs" | "sm" | "md" | "lg" | "fill";

const DIMS: Record<Exclude<CardSize, "fill">, { w: number; h: number }> = {
  xs: { w: 56, h: 78 },
  sm: { w: 84, h: 118 },
  md: { w: 112, h: 156 },
  lg: { w: 196, h: 274 },
};

/** Foil-like geometric print for cards without local art. The pack id never
 * enters the image, and face-down cards use a completely separate renderer. */
function Emblem({ id, round }: { id: string; round: boolean }) {
  const code = hash(id);
  const hue = [207, 236, 262, 290, 318, 343, 16, 38][code % 8]!;
  const points = 4 + ((code >> 5) & 3);
  const fill = (offset: number, light: number) => `hsl(${hue + offset} 78% ${light}%)`;
  return (
    <svg className="card-print" viewBox="0 0 100 100" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <rect width="100" height="100" fill={fill(0, 23)} />
      <path d="M0 0H100L0 84Z" fill={fill(18, 42)} />
      <path d="M0 0H26L100 65V100Z" fill={fill(-26, 56)} />
      <path d="M-10 106L100 10V29L23 100H0L100 24V26Z" fill={fill(24, 73)} />
      <path d="M0 68 100 0M-8 96 106 5M31 102 105 42M69 102 105 69" stroke="#fff" strokeWidth=".8" opacity=".65" />
      <g transform={"translate(56 53) rotate(" + (code % 45) + ")"}>
        <circle r="33" fill="#170f32" stroke={fill(24, 83)} strokeWidth="1.5" />
        <circle r="29" fill="none" stroke="#fff" strokeDasharray="1 3" opacity=".65" />
        {Array.from({ length: points }, (_, i) => (
          <g key={i} transform={"rotate(" + i * 360 / points + ")"}>
            {round ? <path d="M0 0Q-23-10 0-27Q19-13 0 0" fill={fill(-18, 75)} /> :
              <polygon points="0,0 -8,-11 0,-30 6,-12" fill={fill(-18, 75)} />}
            <path d="M0 0 0-27 6-12Z" fill={fill(15, 56)} />
          </g>
        ))}
        <path d="M0-18Q2-2 16 0Q2 2 0 18Q-2 2-16 0Q-2-2 0-18" fill="#fff6da" />
      </g>
    </svg>
  );
}

export function useCardArt(pack: PackInfo | null, cardId: string | undefined): string | null {
  const { client, platform } = useServices();
  const folder = useSettings((s) => s.artFolder);
  const revision = useArt((s) => s.revision);
  const [url, setUrl] = useState<string | null>(null);
  const wanted = !!pack && !!cardId && pack.art !== "own-faces" && (folder !== "" || platform.native || client.serverArt === true);
  useEffect(() => {
    let live = true;
    setUrl(null);
    if (wanted) client.cardArt(pack!.pack_id, folder, cardId!).then((u) => live && setUrl(u), () => undefined);
    return () => {
      live = false;
    };
  }, [wanted, client, pack, folder, cardId, revision]);
  return url;
}

/** Face-down card: nothing about it is shown. */
export function CardBack({ size = "md", label = "Face-down card", resource = false }: { size?: CardSize; label?: string; resource?: boolean }) {
  const slot = resource ? "donPrint" : "backPrint";
  const choice = useSettings((s) => s[slot]);
  const print = choice === "tide" ? tide[slot] : choice;
  const fill = size === "fill";
  const { w, h } = DIMS[fill ? "md" : size];
  return (
    <div role="img" aria-label={label} style={fill ? { width: "100%", height: "100%" } : { width: w, height: h }} className="cb">
      <img className="card-print-image" alt="" draggable={false} src={print} />
    </div>
  );
}

interface FaceProps {
  info: CardInfo | undefined;
  /** Id shown when the catalog does not know the card. */
  id?: string;
  view?: CardView;
  pack?: PackInfo | null;
  size?: CardSize;
  className?: string;
  /** The rules text is shown elsewhere (the preview panel gives it an area of its own). */
  hideText?: boolean;
  /** The card's picture when the caller already has it (null: none). Left out, the face gets its own. */
  art?: string | null;
  /** The board draws its own round count of attached cards: leave the face's own "+k" off. */
  hideAttached?: boolean;
}

/**
 * Our own card face, drawn from card data only (name, cost, power, kind, short text). A pack with `card_face.json` hints gets the
 * trading-card arrangement (`HintedFace`); a pack without keeps the generic face.
 */
export function CardFace(props: FaceProps) {
  if (props.pack?.game === "onepiece") {
    const kind = props.info?.kind ?? (props.id ? infoOf(props.pack, props.id)?.kind : undefined);
    if (kind === "don" || (kind && props.pack.card_face?.resource_kinds?.includes(kind))) return <DonFace {...props} />;
  }
  return props.pack?.game === "onepiece" || props.pack?.card_face ? <HintedFace {...props} /> : <GenericFace {...props} />;
}

function DonFace(props: FaceProps) {
  const size = props.size ?? "md";
  const dims = size === "fill" ? { width: "100%", height: "100%" } : { width: DIMS[size].w, height: DIMS[size].h };
  const info = props.info ?? (props.pack && props.id ? infoOf(props.pack, props.id) : undefined);
  // A format's variant DON!! (its own attach bonus, for example the Double DON!!) looks different at a glance.
  const variant = info?.attach_bonus !== undefined;
  return <div className={["cf card-face don-print", variant && "don-variant", props.view?.rested && "cf-rested", props.className].filter(Boolean).join(" ")}
    data-face="resource" data-variant={variant || undefined} aria-label={variant ? info!.name : "DON!!"} style={dims}>
    <DonFront bonus={info?.attach_bonus ?? props.pack?.attach?.bonus} double={variant} />
  </div>;
}

/** The unit's own status words and keywords, drawn on the art area. */
function Marks({ info, view, size, onlyStatuses = false }: { info: CardInfo | undefined; view: CardView | undefined; size: CardSize; /** The image already shows the printed keywords. */ onlyStatuses?: boolean }) {
  const printed = new Set(info?.flags ?? []);
  const statuses = (view?.flags ?? []).filter((f) => !printed.has(f));
  const keys = onlyStatuses ? [] : (info?.flags ?? []);
  if (size === "xs" || (statuses.length === 0 && keys.length === 0)) return null;
  return (
    <div className="cf-marks">
      {statuses.length > 0 && (
        <ul aria-label="Statuses">
          {statuses.map((f) => (
            <li key={f} className="cf-status" title={`Status: ${f} (until the end of the turn or battle, or while an effect holds)`}>
              {f}
            </li>
          ))}
        </ul>
      )}
      {keys.length > 0 && (
        <ul aria-label="Keywords">
          {keys.map((f) => (
            <li key={f} className="cf-key">
              {f}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** A card face in the arrangement of a trading card: frame in the card's colour(s), cost badge, power, counter tab, type banner, name bar, text box. */
function HintedFace({ info, id, view, pack = null, size = "md", className = "", hideText = false, hideAttached = false, art: given }: FaceProps) {
  const fill = size === "fill";
  const { w, h } = DIMS[fill ? "md" : size];
  const own = useCardArt(given === undefined ? pack : null, info?.id ?? id);
  const art = given === undefined ? own : given;
  const m = faceLayout(info, view, pack);
  const name = info?.name ?? id ?? "Unknown card";
  const attached = hideAttached ? 0 : (view?.attached?.length ?? 0);
  const round = offBoardKind(pack, m.kind);
  // The pack's images are scans of the whole printed card: show the image as the card, add only what is live (nothing printed is drawn twice).
  // Earlier One Piece packs predate art_covers. Their local library uses full scans.
  const covers = pack?.card_face?.art_covers ?? (pack?.game === "onepiece" ? "whole-card" : "art-window");
  if (art && covers === "whole-card") {
    return (
      <div
        className={`cf cf-whole card-face ${view?.rested ? "cf-rested" : ""} ${className}`}
        data-face="whole"
        data-kind={m.kind || undefined}
        style={fill ? { width: "100%", height: "100%" } : { width: w, height: h }}
        aria-label={name}
      >
        <img src={art} alt="" draggable={false} className="cf-whole-img" data-testid="cf-whole-img" />
        {m.costModified && m.cost !== undefined && (
          <span className="cf-cost cf-whole-cost cf-power-mod" title={`Cost ${m.cost} (printed ${m.baseCost})`} data-testid="cf-cost">
            {m.cost}
          </span>
        )}
        {m.powerModified && m.power !== undefined && (
          <span className="cf-power cf-power-mod cf-whole-power" title={`Power ${m.power} (printed ${m.basePower})`} data-testid="cf-power">
            {m.power}
          </span>
        )}
        <Marks info={info} view={view} size={size} onlyStatuses />
        {attached > 0 && (
          <span className="cf-attached" title={`${attached} attached`} aria-label={`${attached} attached`}>
            +{attached}
          </span>
        )}
      </div>
    );
  }
  if (!art && pack?.game === "onepiece" && info) {
    return <div className={["cf card-face op-print", view?.rested && "cf-rested", className].filter(Boolean).join(" ")}
      data-face={m.variant} data-kind={info.kind} data-frame={info.colors.length}
      style={fill ? { width: "100%", height: "100%" } : { width: w, height: h }}>
      <OnePieceFace info={info} layout={m} />
      <Marks info={info} view={view} size={size} onlyStatuses />
      {attached > 0 && <span className="cf-attached" aria-label={`${attached} attached`}>+{attached}</span>}
    </div>;
  }
  return (
    <div
      className={`cf card-face ${view?.rested ? "cf-rested" : ""} ${className}`}
      data-face={m.variant}
      data-kind={m.kind || undefined}
      data-frame={m.frame.length}
      style={{ ...(fill ? { width: "100%", height: "100%" } : { width: w, height: h }), background: m.frameBackground, ["--frame" as string]: m.frameBackground }}
    >
      <div className="cf-in">
        {m.variant === "resource" ? (
          <div className="cf-resource" aria-label={name}>
            <span className="cf-resource-ring">{name}</span>
          </div>
        ) : (
          <>
            <div className="cf-art">
              {art ? <img src={art} alt="" className="h-full w-full object-cover" /> : <Emblem id={info?.id ?? id ?? "?"} round={round} />}
              {m.life !== undefined ? (
                <span className="cf-life" title={m.alternateBadgeLabel === "life" ? "Life" : m.alternateBadgeLabel} data-testid="cf-life">
                  <i>{m.alternateBadgeLabel?.toUpperCase()}</i>
                  {m.life}
                </span>
              ) : (
                m.cost !== undefined && (
                  <span className="cf-cost" title="Cost" data-testid="cf-cost">
                    {m.cost}
                  </span>
                )
              )}
              {m.power !== undefined && (
                <span className={`cf-power ${m.powerModified ? "cf-power-mod" : ""}`} title={m.powerModified ? `Power ${m.power} (base ${m.basePower})` : "Power"} data-testid="cf-power">
                  {m.power}
                </span>
              )}
              {m.counter !== undefined && (
                <span className="cf-counter" title={`${m.responseBonusLabel === "counter" ? "Counter" : m.responseBonusLabel} +${m.counter}`} data-testid="cf-counter">
                  +{m.counter}
                </span>
              )}
              <Marks info={info} view={view} size={size} />
              {attached > 0 && (
                <span className="cf-attached" title={`${attached} attached`} aria-label={`${attached} attached`}>
                  +{attached}
                </span>
              )}
            </div>
            <div className="cf-type" data-testid="cf-type">
              {m.kind || "card"}
            </div>
            <div className="cf-name" title={name}>
              {name}
            </div>
            {m.features.length > 0 && (
              <p className="cf-features" aria-label="Types and attribute" title={m.features.join(", ")}>
                {m.features.join(" / ")}
              </p>
            )}
            {!hideText && info?.text && <p className="cf-text">{cardRules(info)}</p>}
            {m.extras.length > 0 && (
              <ul className="cf-extras" aria-label="Other stats">
                {m.extras.map(([k, v]) => (
                  <li key={k}>
                    {k} {v}
                  </li>
                ))}
              </ul>
            )}
            <span className="cf-id">{info?.id ?? id ?? ""}</span>
          </>
        )}
      </div>
    </div>
  );
}

function GenericFace({ info, id, view, pack = null, size = "md", className = "", hideText = false, hideAttached = false, art: given }: FaceProps) {
  const fill = size === "fill";
  const { w, h } = DIMS[fill ? "md" : size];
  const own = useCardArt(given === undefined ? pack : null, info?.id ?? id);
  const art = given === undefined ? own : given;
  const cost = effectiveStat(info, view, "cost");
  const power = effectiveStat(info, view, "power", pack?.attach, pack);
  const basePower = info?.stats["power"];
  const modded = power !== undefined && basePower !== undefined && power !== basePower;
  const kind = info?.kind ?? "";
  const round = offBoardKind(pack, kind);
  const head = round ? "#b9c4de" : "#dccfb4";
  const extras = otherStats(pack, info);
  const attached = hideAttached ? 0 : (view?.attached?.length ?? 0);
  const small = size === "xs" || size === "sm" || fill;
  // On a fluid card every size is a share of the card's own width (container query units).
  const q = (n: number) => (fill ? { fontSize: `${n}cqw` } : undefined);
  // Words on the card: traits, colours and the attribute word. Statuses: flags the unit has now that are not printed on it.
  const words = [...(info?.traits ?? []), ...(info?.colors ?? []), ...(info?.attribute ? [info.attribute] : [])];
  const printed = new Set(info?.flags ?? []);
  const statuses = (view?.flags ?? []).filter((f) => !printed.has(f));
  const nameSize = size === "xs" ? "text-[9px]" : small ? "text-[10px]" : size === "md" ? "text-[10px]" : "text-sm";
  return (
    <div
      className={`card-face relative flex shrink-0 flex-col overflow-hidden rounded-lg border border-[#8d93a1] bg-(--card-bg) text-(--card-ink) shadow-sm ${view?.rested ? "cf-rested" : ""} ${className}`}
      style={fill ? { width: "100%", height: "100%", containerType: "inline-size" } : { width: w, height: h }}
    >
      <div className="flex items-start gap-1 px-1 py-0.5" style={{ background: head }}>
        {cost !== undefined && (
          <span
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[#20232a] text-[11px] font-bold text-white"
            style={fill ? { width: "16cqw", height: "16cqw", fontSize: "9.5cqw" } : undefined}
            title="Cost"
          >
            {cost}
          </span>
        )}
        <span title={info?.name ?? id} className={`min-w-0 flex-1 break-words font-semibold leading-[1.1] ${fill ? "" : nameSize}`} style={q(12)}>
          {info?.name ?? id ?? "Unknown card"}
        </span>
      </div>
      {/* The art area carries every badge, so no badge ever covers the rules text below it. */}
      <div className="relative min-h-0 flex-1 border-y border-[#b9bcc5]">
        {art ? <img src={art} alt="" className="h-full w-full object-cover" /> : <Emblem id={info?.id ?? id ?? "?"} round={round} />}
        {size !== "xs" && (statuses.length > 0 || (info?.flags?.length ?? 0) > 0) && (
          <div className="absolute left-0.5 top-0.5 flex flex-col gap-0.5">
            {statuses.length > 0 && (
              <ul className="flex flex-col gap-0.5" aria-label="Statuses">
                {statuses.map((f) => (
                  <li key={f} className="rounded bg-[#b5472f] px-1 text-[8px] font-semibold uppercase leading-3 text-white" style={q(7.5)} title={`Status: ${f} (until the end of the turn or battle, or while an effect holds)`}>
                    {f}
                  </li>
                ))}
              </ul>
            )}
            {(info?.flags?.length ?? 0) > 0 && (
              <ul className="flex flex-col gap-0.5" aria-label="Keywords">
                {info!.flags!.map((f) => (
                  <li key={f} className="rounded bg-[#8a5fd0] px-1 text-[8px] font-semibold uppercase leading-3 text-white" style={q(7.5)}>
                    {f}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
        <div className="absolute right-0.5 top-0.5 flex flex-col items-end gap-0.5">
          {attached > 0 && (
            <span className="rounded bg-[#6b3fa0] px-1 text-[9px] font-semibold text-white" style={q(11)} title={`${attached} attached`} aria-label={`${attached} attached`}>
              {fill ? `+${attached}` : `+${attached} attached`}
            </span>
          )}
          {view?.rested && !fill && <span className="rounded bg-[#20232a] px-1 text-[9px] font-semibold uppercase text-white">rested</span>}
        </div>
        {extras.length > 0 && size !== "xs" && !fill && (
          <ul className="absolute bottom-0.5 left-0.5 flex flex-col gap-0.5" aria-label="Other stats">
            {extras.map(([k, v]) => (
              <li key={k} title={`${k} ${v}`} className="rounded bg-[#4b4f5c] px-1 text-[8px] font-semibold uppercase leading-3 text-white">
                {k} {v}
              </li>
            ))}
          </ul>
        )}
        {power !== undefined && (
          <span
            style={q(12)}
            className={`absolute bottom-0.5 right-0.5 flex min-w-6 items-center justify-center rounded-md px-1 text-xs font-bold ${modded ? "bg-(--modified-stat) text-white" : "bg-[#20232a] text-white"}`}
            title={modded ? `Power ${power} (base ${basePower})` : "Power"}
          >
            {power}
          </span>
        )}
      </div>
      {size !== "xs" && size !== "sm" && !fill && (
        <div className="px-1 text-[10px] font-medium uppercase tracking-wide text-(--card-muted)">{info?.response_only ? `${kind} · response` : kind}</div>
      )}
      {words.length > 0 && (size === "md" || size === "lg") && (
        <p className="truncate px-1 text-[9px] leading-tight text-(--card-muted)" aria-label="Traits and colours" title={words.join(", ")}>
          {words.join(" · ")}
        </p>
      )}
      {size === "lg" && !hideText && info?.text && <p className="max-h-20 overflow-y-auto px-1 pb-1 text-xs leading-tight text-(--card-muted)">{cardRules(info)}</p>}
    </div>
  );
}
