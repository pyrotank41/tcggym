import type { ReactNode } from "react";
import "./Markdown.css";

// A tiny Markdown reader for the rules text that packs ship: headings, paragraphs, bulleted and numbered lists, bold, italic and code.
// It builds React elements only (never raw HTML), so nothing in the text can inject markup.

function inline(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  const re = /\*\*([^*]+)\*\*|\*([^*]+)\*|`([^`]+)`/g;
  let at = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text))) {
    if (m.index > at) out.push(text.slice(at, m.index));
    if (m[1] !== undefined) out.push(<strong key={out.length}>{m[1]}</strong>);
    else if (m[2] !== undefined) out.push(<em key={out.length}>{m[2]}</em>);
    else out.push(<code key={out.length}>{m[3]}</code>);
    at = m.index + m[0].length;
  }
  if (at < text.length) out.push(text.slice(at));
  return out;
}

type Block =
  | { kind: "heading"; level: number; text: string }
  | { kind: "para"; text: string }
  | { kind: "list"; ordered: boolean; items: string[] };

export function parseMarkdown(source: string): Block[] {
  const blocks: Block[] = [];
  let para: string[] = [];
  const flush = () => {
    if (para.length) blocks.push({ kind: "para", text: para.join(" ") });
    para = [];
  };
  for (const raw of source.replace(/\r\n?/g, "\n").split("\n")) {
    const line = raw.trimEnd();
    const heading = /^(#{1,6})\s+(.*)$/.exec(line);
    const bullet = /^\s*[-*]\s+(.*)$/.exec(line);
    const number = /^\s*\d+[.)]\s+(.*)$/.exec(line);
    const last = blocks.at(-1);
    if (!line.trim()) flush();
    else if (heading) { flush(); blocks.push({ kind: "heading", level: heading[1]!.length, text: heading[2]! }); }
    else if (bullet || number) {
      flush();
      const ordered = !!number;
      const text = (bullet ?? number)![1]!;
      if (para.length === 0 && last?.kind === "list" && last.ordered === ordered) last.items.push(text);
      else blocks.push({ kind: "list", ordered, items: [text] });
    } else if (/^\s+\S/.test(raw) && para.length === 0 && last?.kind === "list") last.items[last.items.length - 1] += " " + line.trim();
    else para.push(line.trim());
  }
  flush();
  return blocks;
}

/** Renders Markdown text readably. `headingOffset` shifts heading levels down (a page title above already uses h1). */
export function Markdown({ source, headingOffset = 1, className }: { source: string; headingOffset?: number; className?: string }) {
  return (
    <div className={["md", className].filter(Boolean).join(" ")}>
      {parseMarkdown(source).map((b, i) => {
        if (b.kind === "heading") {
          const Tag = `h${Math.min(6, b.level + headingOffset)}` as "h2";
          return <Tag key={i}>{inline(b.text)}</Tag>;
        }
        if (b.kind === "para") return <p key={i}>{inline(b.text)}</p>;
        const List = b.ordered ? "ol" : "ul";
        return <List key={i}>{b.items.map((t, j) => <li key={j}>{inline(t)}</li>)}</List>;
      })}
    </div>
  );
}
