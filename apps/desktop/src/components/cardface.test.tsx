import { screen, within } from "@testing-library/react";
import { FAKE_PACK, type CardInfo, type CardView, type PackInfo } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { CardBack, CardFace } from "./CardFace.tsx";
import { faceLayout, frameBackground, frameColors, NEUTRAL_FRAME } from "../lib/cardface.ts";
import { renderWith } from "../test/helpers.tsx";

// A pack with card-face hints. The words (stat names, colour words, kinds) are the pack's own; the interface knows none of them.
const hinted: PackInfo = {
  ...FAKE_PACK,
  stats: ["cost", "power", "counter", "life"],
  kinds: [
    { name: "leader", play_to: "board" },
    { name: "unit", play_to: "board" },
    { name: "spell", play_to: "trash" },
    { name: "place", play_to: "board" },
    { name: "token", play_to: "board" },
  ],
  card_face: {
    card_face_version: 1,
    stats: { cost: "cost", power: "power", counter: "counter", life: "life" },
    colors: { red: "#c0392b", blue: "#2b6cb0", yellow: "#d9a521" },
    resource_kinds: ["token"],
  },
};

const base = FAKE_PACK.cards[0]!;
const card = (over: Partial<CardInfo>): CardInfo => ({ ...base, colors: [], traits: [], attribute: null, flags: [], text: "", stats: {}, ...over });
const view = (handle = 1, extra: Partial<CardView> = {}): CardView => ({ handle, id: "X", rested: false, mods: [], ...extra });

const unit = card({ id: "A-1", name: "Red Unit", kind: "unit", colors: ["red"], stats: { cost: 3, power: 5000, counter: 1000 }, traits: ["Pirate", "Crew"], attribute: "strike", text: "Does a thing." });

function face(info: CardInfo | undefined, extra: Record<string, unknown> = {}) {
  const { container } = renderWith(<CardFace info={info} pack={hinted} size="lg" {...extra} />);
  return container.querySelector(".cf") as HTMLElement;
}

describe("card face with pack hints", () => {
  it("a one-colour card has a frame in that colour, a round cost badge, power, a counter tab, type banner, name, features and text", () => {
    const el = face(unit);
    expect(el.dataset["face"]).toBe("unit");
    expect(el.dataset["frame"]).toBe("1");
    expect(el.style.background).toContain("rgb(192, 57, 43)");
    expect(within(el).getByTestId("cf-cost")).toHaveTextContent("3");
    expect(within(el).getByTestId("cf-power")).toHaveTextContent("5000");
    expect(within(el).getByTestId("cf-counter")).toHaveTextContent("+1000");
    expect(within(el).getByTestId("cf-type")).toHaveTextContent("unit");
    expect(within(el).getByText("Red Unit")).toBeInTheDocument();
    expect(within(el).getByLabelText("Types and attribute")).toHaveTextContent("Pirate / Crew / strike");
    expect(within(el).getByText("Does a thing.")).toBeInTheDocument();
    expect(within(el).getByText("A-1")).toBeInTheDocument();
  });

  it("a two-colour card has a split frame", () => {
    const el = face(card({ id: "A-2", name: "Split", kind: "unit", colors: ["red", "blue"], stats: { cost: 4, power: 6000 } }));
    expect(el.dataset["frame"]).toBe("2");
    expect(el.style.background).toContain("linear-gradient");
    expect(el.style.background).toContain("#c0392b");
    expect(el.style.background).toContain("#2b6cb0");
  });

  it("a card without a counter value shows no counter tab, and a counter of 0 shows none either", () => {
    expect(within(face(card({ id: "A-3", name: "Plain", kind: "unit", colors: ["red"], stats: { cost: 1, power: 2000 } }))).queryByTestId("cf-counter")).toBeNull();
    expect(within(face(card({ id: "A-4", name: "Zero", kind: "unit", colors: ["red"], stats: { cost: 1, power: 2000, counter: 0 } }))).queryByTestId("cf-counter")).toBeNull();
  });

  it("a spell has cost and a type banner but no power", () => {
    const el = face(card({ id: "S-1", name: "Quick Spell", kind: "spell", colors: ["blue"], stats: { cost: 2, counter: 3000 }, text: "Do it." }));
    expect(el.dataset["face"]).toBe("plain");
    expect(within(el).getByTestId("cf-cost")).toHaveTextContent("2");
    expect(within(el).queryByTestId("cf-power")).toBeNull();
    expect(within(el).getByTestId("cf-type")).toHaveTextContent("spell");
    expect(within(el).getByTestId("cf-counter")).toHaveTextContent("+3000");
  });

  it("a leader (a card with the life stat) shows a life badge instead of a cost", () => {
    const el = face(card({ id: "L-1", name: "The Leader", kind: "leader", colors: ["yellow"], stats: { power: 5000, life: 4 } }));
    expect(el.dataset["face"]).toBe("life");
    expect(within(el).getByTestId("cf-life")).toHaveTextContent("4");
    expect(within(el).queryByTestId("cf-cost")).toBeNull();
    expect(within(el).getByTestId("cf-power")).toHaveTextContent("5000");
    expect(within(el).getByTestId("cf-type")).toHaveTextContent("leader");
  });

  it("a stat listed as 0 for life is not a life badge: an ordinary unit keeps its cost", () => {
    const el = face(card({ id: "A-5", name: "Zero Life", kind: "unit", colors: ["red"], stats: { cost: 2, power: 3000, life: 0 } }));
    expect(el.dataset["face"]).toBe("unit");
    expect(within(el).getByTestId("cf-cost")).toHaveTextContent("2");
    expect(within(el).queryByTestId("cf-life")).toBeNull();
  });

  it("a place (no power, no life) is a plain face with its own banner", () => {
    const el = face(card({ id: "P-1", name: "The Place", kind: "place", colors: ["blue"], stats: { cost: 2 } }));
    expect(el.dataset["face"]).toBe("plain");
    expect(within(el).getByTestId("cf-type")).toHaveTextContent("place");
  });

  it("a resource kind from the pack gets its own style: no cost, no power, no card colour", () => {
    const el = face(card({ id: "R-1", name: "Token!!", kind: "token" }));
    expect(el.dataset["face"]).toBe("resource");
    expect(el.querySelector(".cf-resource")).not.toBeNull();
    expect(within(el).queryByTestId("cf-cost")).toBeNull();
    expect(within(el).getByText("Token!!")).toBeInTheDocument();
  });

  it("missing data falls back to the id on a neutral frame without throwing", () => {
    const { container } = renderWith(<CardFace info={undefined} id="Z-9" pack={hinted} size="sm" />);
    const el = container.querySelector(".cf") as HTMLElement;
    expect(el.dataset["frame"]).toBe("0");
    expect(el.style.background).toContain("rgb(141, 147, 161)");
    expect(within(el).getAllByText("Z-9").length).toBeGreaterThan(0);
    expect(within(el).queryByTestId("cf-power")).toBeNull();
  });

  it("a colour word the pack has no entry for gets the neutral frame", () => {
    expect(face(card({ id: "C-1", name: "Odd", kind: "unit", colors: ["mauve"], stats: { cost: 1, power: 1000 } })).dataset["frame"]).toBe("0");
  });

  it("a bonus on a unit shows the effective power and marks it", () => {
    const el = face(unit, { view: view(1, { mods: [{ stat: "power", amount: 2000 }] }) });
    expect(within(el).getByTestId("cf-power")).toHaveTextContent("7000");
    expect(el.querySelector(".cf-power-mod")).not.toBeNull();
  });

  it("a tired card is marked, and a pack without hints keeps the generic face", () => {
    expect(face(unit, { view: view(1, { rested: true }) }).className).toContain("cf-rested");
    const { container } = renderWith(<CardFace info={unit} pack={{ ...hinted, card_face: null }} size="md" />);
    expect(container.querySelector(".cf")).toBeNull();
    expect(container.querySelector(".card-face")).not.toBeNull();
  });

  it("the type banner and the card id stay when the text is hidden (the preview shows the text elsewhere)", () => {
    const el = face(unit, { hideText: true });
    expect(within(el).queryByText("Does a thing.")).toBeNull();
    expect(within(el).getByTestId("cf-type")).toBeInTheDocument();
  });
});

describe("card back", () => {
  it("shows no card data", () => {
    const { container } = renderWith(<CardBack size="sm" label="Face-down card" />);
    expect(screen.getByRole("img", { name: "Face-down card" })).toBeInTheDocument();
    expect(container.textContent).toBe("");
    expect(container.querySelector(".cb")).not.toBeNull();
  });
});

describe("face layout (pure)", () => {
  it("picks at most two colours, in the card's order, skipping words the pack does not colour", () => {
    expect(frameColors(card({ colors: ["mauve", "red", "blue", "yellow"] }), hinted.card_face!.colors)).toEqual(["#c0392b", "#2b6cb0"]);
    expect(frameColors(card({ colors: ["Red"] }), hinted.card_face!.colors)).toEqual(["#c0392b"]);
    expect(frameColors(undefined, hinted.card_face!.colors)).toEqual([]);
  });
  it("the frame background is neutral, solid or split", () => {
    expect(frameBackground([])).toBe(NEUTRAL_FRAME);
    expect(frameBackground(["#111111"])).toBe("#111111");
    expect(frameBackground(["#111111", "#222222"])).toContain("linear-gradient(115deg, #111111 0 50%, #222222 50% 100%)");
  });
  it("a pack without hints gives a plain layout with no hinted parts", () => {
    const m = faceLayout(unit, undefined, FAKE_PACK);
    expect([m.cost, m.power, m.counter, m.life]).toEqual([undefined, undefined, undefined, undefined]);
    expect(m.variant).toBe("plain");
  });
  it("stats without a place on the face are listed as extras", () => {
    expect(faceLayout(card({ stats: { cost: 1, power: 2, rarity: 3, zero: 0 } }), undefined, hinted).extras).toEqual([["rarity", 3]]);
  });
});


describe("local card designs", () => {
  it("replaces saved Classic backs with Tide without overwriting a personal image", async () => {
    const { createSettingsStore } = await import("../stores/settings.ts");
    localStorage.clear();
    localStorage.setItem("tcggym.print.donPrint", "classic");
    localStorage.setItem("tcggym.print.backPrint", "classic");
    expect(createSettingsStore().getState()).toMatchObject({ donPrint: "tide", backPrint: "tide" });
    const backPrint = "data:image/jpeg;base64,AQ==";
    localStorage.setItem("tcggym.print.backPrint", backPrint);
    expect(createSettingsStore().getState()).toMatchObject({ donPrint: "tide", backPrint });
    localStorage.clear();
  });

  it("saves the DON!! front and thickness independently and keeps the bonus on custom art", async () => {
    const { CardPrintSettings } = await import("./CardPrintSettings.tsx");
    const { createSettingsStore } = await import("../stores/settings.ts");
    const { fireEvent, act } = await import("@testing-library/react");
    localStorage.clear();
    localStorage.setItem("tcggym.settings", JSON.stringify({ cardDepth: "invalid" }));
    localStorage.setItem("tcggym.print.donFront", "https://example.invalid/card.png");
    const { container, services } = renderWith(<>
      <CardPrintSettings />
      <CardFace pack={{ ...hinted, game: "onepiece", cards: [card({ id: "DON", kind: "don" })] }} info={undefined} id="DON" />
    </>);
    const state = () => createSettingsStore().getState();
    expect(state()).toMatchObject({ cardDepth: "flat", donFront: "ink" });
    const print = container.querySelector(".don-print")!;
    const ink = print.innerHTML;
    fireEvent.click(screen.getByRole("button", { name: "Subtle" }));
    fireEvent.click(screen.getByRole("button", { name: "Dusk" }));
    expect(print.innerHTML).not.toBe(ink);
    expect(state()).toMatchObject({ cardDepth: "subtle", donFront: "dusk" });
    const photo = "data:image/jpeg;base64,AQ==";
    act(() => services.settings.getState().set({ donFront: photo }));
    expect(print.querySelector("image")).toHaveAttribute("href", photo);
    expect(print).toHaveTextContent("+1000");
    expect(state()).toMatchObject({ donFront: photo, donPrint: "tide", backPrint: "tide" });
    expect(localStorage.getItem("tcggym.settings")).not.toContain(photo);
    fireEvent.click(screen.getByRole("button", { name: "Ink" }));
    expect(print.innerHTML).toBe(ink);
    expect(state()).toMatchObject({ donFront: "ink", cardDepth: "subtle" });
    fireEvent.click(screen.getByRole("button", { name: "3D" }));
    expect(state()).toMatchObject({ donFront: "ink", cardDepth: "3d" });
    localStorage.clear();
  });

  it("keeps both sleeves independent of the face-up DON!! bonus, including after reopening", async () => {
    const { CardPrintSettings } = await import("./CardPrintSettings.tsx");
    const { createSettingsStore } = await import("../stores/settings.ts");
    const { fireEvent, act } = await import("@testing-library/react");
    localStorage.clear();
    const { container, services } = renderWith(<>
      <CardPrintSettings />
      <CardBack />
      <CardBack resource />
      <CardFace pack={{ ...hinted, game: "onepiece" }} info={card({ id: "DON", name: "DON!!", kind: "token" })} />
    </>);
    const printed = () => Array.from(container.querySelectorAll(".card-print-image"), el => el.getAttribute("src"));
    const { tide } = await import("../prints/tide.ts");
    expect(printed()).toEqual([tide.backPrint, tide.donPrint]);
    expect(screen.getByRole("img", { name: "DON!! · Your Turn +1000" })).toHaveTextContent("+1000");
    expect(tide.backPrint).not.toEqual(tide.donPrint);
    const sleeve = "data:image/jpeg;base64,AQ==";
    const resource = "data:image/jpeg;base64,Ag==";
    act(() => services.settings.getState().set({ donPrint: resource, backPrint: sleeve }));
    expect(printed()).toEqual([sleeve, resource]);
    expect(container.querySelector("[data-don-front]")).not.toBeNull();
    expect(createSettingsStore().getState().donPrint).toBe(resource);
    expect(screen.queryByRole("button", { name: /Classic/i })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Tide DON!! back" }));
    expect(printed()).toEqual([sleeve, tide.donPrint]);
    expect(createSettingsStore().getState().backPrint).toBe(sleeve);
    fireEvent.click(screen.getByRole("button", { name: "Tide Card back" }));
    expect(createSettingsStore().getState()).toMatchObject({ donPrint: "tide", backPrint: "tide" });
    expect(printed()).toEqual([tide.backPrint, tide.donPrint]);
    localStorage.clear();
  });
});

describe("One Piece paper face", () => {
  const pack = { ...hinted, game: "onepiece" };
  it("prints data and divides a two-colour frame and six wedges on the table", () => {
    const info = card({
      id: "TC01-016", name: "Quartermaster", kind: "character", colors: ["red", "blue"],
      stats: { cost: 4, power: 5000, counter: 1000 }, attribute: "Strike", traits: ["Airship Crew"],
      text: "[Blocker]\n[DON!! x1] [On Play] Draw 1 card.\n[Trigger] Play this card.", rarity: "R", block: "3",
    });
    const { container } = renderWith(<CardFace info={info} pack={pack} size="sm" hideText />);
    expect(screen.getByTestId("cf-cost")).toHaveTextContent("4");
    expect(screen.getByTestId("cf-power")).toHaveTextContent("5000");
    expect(screen.getByTestId("cf-counter")).toHaveTextContent("+1000");
    expect(container.querySelector(".op-attr")).toHaveTextContent("Strike");
    expect(container.querySelector(".op-name")).toHaveTextContent(info.name);
    expect(container.querySelector(".op-traits")).toHaveTextContent("Airship Crew");
    expect(container.querySelector(".op-number")).toHaveTextContent("TC01-016R3");
    expect(container.querySelector(".op-timing")).toHaveTextContent("On Play");
    expect(container.querySelector(".op-don")).toHaveTextContent("DON!! x1");
    expect(container.querySelector(".op-keyword")).toHaveTextContent("Blocker");
    expect(container.querySelector(".op-effect")).toHaveTextContent("Draw 1 card.");
    expect(container.querySelector(".op-trigger")).toHaveTextContent("Play this card.");
    const print = container.querySelector<HTMLElement>(".op-face")!;
    expect(print).not.toHaveTextContent(/red|blue/i);
    expect(print.style.getPropertyValue("--left")).toBe("#c8202f");
    expect(print.style.getPropertyValue("--right")).toBe("#1d6fb8");
    const wedges = [...print.querySelectorAll(".op-hex polygon:not([fill=none])")];
    expect(wedges.map((w) => w.getAttribute("fill"))).toEqual(["#1d6fb8", "#124a7d", "#1d6fb8", "#8f1420", "#c8202f", "#8f1420"]);
  });

  it("uses life instead of cost and keeps inline trigger references inside the effect", () => {
    const info = card({ kind: "leader", stats: { life: 4, cost: 0, power: 5000 }, text: "Choose a card with [Trigger] in your hand." });
    const { container } = renderWith(<CardFace info={info} pack={pack} />);
    expect(screen.getByTestId("cf-life")).toHaveTextContent("4");
    expect(screen.queryByTestId("cf-cost")).toBeNull();
    expect(container.querySelector(".op-trigger")).toBeNull();
  });
});
