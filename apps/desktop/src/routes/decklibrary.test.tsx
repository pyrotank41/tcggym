import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type CardInfo, type DeckRulesInfo, type FormatInfo, type PackInfo, type PackSource } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { enterTestGame, openPlayMode, renderApp } from "../test/helpers.tsx";
import { includedDecks } from "../lib/includedDecks.ts";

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
  await screen.findByRole("list", { name: "Decks" });
  return app;
}
const labels = () => within(screen.getByRole("list", { name: "Decks" })).getAllByRole("button").map((b) => b.getAttribute("aria-label")!);
const codes = () => labels().map((label) => /[A-Z]{2}-\d+/.exec(label)?.[0]);
const format = (name: string) => within(screen.getByRole("group", { name: "Format" })).getByRole("button", { name });
const saved = (app: Awaited<ReturnType<typeof openDecks>>) => app.services.profile.getState().decks[pack.game] ?? [];

describe("includedDecks", () => {
  const order = (p: PackInfo, id?: string) => includedDecks(p, rules, id).map((d) => d.id);
  const st = (...n: number[]) => n.map((x) => `st-${x}`);
  it("puts allowed decks first: recent one-colour Leaders, or the originals in Extra", () => {
    expect(order(pack, "standard-2026-01-01")).toEqual([...st(11, 10, 9, 8, 7, 6), "club", ...st(12, 13, 5, 4, 3, 2, 1)]);
    expect(order(pack, "extra-2026-01-01")).toEqual(["club", ...st(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13)]);
  });
  it("follows a change of rules and never drops a deck", () => {
    const next = { ...pack, formats: [{ ...formats[0]!, block_errors: {}, banned: ["NEW"] }] };
    expect(order(next, formats[0]!.id).slice(0, 6)).toEqual(st(13, 5, 4, 3, 2, 1));
    expect(order(next, formats[0]!.id)).toHaveLength(14);
  });
  it("keeps the game's own order without formats or codes", () => {
    expect(order({ ...pack, formats: [] })).toEqual(pack.decks.map((d) => d.id));
    expect(order(FAKE_PACK, "standard-2026-01-01")).toEqual(FAKE_PACK.decks.map((d) => d.id));
  });
});

describe("The deck library", () => {
  const mine = (id: string, cards: [string, number][]) => ({ id, name: `My ${id}`, cards });
  const legal = (id: string) => mine(id, [["L-1", 1], ["NEW", 4], ["RES", 2]]);

  it("shows a new player a full page with one search and one format switch", async () => {
    await openDecks();
    expect(screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent)).toEqual(["Decks"]);
    expect(screen.getAllByRole("searchbox")).toHaveLength(1);
    expect(screen.getByRole("button", { name: "New deck" })).toBeVisible();
    expect(screen.getByRole("button", { name: "Import deck" })).toBeVisible();
    expect(labels()).toHaveLength(8);
    expect(labels()[0]).toBe("View Product 11, ST-11 · Captain 11");
    await userEvent.click(screen.getByRole("button", { name: "Show 6 more decks" }));
    expect(labels()).toHaveLength(14);
    expect(labels().at(-1)).toBe("View Product 1, ST-01 · Captain 1, Not allowed · OLD rotated out.");
    await userEvent.click(format("Extra"));
    expect(format("Extra")).toHaveAttribute("aria-pressed", "true");
    expect(codes()).toEqual(["CL-01", ...numbers.map(code)]);
    await userEvent.click(screen.getByRole("button", { name: "Show fewer" }));
    expect(labels()).toHaveLength(8);
  });

  it("lists every own deck first, marking the ones that can't be played", async () => {
    const app = await openDecks();
    const own = [legal("one"), mine("draft", [["L-1", 1], ["RES", 2]]), mine("old", [["L-2", 1], ["OLD", 4], ["RES", 2]]), legal("two"), legal("three")];
    act(() => { for (const deck of own) app.services.profile.getState().putDeck(pack.game, deck); });
    expect(labels().slice(0, 5)).toEqual(["View My one, Captain 1", "View My draft, Captain 1, Unfinished · 0 / 4 cards",
      "View My old, Captain 2, Not allowed · OLD rotated out.", "View My two, Captain 1", "View My three, Captain 1"]);
    // Three more to fill the second row, then one row.
    expect(codes().slice(5)).toEqual([11, 10, 9, 8, 7, 6].map(code).concat("CL-01"));
    await userEvent.click(format("Extra"));
    expect(labels()[2]).toBe("View My old, Captain 2");
  });

  it("searches own and included decks together, allowed or not", async () => {
    const app = await openDecks();
    act(() => app.services.profile.getState().putDeck(pack.game, mine("old", [["L-2", 1], ["OLD", 4], ["RES", 2]])));
    const search = screen.getByRole("searchbox", { name: "Find decks" });
    await userEvent.type(search, "l-2");
    expect(labels()).toEqual(["View My old, Captain 2, Not allowed · OLD rotated out.", "View Product 2, ST-02 · Captain 2, Not allowed · OLD rotated out."]);
    expect(screen.queryByRole("button", { name: /more decks$/ })).toBeNull();
    await userEvent.clear(search);
    await userEvent.type(search, "nothing like it");
    expect(screen.getByText("No decks match your search.")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Clear search" }));
    expect(labels()).toHaveLength(8);
  });

  it("edits a uniquely named copy, saving only on Save deck and leaving existing decks untouched", async () => {
    const app = await openDecks();
    const mine = { id: "mine", name: "Product 2", cards: [["L-2", 1]] as [string, number][] };
    app.services.profile.getState().putDeck(pack.game, mine);
    const mineBefore = JSON.stringify(saved(app));
    await userEvent.click(format("Extra"));
    await userEvent.click(screen.getByRole("button", { name: /^View Product 2, ST-02/ }));
    const viewer = within(screen.getByRole("dialog", { name: "Product 2" }));
    expect(viewer.getByText("4 cards")).toBeVisible();
    expect(viewer.getByTestId("deck-legal")).toHaveTextContent("Allowed in Extra");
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
    expect(labels().slice(0, 2)).toEqual(["View Product 2, Captain 2, Unfinished · 0 / 4 cards", "View Product 2 (2), Captain 2, Unfinished · 3 / 4 cards"]);
  });

  it("closes the viewer without opening or saving a copy", async () => {
    const app = await openDecks();
    const tile = screen.getByRole("button", { name: /^View Product 9, ST-09/ });
    await userEvent.click(tile);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(tile).toHaveFocus();
    expect(saved(app)).toEqual([]);
  });

  it("edits a copy from the same view in Play, in the format picked there", async () => {
    const app = renderApp({ client: new Starters() });
    await enterTestGame();
    await openPlayMode("solo");
    await userEvent.click(within(screen.getByRole("region", { name: "Pick a format" })).getByRole("button", { name: /^Standard/ }));
    await userEvent.click(await screen.findByRole("button", { name: "View cards of Product 9" }));
    expect(screen.getByRole("button", { name: "Use this deck" })).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Edit a copy" }));
    expect(await screen.findByLabelText("Deck name")).toHaveValue("Product 9");
    expect(saved(app)).toEqual([]);
    // Leaving the builder shows the library, not the same deck again.
    await userEvent.click(screen.getByRole("button", { name: "Back to decks" }));
    expect(await screen.findByRole("list", { name: "Decks" })).toBeVisible();
  });
});
