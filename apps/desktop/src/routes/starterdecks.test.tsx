import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type CardInfo, type DeckRulesInfo, type FormatInfo, type PackInfo, type PackSource } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { enterTestGame, openPlayMode, renderApp } from "../test/helpers.tsx";
import { otherReadyMade, starterFormats } from "../lib/starters.ts";

// Invented cards and products. Decks 1–5 use a rotated card; deck 12 has a two-colour Leader; 13 holds a banned card.
const card = (id: string, patch: Partial<CardInfo> = {}): CardInfo => ({
  ...FAKE_PACK.cards[0]!, id, name: id, kind: "character", colors: ["red"], text: "", traits: [], stats: { cost: 1, power: 1000 }, rarity: null, ...patch,
});
const code = (n: number) => `ST-${String(n).padStart(2, "0")}`;
const numbers = Array.from({ length: 13 }, (_, i) => i + 1);
const cards = [
  ...numbers.map((n) => card(`L-${n}`, { kind: "leader", stats: {}, name: `Captain ${n}`, colors: n === 12 ? ["red", "blue"] : ["red"] })),
  card("NEW"), card("OLD"), card("BAN"), card("RES", { kind: "resource", colors: [] }),
];
const starters = numbers.map((n) => ({ id: `st-${n}`, name: `Product ${n} [${code(n)}]`, size: 7,
  cards: [[`L-${n}`, 1], [n <= 5 ? "OLD" : n === 13 ? "BAN" : "NEW", 4], ["RES", 2]] as [string, number][] }));
const club = { id: "club", name: "Club deck [CL-01]", size: 7, cards: [["L-1", 1], ["NEW", 4], ["RES", 2]] as [string, number][] };
const rules: DeckRulesInfo = {
  leader_kind: "leader", colors_match_leader: true, copies_by_name: false, banned: [], restricted: [], official_format: null,
  kinds: [{ kind: "leader", min: 1, max: 1, max_copies: 1 }], fixed_cards: [["RES", 2]], unlimited: ["RES"], leader_counts: {}, sets: {},
};
const formats: FormatInfo[] = [
  { id: "standard-2026-01-01", name: "Standard Regulation", version: "1", banned: ["BAN"], effective_on: "2026-01-01", block_errors: { OLD: "OLD rotated out." } },
  { id: "extra-2026-01-01", name: "Extra Regulation", version: "1", banned: ["BAN"], effective_on: "2026-01-01" },
];
// Listed out of order: the screen sorts by product code.
const pack: PackInfo = { ...FAKE_PACK, cards, formats, decks: [club, ...[...starters].reverse()], deck_min: 7, deck_max: 7, max_copies: 4 };
class Starters extends FakeClient {
  override async loadPack(source: PackSource): Promise<PackInfo> { return { ...pack, pack_id: (await super.loadPack(source)).pack_id }; }
  async hubRules() { return rules; }
}

async function openDecks() {
  const app = renderApp({ client: new Starters() });
  await enterTestGame();
  await userEvent.click(screen.getByRole("link", { name: "Decks" }));
  await screen.findByRole("heading", { name: "Starter decks" });
  return app;
}
const tiles = (name = "Standard") => within(screen.getByRole("list", { name: `${name} starter decks` })).getAllByRole("button").map((b) => b.getAttribute("aria-label")!.split(", ")[1]);
const saved = (app: Awaited<ReturnType<typeof openDecks>>) => app.services.profile.getState().decks[pack.game] ?? [];

describe("starterFormats", () => {
  it("follows the installed rules, features recent one-colour Leaders, and the originals in Extra", () => {
    const [standard, extra] = starterFormats(pack, rules, "2026-06-01");
    expect(standard!.all.map((d) => d.code)).toEqual([12, 11, 10, 9, 8, 7, 6].map(code));
    expect(standard!.featured.map((d) => d.code)).toEqual([8, 9, 10, 11].map(code));
    expect(extra!.all.map((d) => d.code)).toEqual(numbers.slice(0, 12).map(code));
    expect(extra!.featured.map((d) => d.code)).toEqual([1, 2, 3, 4].map(code));
  });
  it("moves a deck as soon as a format's rules change", () => {
    const next = { ...pack, formats: [...formats, { ...formats[0]!, id: "standard-2026-05-01", effective_on: "2026-05-01", block_errors: {}, banned: ["NEW"] }] };
    expect(starterFormats(next, rules, "2026-04-30")[0]!.all).toHaveLength(7);
    expect(starterFormats(next, rules, "2026-05-01")[0]!.all.map((d) => d.code)).toEqual([13, 5, 4, 3, 2, 1].map(code));
  });
  it("tops up the featured decks when few Leaders have one colour", () => {
    const few = { ...pack, decks: starters.slice(9, 12) };
    expect(starterFormats(few, rules, "2026-06-01")[0]!.featured.map((d) => d.code)).toEqual([10, 11, 12].map(code));
  });
  it("leaves other ready-made decks and games without regulations alone", () => {
    expect(otherReadyMade(pack, rules, starterFormats(pack, rules, "2026-06-01"))).toEqual([club]);
    expect(starterFormats({ ...pack, decks: [club] }, rules)).toEqual([]);
    const plain = { ...pack, formats: [] };
    expect(otherReadyMade(plain, rules, starterFormats(plain, rules)).length).toBe(14);
  });
});

describe("Starter decks on the Decks tab", () => {
  it("lists your decks first, four starters per format, and other ready-made decks as before", async () => {
    await openDecks();
    expect(screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent)).toEqual(["Decks", "Your decks", "Starter decks", "Ready-made decks"]);
    expect(tiles()).toEqual([8, 9, 10, 11].map(code));
    expect(screen.getAllByRole("button", { name: /^Build from / }).map((b) => b.getAttribute("aria-label"))).toEqual(["Build from Club deck [CL-01]"]);
    await userEvent.click(screen.getByRole("button", { name: "Browse all 7 Standard decks" }));
    expect(tiles()).toEqual([12, 11, 10, 9, 8, 7, 6].map(code));
    const switcher = within(screen.getByRole("group", { name: "Starter deck format" }));
    await userEvent.click(switcher.getByRole("button", { name: "Extra" }));
    expect(switcher.getByRole("button", { name: "Extra" })).toHaveAttribute("aria-pressed", "true");
    expect(tiles("Extra")).toEqual([1, 2, 3, 4].map(code));
    await userEvent.click(screen.getByRole("button", { name: "Browse all 12 Extra decks" }));
    expect(tiles("Extra")).toHaveLength(12);
    await userEvent.click(screen.getByRole("button", { name: "Show fewer" }));
    expect(tiles("Extra")).toHaveLength(4);
  });

  it("searches every starter and points to the format with matches", async () => {
    await openDecks();
    const search = screen.getByRole("searchbox", { name: "Find decks" });
    await userEvent.type(search, "st-06");
    expect(tiles()).toEqual([code(6)]);
    expect(screen.queryByRole("button", { name: /^Browse all/ })).toBeNull();
    await userEvent.clear(search);
    await userEvent.type(search, "l-2");
    expect(screen.getByText("No Standard starter decks match your search.")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "See matches in Extra" }));
    expect(tiles("Extra")).toEqual([code(2)]);
    await userEvent.clear(search);
    await userEvent.type(search, "captain 13");
    expect(screen.getByText("No decks match your search.")).toBeVisible();
    expect(screen.queryByRole("heading", { name: "Starter decks" })).toBeNull();
  });

  it("edits a uniquely named copy, saving only on Save deck and leaving existing decks untouched", async () => {
    const app = await openDecks();
    const mine = { id: "mine", name: "Product 2", cards: [["L-2", 1]] as [string, number][] };
    app.services.profile.getState().putDeck(pack.game, mine);
    const mineBefore = JSON.stringify(saved(app));
    await userEvent.click(screen.getByRole("button", { name: "Extra" }));
    await userEvent.click(screen.getByRole("button", { name: "View Captain 2, ST-02" }));
    const viewer = within(screen.getByRole("dialog", { name: "Product 2 [ST-02]" }));
    expect(viewer.getByText("4 cards")).toBeVisible();
    expect(viewer.getByTestId("deck-viewer-legal")).toHaveTextContent("Allowed in Extra");
    expect(viewer.queryByRole("button", { name: "Copy to your decks" })).toBeNull();
    await userEvent.click(viewer.getByRole("button", { name: "Edit a copy" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByLabelText("Deck name")).toHaveValue("Product 2 (2)");
    expect(screen.getByRole("combobox", { name: "Format" })).toHaveValue("extra-2026-01-01");
    expect(JSON.stringify(saved(app))).toBe(mineBefore);

    await userEvent.click(within(screen.getByRole("list", { name: "Deck cards" })).getByRole("button", { name: /^Remove OLD/ }));
    await userEvent.click(screen.getByRole("button", { name: "Save deck" }));
    expect(JSON.stringify(saved(app).filter((d) => d.id === "mine"))).toBe(mineBefore);
    const copy = saved(app).find((d) => d.id !== "mine")!;
    expect(copy).toMatchObject({ name: "Product 2 (2)" });
    expect(copy.id).not.toBe("st-2");
    expect(new Map(copy.cards).get("OLD")).toBe(3);
    expect(starters[1]!.cards).toEqual([["L-2", 1], ["OLD", 4], ["RES", 2]]);

    await userEvent.click(screen.getByRole("button", { name: "Back to decks" }));
    expect(tiles("Extra")).toEqual([1, 2, 3, 4].map(code));
    await userEvent.click(screen.getByRole("button", { name: "New deck" }));
    expect(screen.getByRole("combobox", { name: "Format" })).toHaveValue("standard-2026-01-01");
  });

  it("closes the viewer without opening or saving a copy", async () => {
    const app = await openDecks();
    const tile = screen.getByRole("button", { name: "View Captain 9, ST-09" });
    await userEvent.click(tile);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(tile).toHaveFocus();
    expect(saved(app)).toEqual([]);
  });

  it("keeps Copy to your decks in the Play viewer", async () => {
    const app = renderApp({ client: new Starters() });
    await enterTestGame();
    await openPlayMode("solo");
    await userEvent.click(within(screen.getByRole("region", { name: "Pick a format" })).getByRole("button", { name: /^Standard/ }));
    await userEvent.click(await screen.findByRole("button", { name: "View cards of Product 9" }));
    expect(screen.queryByRole("button", { name: "Edit a copy" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Copy to your decks" }));
    await waitFor(() => expect(saved(app).map((d) => d.name)).toEqual(["Product 9"]));
  });
});
