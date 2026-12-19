import type { CardInfo } from "@tcggym/engine-client";
import type { CSSProperties } from "react";
import type { FaceLayout } from "../lib/cardface.ts";
import { cardRules } from "../lib/cards.ts";
import "./one-piece-face.css";

type Ink = readonly [string, string];
const colors: Record<string, Ink> = {
  red: ["#c8202f", "#8f1420"],
  green: ["#1f8a4c", "#145e33"],
  blue: ["#1d6fb8", "#124a7d"],
  purple: ["#7a3aa8", "#52256f"],
  black: ["#303038", "#111117"],
  yellow: ["#f2c528", "#725307"],
};
const neutral: Ink = ["#596070", "#353946"];
const vertices = ["20,3", "34.7,11.5", "34.7,28.5", "20,37", "5.3,28.5", "5.3,11.5"];

function ColorHex({ left, right }: { left: Ink; right: Ink }) {
  return <svg className="op-hex" viewBox="0 0 40 40" aria-hidden="true">
    {vertices.map((v, i) => <polygon key={v} points={["20,20", v, vertices[(i + 1) % 6]].join(" ")}
      fill={(i < 3 ? right : left)[i % 2]} stroke="#ffffff90" />)}
    <polygon points={vertices.join(" ")} fill="none" stroke="#fff" strokeWidth="2" />
  </svg>;
}

const keyword = /^(?:blocker|rush(?:\s*:\s*character)?|double attack|banish|unblockable|piercing|reboot)$/i;
const timing = /^(?:on play|on k\.?o\.?|on block|when attacking|when hit|when activated|once per turn|your turn|opponent's turn|activate:\s*main|main|counter|end of (?:your|your opponent's) turn|start of your turn|trigger)$/i;

// Older packs also use bare timing prefixes and keyword sentences.
function tagged(text: string) {
  return text.split(/(\[[^\]\n]+\]|\b(?:Main|Counter|On Play|When Attacking|Activate: Main):|\b(?:Blocker|Rush|Double Attack|Banish|Unblockable)(?=\.|$))/gi)
    .map((part, i) => {
      if (!(i % 2)) return part;
      const label = part.replace(/^\[|\]$|:$/g, "");
      const tone = /^don!!\s*[x×]\s*\d+/i.test(label) ? "don" : keyword.test(label) ? "keyword" : timing.test(label) ? "timing" : null;
      return tone ? <span key={i} className={"op-tag op-" + tone}>{label}</span> : part;
    });
}

function Rules({ info }: { info: CardInfo }) {
  const text = cardRules(info) ?? "";
  // References to [Trigger] inside an effect are distinct from the trigger itself.
  const marker = /(?:^|\n)\s*\[Trigger\]\s*|\bTrigger:\s*/i.exec(text);
  const effect = marker ? text.slice(0, marker.index).trim() : text;
  const trigger = marker ? text.slice(marker.index + marker[0].length).trim() : "";
  const flags = (info.flags ?? []).map((f) => f.replaceAll("-", " "))
    .filter((f) => keyword.test(f) && !effect.toLowerCase().includes(f.toLowerCase()));
  const lines = text.split("\n").length;
  const density = text.length + 22 * (lines - 1);
  return <div className="op-rules" style={{ "--print-size": density > 440 ? 9 : density > 310 ? 10 : density > 210 ? 11 : 12 } as CSSProperties}>
    <div className="op-effect">
      {flags.map((f) => <span className="op-tag op-keyword" key={f}>{f}</span>)}
      {tagged(effect)}
    </div>
    {trigger && <div className="op-trigger"><strong>Trigger</strong><span>{tagged(trigger)}</span></div>}
  </div>;
}

export function OnePieceFace({ info, layout }: { info: CardInfo; layout: FaceLayout }) {
  const left = colors[info.colors[0]?.toLowerCase() ?? ""] ?? neutral;
  const right = colors[info.colors[1]?.toLowerCase() ?? ""] ?? left;
  const leader = info.kind === "leader";
  const character = info.kind === "character";
  const traits = info.traits.join(" / ");
  const style = {
    "--left": left[0], "--right": right[0], "--deep": left[1],
    "--ink": left === colors.yellow && right === colors.yellow ? "#241d0a" : "#fff",
    "--right-ink": right === colors.yellow ? "#241d0a" : "#fff",
    "--name-size": Math.min(24, (leader ? 305 : 350) / Math.max(1, info.name.length)),
    "--traits-size": Math.min(10, 196 / Math.max(1, traits.length)),
  } as CSSProperties;
  const outline = left !== right && (left === colors.yellow || right === colors.yellow);
  return <div className="op-face" style={style}>
    <div className="op-paper" />
    {!leader && layout.cost !== undefined && <span className="op-cost" data-testid="cf-cost" data-modified={layout.costModified}>{layout.cost}</span>}
    {(leader || character) && <>
      {layout.power !== undefined && <span className="op-power" data-testid="cf-power" data-modified={layout.powerModified}>{layout.power}</span>}
      {info.attribute && <span className="op-attr">{info.attribute}</span>}
    </>}
    {character && layout.counter !== undefined && <span className="op-counter" data-testid="cf-counter">COUNTER <b>+{layout.counter}</b></span>}
    <Rules info={info} />
    <div className="op-type" data-testid="cf-type">{info.kind}</div>
    <div className="op-name" data-outline={outline}>{info.name}</div>
    {traits && <div className="op-traits">{traits}</div>}
    {leader && layout.life !== undefined && <div className="op-life" data-testid="cf-life">{layout.life}<small>LIFE</small></div>}
    <ColorHex left={left} right={right} />
    <div className="op-number">{info.id}
      {info.rarity && <span>{info.rarity}</span>}
      {info.block && <b>{info.block}</b>}
    </div>
  </div>;
}
