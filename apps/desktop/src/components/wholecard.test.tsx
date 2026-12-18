import { PreviewPanel } from "./Preview.tsx";
import { screen, waitFor } from "@testing-library/react";
import { FakeClient, FAKE_PACK, type CardInfo, type CardView, type EngineClient, type PackInfo } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { CardFace } from "./CardFace.tsx";
import { createServices } from "../app/context.tsx";
import { renderWith, testPlatform } from "../test/helpers.tsx";

const base = FAKE_PACK.cards[0]!;
const unit: CardInfo = { ...base, id: "A-1", name: "Red Unit", kind: "unit", colors: ["red"], traits: [], attribute: null, flags: ["rush"], text: "Does a thing.", stats: { cost: 3, power: 5000, counter: 1000 } };
const hint = (art_covers?: "whole-card" | "art-window"): PackInfo => ({
  ...FAKE_PACK,
  art: "external",
  stats: ["cost", "power", "counter", "life"],
  card_face: { card_face_version: 1, stats: { cost: "cost", power: "power", counter: "counter" }, colors: { red: "#c0392b" }, ...(art_covers ? { art_covers } : {}) },
});
const view = (extra: Partial<CardView> = {}): CardView => ({ handle: 1, id: "A-1", rested: false, mods: [], ...extra });

function services(withArt: boolean) {
  const client = new FakeClient();
  if (withArt) {
    (client as unknown as { serverArt: boolean }).serverArt = true;
    client.cardArt = async () => "/__art/p/A-1.png";
  }
  return createServices(client, testPlatform(), { programDelayMs: 0 });
}

describe("a pack whose images are whole cards (art_covers: whole-card)", () => {
  it("shows a downloaded WebP on both the table and the preview without choosing a folder", async () => {
    const client: EngineClient = new FakeClient();
    const source = "data:image/webp;base64,AAAA";
    const pack = { ...hint("whole-card"), pack_id: "onepiece-ruleset", game: "onepiece" };
    client.cardArt = async (game, folder, id) => game === pack.pack_id && !folder && id === unit.id ? source : null;
    renderWith(<>
      <CardFace info={unit} view={view()} pack={pack} size="fill" />
      <PreviewPanel card={{ info: unit }} pack={pack} stacked />
    </>, createServices(client, testPlatform()));
    await waitFor(() => expect(screen.queryAllByTestId("cf-whole-img")).toHaveLength(2));
    for (const img of screen.getAllByTestId("cf-whole-img")) expect(img).toHaveAttribute("src", source);
  });

  it("reads scans installed with a private pack on a fresh desktop", async () => {
    const client: EngineClient = new FakeClient();
    client.cardArt = async (_pack, folder, id) => folder === "" && id === "A-1" ? "/local/A-1.png" : null;
    const session = createServices(client, testPlatform());
    renderWith(<CardFace info={unit} view={view()} pack={hint("whole-card")} size="lg" />, session);
    expect(await screen.findByTestId("cf-whole-img")).toHaveAttribute("src", "/local/A-1.png");
  });

  it("shows the image as the entire card and draws none of the printed parts again", async () => {
    const { container } = renderWith(<CardFace info={unit} view={view()} pack={hint("whole-card")} size="lg" />, services(true));
    await waitFor(() => expect(container.querySelector("[data-testid='cf-whole-img']")).not.toBeNull());
    const img = container.querySelector("[data-testid='cf-whole-img']") as HTMLImageElement;
    expect(img.getAttribute("src")).toBe("/__art/p/A-1.png");
    for (const sel of [".cf-name", ".cf-type", ".cf-text", ".cf-art", ".cf-counter", ".cf-features", ".cf-id", ".cf-key"]) expect(container.querySelector(sel)).toBeNull();
    // power and cost are printed on the image: no badge while they are what is printed
    expect(screen.queryByTestId("cf-power")).toBeNull();
    expect(screen.queryByTestId("cf-cost")).toBeNull();
  });
  it("uses full scans for older One Piece packs while respecting explicit window art", async () => {
    for (const p of [hint(), hint("art-window")]) {
      const { container, unmount } = renderWith(<CardFace info={unit} view={view()} pack={{ ...p, game: "onepiece" }} />, services(true));
      await waitFor(() => expect(container.querySelector("img")).not.toBeNull());
      expect(!!container.querySelector(".cf-whole-img")).toBe(!p.card_face!.art_covers);
      unmount();
    }
  });
  it("adds a power badge only when the power differs from the printed one, and a cost badge likewise", async () => {
    const { container } = renderWith(<CardFace info={unit} view={view({ mods: [{ stat: "power", amount: 2000 } as never, { stat: "cost", amount: -1 } as never] })} pack={hint("whole-card")} size="lg" />, services(true));
    await waitFor(() => expect(container.querySelector("[data-testid='cf-whole-img']")).not.toBeNull());
    expect(screen.getByTestId("cf-power")).toHaveTextContent("7000");
    expect(screen.getByTestId("cf-cost")).toHaveTextContent("2");
  });
  it("keeps the live overlays: attached count and status words (not the printed keywords); a tired card dims", async () => {
    const { container } = renderWith(<CardFace info={unit} view={view({ rested: true, flags: ["rush", "frozen"], attached: [{ handle: 9, id: "A-1", rested: false, mods: [] }] })} pack={hint("whole-card")} size="md" />, services(true));
    await waitFor(() => expect(container.querySelector("[data-testid='cf-whole-img']")).not.toBeNull());
    expect(screen.getByLabelText("1 attached")).toBeInTheDocument();
    expect(screen.getByText("frozen")).toBeInTheDocument();
    expect(container.querySelector(".cf-key")).toBeNull();
    expect(container.querySelector(".cf-rested")).not.toBeNull();
  });
  it("a card without an image keeps the drawn face", () => {
    const { container } = renderWith(<CardFace info={unit} pack={hint("whole-card")} size="lg" />, services(false));
    expect(container.querySelector("[data-testid='cf-whole-img']")).toBeNull();
    expect(container.querySelector(".cf-name")).not.toBeNull();
    expect(container.querySelector(".cf-type")).not.toBeNull();
  });
  it("by default (no hint, or art-window) the image stays in the art window of the drawn face", async () => {
    for (const p of [hint(), hint("art-window")]) {
      const { container, unmount } = renderWith(<CardFace info={unit} pack={p} size="lg" />, services(true));
      await waitFor(() => expect(container.querySelector(".cf-art img")).not.toBeNull());
      expect(container.querySelector("[data-testid='cf-whole-img']")).toBeNull();
      expect(container.querySelector(".cf-name")).not.toBeNull();
      unmount();
    }
  });
});
