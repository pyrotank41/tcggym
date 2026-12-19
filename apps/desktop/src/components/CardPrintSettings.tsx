import { tide } from "../prints/tide.ts";
import { useRef, useState } from "react";
import { useServices, useSettings } from "../app/context.tsx";
import { checkImage, MAX_IMAGE_BYTES, toDataUrl } from "../lib/backgrounds.ts";
import type { DonFrontChoice, PersonalPrint, PrintChoice } from "../stores/settings.ts";
import { DonPrint } from "./DonFront.tsx";
import { Button } from "./Ui.tsx";

// Save a small, static crop without the original file's path or metadata.
async function personalPrint(file: File, front: boolean): Promise<PersonalPrint> {
  if (file.size > MAX_IMAGE_BYTES) throw Error("Choose a picture under 5 MB.");
  const bytes = new Uint8Array(await file.arrayBuffer());
  const check = checkImage(bytes);
  if (!check.ok) throw Error(check.reason);
  const image = new Image();
  // Use the validated type and a source allowed by the desktop image policy.
  image.src = toDataUrl(bytes, check.kind);
  try {
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = front ? 448 : 400;
    canvas.height = front ? 514 : 560;
    const { width, height } = canvas;
    const ctx = canvas.getContext("2d")!;
    const scale = Math.max(width / image.naturalWidth, height / image.naturalHeight);
    const w = image.naturalWidth * scale, h = image.naturalHeight * scale;
    ctx.fillStyle = "#251535";
    ctx.fillRect(0, 0, width, height);
    ctx.drawImage(image, (width - w) / 2, (height - h) / 2, w, h);
    const data = canvas.toDataURL("image/jpeg", 0.91);
    if (data.length > 600000 || !data.startsWith("data:image/jpeg;base64,")) throw Error();
    return data as PersonalPrint;
  } catch { throw Error("This picture could not be opened. Try another file."); }
}

function PrintRow({ slot }: { slot: "donFront" | "donPrint" | "backPrint" }) {
  const { settings } = useServices();
  const current = useSettings(s => s[slot]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  const front = slot === "donFront";
  const title = front ? "DON!! front" : slot === "donPrint" ? "DON!! back" : "Card back";
  const personal = current !== "tide" && current !== "ink" && current !== "dusk";
  const preview = (image: PersonalPrint) => front
    ? <DonPrint design={image} />
    : <img alt="" src={image} />;
  const [draft, setDraft] = useState<PersonalPrint | null>(null);
  const apply = (value: PrintChoice | DonFrontChoice) => {
    setDraft(null);
    settings.getState().set({ [slot]: value });
    setError("");
    try {
      if (localStorage.getItem("tcggym.print." + slot) === value) return;
    } catch { /* Private or full storage. */ }
    setError("Storage unavailable. This choice only lasts until you close the app.");
  };
  return <fieldset className="print-row" disabled={busy}>
    <legend>{title}</legend>
    <div className="print-choices">
      {front ? (["ink", "dusk"] as const).map(design => (
        <button type="button" key={design} aria-pressed={current === design} onClick={() => apply(design)}>
          <span aria-hidden="true"><DonPrint design={design} /></span>
          {design === "ink" ? "Ink" : "Dusk"}
        </button>
      )) : <button type="button" aria-label={"Tide " + title} aria-pressed={current === "tide"} onClick={() => apply("tide")}>
        <img alt="" src={tide[slot]} />Tide
      </button>}
      <Button aria-pressed={personal} aria-label={"Choose picture for " + title} onClick={() => file.current?.click()}>
        <span aria-hidden="true" className={personal ? undefined : "print-add"}>{personal ? preview(current) : "+"}</span>
        {personal ? "Change picture" : "My picture"}
      </Button>
      <input ref={file} type="file" hidden accept="image/png,image/jpeg,image/webp" aria-label={title + " picture file"}
        onChange={async e => {
          const f = e.currentTarget.files?.[0];
          e.currentTarget.value = "";
          if (!f) return;
          setDraft(null);
          setBusy(true);
          try { setDraft(await personalPrint(f, front)); setError(""); }
          catch (err) { setError(err instanceof Error ? err.message : "Choose another picture."); }
          finally { setBusy(false); }
        }} />
    </div>
    {draft && <div className="print-review">
      <div className="print-draft" role="img" aria-label={title + " preview"}>{preview(draft)}</div>
      <div>
        <p className="mb-2 text-sm">Preview at table size</p>
        <div className="flex flex-wrap gap-2">
          <Button kind="primary" onClick={() => apply(draft)}>Use picture</Button>
          <Button onClick={() => setDraft(null)}>Cancel</Button>
        </div>
      </div>
    </div>}
    {error && <p role="alert" className="text-sm text-bad">{error}</p>}
  </fieldset>;
}

export function CardPrintSettings({ onePiece = true }: { onePiece?: boolean }) {
  const { settings } = useServices();
  const depth = useSettings(s => s.cardDepth);
  const back = useSettings(s => s.backPrint);
  return <>
    <fieldset className="print-row">
      <legend>Card thickness</legend>
      <div className="print-choices">
        {(["flat", "subtle", "bold", "3d"] as const).map(value => (
          <button type="button" key={value} aria-pressed={depth === value}
            onClick={() => settings.getState().set({ cardDepth: value })} data-card-depth={value}>
            <img className="depth-sample" alt="" src={back === "tide" ? tide.backPrint : back} />
            {value === "flat" ? "Flat" : value === "subtle" ? "Subtle" : value === "bold" ? "Bold" : "3D"}
          </button>
        ))}
      </div>
    </fieldset>
    {depth === "3d" && <p className="mt-2 text-xs text-muted">
      Decks get thinner as you draw. Turn on card animations to lift and tilt cards on hover.
    </p>}
    {onePiece && <>
      <PrintRow slot="donFront" />
      <p className="mt-2 text-xs text-muted">Your picture fills the art area above Your Turn +1000.</p>
      <PrintRow slot="donPrint" />
    </>}
    <PrintRow slot="backPrint" />
    <p className="mt-3 text-sm text-muted">Pictures stay on this Mac. Choose a PNG, JPEG or WebP up to 5 MB. We crop from the center to fit the card.</p>
  </>;
}
