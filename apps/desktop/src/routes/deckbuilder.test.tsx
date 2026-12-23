import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type CardInfo, type DeckRulesInfo, type PackSource } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { enterTestGame, renderApp } from "../test/helpers.tsx";

const card = (id: string, patch: Partial<CardInfo>): CardInfo => ({
  ...FAKE_PACK.cards[0]!, id, name: id, kind: "character", colors: ["red"], text: "", traits: [], stats: { cost: 1, power: 1000 }, rarity: null, ...patch,
});
const cards = [
  card("LEAD-R", { kind: "leader", stats: {}, name: "Red Captain" }),
  card("LEAD-B", { kind: "leader", stats: {}, colors: ["blue"], name: "Blue Captain" }),
  card("R-1", { name: "Red One" }), card("R-2", { name: "Red Two", stats: { cost: 3, power: 1000 } }),
  card("B-1", { name: "Blue One", colors: ["blue"] }),
];
const rules: DeckRulesInfo = {
  leader_kind: "leader", colors_match_leader: true, copies_by_name: false, banned: [], restricted: [], official_format: null,
  kinds: [{ kind: "leader", min: 1, max: 1, max_copies: 1 }], fixed_cards: [], unlimited: [], leader_counts: {}, sets: {},
};
class Leaders extends FakeClient {
  override async loadPack(source: PackSource) { return { ...(await super.loadPack(source)), cards, decks: [], deck_min: 5, deck_max: 5, max_copies: 2 }; }
  async hubRules() { return rules; }
}

async function openNewDeck() {
  renderApp({ client: new Leaders() });
  await enterTestGame();
  await userEvent.click(screen.getByRole("link", { name: "Decks" }));
  await userEvent.click(await screen.findByRole("button", { name: "New deck" }));
}

class Seasonal extends Leaders {
  override async loadPack(source: PackSource) {
    const pack = await super.loadPack(source);
    const common = { effective_on: "2021-04-01", version: "1" };
    return { ...pack, cards: [...cards, card("R-3", { name: "Red Three", preview: true }),
      card("R-4", { name: "Red Four" }), card("R-5", { name: "Red Five" })],
      formats: [
        { ...common, id: "standard-2021-04-01", name: "Spring", banned: ["R-1", "LEAD-B"],
          block_errors: { "R-2": "Red Two rotated out of Spring.", "R-3": "Red Three is not released yet." } },
        { ...common, id: "extra-2021-04-01", name: "Summer", banned: [], allow_preview: true },
      ] };
  }
  override async hubRules() { return { ...rules, base_banned: ["R-4"] }; }
}

async function openSeasonal() {
  renderApp({ client: new Seasonal() });
  await enterTestGame();
  await userEvent.click(screen.getByRole("link", { name: "Decks" }));
  await userEvent.click(await screen.findByRole("button", { name: "New deck" }));
  const pool = within(screen.getByRole("list", { name: "Card pool" }));
  const filter = screen.getByRole("checkbox", { name: "Only cards for this format" });
  const search = screen.getByRole("searchbox", { name: "Search cards" });
  return { pool, filter, search };
}

describe("deck builder", () => {
  it("limits the pool by default, includes search matches with reasons and never adds illegal cards", async () => {
    const { pool, filter, search } = await openSeasonal();
    expect(filter).toBeChecked();
    expect(pool.queryByText("Not in Spring")).toBeNull();
    expect(pool.getAllByRole("button")).toHaveLength(1);
    await userEvent.type(search, "Blue");
    const blue = await pool.findByRole("button", { name: /Blue Captain.*Not in Spring/ });
    await userEvent.click(blue);
    expect(screen.getByText("Blue Captain is banned in this format.")).toBeVisible();
    await userEvent.clear(search);
    await userEvent.click(pool.getByRole("button", { name: /^Choose Red Captain/ }));
    expect(pool.getAllByRole("button")).toHaveLength(1);
    await userEvent.type(search, "   ");
    expect(pool.getAllByRole("button")).toHaveLength(1);
    await userEvent.type(search, "Red");
    expect(await screen.findByText("5 cards · 4 outside this format")).toBeVisible();
    expect(pool.getAllByText("Not in Spring")).toHaveLength(4);
    const rotated = pool.getByRole("button", { name: /Red Two.*Not in Spring/ });
    expect(rotated).toHaveClass("deck-card-outside");
    expect(rotated).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(rotated);
    expect(screen.getByText("Red Two rotated out of Spring.")).toBeVisible();
    expect(screen.getByLabelText("0 of 4 cards")).toBeVisible();
    await userEvent.clear(search);
    expect(filter).toBeChecked();
    expect(pool.getAllByRole("button")).toHaveLength(1);
  });

  it("keeps the toggle off through format changes and distinguishes deck limits from format exclusions", async () => {
    const { pool, filter } = await openSeasonal();
    await userEvent.click(pool.getByRole("button", { name: /^Choose Red Captain/ }));
    await userEvent.click(filter);
    expect(screen.getByText("5 cards · 4 outside this format")).toBeVisible();
    await userEvent.click(pool.getByRole("button", { name: /Red Three/ }));
    expect(screen.getByText("Red Three is not released yet.")).toBeVisible();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Format" }), "extra-2021-04-01");
    expect(filter).not.toBeChecked();
    expect(screen.getByText("5 cards · 1 outside this format")).toBeVisible();
    expect(pool.getByText("Not in Summer")).toBeVisible();
    await userEvent.click(filter);
    expect(pool.queryByText("Not in Summer")).toBeNull();
    const allowed = pool.getByRole("button", { name: /^Add Red Three/ });
    await userEvent.click(allowed);
    await userEvent.click(allowed);
    expect(allowed).toHaveAttribute("aria-disabled", "true");
    expect(allowed).not.toHaveClass("deck-card-outside");
    expect(screen.getByLabelText("2 of 4 cards")).toBeVisible();
  });

  it("keeps the legality picker beside Back to decks and updates warnings without losing edits", async () => {
    class Formats extends Leaders {
      override async loadPack(source: PackSource) {
        const formats = ["standard", "extra"].map(name => ({
          id: name + "-2021-04-01", version: "1", effective_on: "2021-04-01", banned: name === "standard" ? ["R-1"] : [],
        }));
        return { ...(await super.loadPack(source)), formats };
      }
    }
    renderApp({ client: new Formats() });
    await enterTestGame();
    await userEvent.click(screen.getByRole("link", { name: "Decks" }));
    await userEvent.click(await screen.findByRole("button", { name: "New deck" }));
    const format = screen.getByRole("combobox", { name: "Format" });
    expect(format.closest(".deck-builder-bar")).toContainElement(screen.getByRole("button", { name: "Back to decks" }));
    await userEvent.selectOptions(format, "extra-2021-04-01");
    await userEvent.click(screen.getByRole("button", { name: /^Choose Red Captain/ }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red One/ }));
    await userEvent.selectOptions(format, "standard-2021-04-01");
    expect(screen.getByRole("button", { name: /^Remove Red One/ })).toBeVisible();
    expect(screen.getByText(/Red One.*banned|banned.*Red One/i)).toBeVisible();
  });

  it("previews a touch context menu without removing a copy, but removes on mouse right-click", async () => {
    await openNewDeck();
    await userEvent.click(screen.getByRole("button", { name: /^Choose Red Captain/ }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red One/ }));
    const row = screen.getByRole("button", { name: /^Remove Red One/ });
    fireEvent(row, Object.assign(new Event("pointerdown", { bubbles: true }), { pointerType: "touch" }));
    fireEvent.contextMenu(row);
    fireEvent.pointerUp(row);
    fireEvent.click(row);
    await userEvent.click(screen.getByRole("button", { name: "Close preview" }));
    expect(row).toBeInTheDocument();
    fireEvent.pointerDown(row, { button: 2 });
    fireEvent.contextMenu(row);
    expect(row).not.toBeInTheDocument();
  });

  it("starts on Choose a Leader, then filters the pool to the Leader's colours", async () => {
    await openNewDeck();
    expect(screen.getByRole("heading", { name: "Choose a Leader" })).toBeVisible();
    const pool = within(screen.getByRole("list", { name: "Card pool" }));
    expect(pool.getAllByRole("button")).toHaveLength(2);
    await userEvent.click(pool.getByRole("button", { name: "Choose Red Captain (LEAD-R)" }));
    expect(screen.getByRole("heading", { name: "Card pool" })).toBeVisible();
    expect(screen.getByText(/Leader is now Red Captain/)).toBeVisible();
    const after = within(screen.getByRole("list", { name: "Card pool" }));
    expect(after.queryByRole("button", { name: /Blue One/ })).toBeNull();
    expect(screen.getByLabelText("0 of 4 cards")).toHaveTextContent("0 / 4");
  });

  it("enforces the copy limit and deck size at click time and shows counts", async () => {
    await openNewDeck();
    await userEvent.click(screen.getByRole("button", { name: "Choose Red Captain (LEAD-R)" }));
    const add = () => screen.getByRole("button", { name: /^Add Red One \(R-1\)/ });
    await userEvent.click(add());
    await userEvent.click(add());
    expect(screen.getByLabelText("2 of 4 cards")).toBeVisible();
    await userEvent.click(add());
    expect(screen.getByText("Max 2 copies of Red One.")).toBeVisible();
    expect(add()).toHaveAttribute("aria-disabled", "true");
    expect(add()).toHaveTextContent("×2");
    await userEvent.click(screen.getByRole("button", { name: /^Add Red Two/ }));
    await userEvent.click(screen.getByRole("button", { name: "Increase Red Two" }));
    expect(screen.getByLabelText("4 of 4 cards")).toBeVisible();
    expect(screen.getByText("Complete")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: /^Add Red Two/ }));
    expect(screen.getByText("The deck is full.")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Decrease Red Two" }));
    expect(screen.getByLabelText("3 of 4 cards")).toBeVisible();
    await userEvent.pointer({ keys: "[MouseRight]", target: screen.getByRole("button", { name: /^Remove Red One/ }) });
    expect(screen.getByLabelText("2 of 4 cards")).toBeVisible();
  });

  it("lists deck rows sorted by cost and clears the deck but keeps the Leader", async () => {
    await openNewDeck();
    await userEvent.click(screen.getByRole("button", { name: "Choose Red Captain (LEAD-R)" }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red Two/ }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red One/ }));
    const rows = within(screen.getByRole("list", { name: "Deck cards" })).getAllByRole("button", { name: /^Remove / });
    expect(rows[0]).toHaveAccessibleName(/Red One/);
    await userEvent.click(screen.getByRole("button", { name: "Clear deck" }));
    await userEvent.click(screen.getByRole("button", { name: "Clear deck now" }));
    expect(screen.getByLabelText("0 of 4 cards")).toBeVisible();
        expect(within(screen.getByLabelText("Leader")).getByText("Red Captain", { selector: "b" })).toBeVisible();
  });

  it("removes cards outside the colours when the Leader changes and says so", async () => {
    await openNewDeck();
    await userEvent.click(screen.getByRole("button", { name: "Choose Red Captain (LEAD-R)" }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red One/ }));
    await userEvent.click(screen.getAllByRole("button", { name: "Change Leader" })[0]!);
    await userEvent.click(screen.getByRole("button", { name: "Choose Blue Captain (LEAD-B)" }));
    expect(screen.getByText(/Removed 1 card outside its colours: Red One/)).toBeVisible();
    expect(screen.getByLabelText("0 of 4 cards")).toBeVisible();
  });

  it("closes the large preview with Escape", async () => {
    await openNewDeck();
    await userEvent.click(screen.getByRole("button", { name: "Choose Red Captain (LEAD-R)" }));
    await userEvent.pointer({ keys: "[MouseRight]", target: screen.getByRole("button", { name: /^Add Red One/ }) });
    expect(screen.getByRole("dialog", { name: "Large card preview" })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Large card preview" })).toBeNull();
  });

  it("warns with the same counts as the header (no Leader in either)", async () => {
    await openNewDeck();
    await userEvent.click(screen.getByRole("button", { name: "Choose Red Captain (LEAD-R)" }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red One/ }));
    expect(screen.getByLabelText("1 of 4 cards")).toBeVisible();
    expect(screen.getByText("Requires 4 cards · 1 selected.")).toBeVisible();
  });

  it("flags an invalid deck name inline and blocks saving", async () => {
    await openNewDeck();
    const name = screen.getByLabelText(/^Deck name/);
    await userEvent.clear(name);
    expect(screen.getByText(/Give the deck a name\./)).toBeVisible();
    expect(screen.getByRole("button", { name: "Save deck" })).toBeDisabled();
    await userEvent.type(name, "Fine name");
    expect(screen.getByRole("button", { name: "Save deck" })).toBeEnabled();
    expect(screen.getByText(/9 \/ 80/)).toBeVisible();
  });

  it("closes the deck drawer with Escape and can leave from inside it", async () => {
    await openNewDeck();
    await userEvent.click(screen.getByRole("button", { name: /^Deck 0 \/ 4/ }));
    expect(document.querySelector(".deck-drawer-open")).not.toBeNull();
    await userEvent.keyboard("{Escape}");
    expect(document.querySelector(".deck-drawer-open")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: /^Deck 0 \/ 4/ }));
    await userEvent.click(screen.getByRole("button", { name: "Leave builder" }));
    expect(screen.getByRole("button", { name: "New deck" })).toBeVisible();
  });

  it("asks before leaving with unsaved changes", async () => {
    await openNewDeck();
    await userEvent.click(screen.getByRole("button", { name: "Choose Red Captain (LEAD-R)" }));
    await userEvent.click(screen.getByRole("button", { name: "Back to decks" }));
    const ask = screen.getByRole("alertdialog", { name: "Unsaved changes" });
    await userEvent.click(within(ask).getByRole("button", { name: "Keep editing" }));
    expect(screen.getByRole("heading", { name: "Card pool" })).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Save deck" }));
    await userEvent.click(screen.getByRole("button", { name: "Back to decks" }));
    expect(screen.getByRole("button", { name: "New deck" })).toBeVisible();
  });
});

describe("deck studio controls", () => {
  it("opens the card catalog from Decks and returns to the deck library", async () => {
    renderApp({ client: new Leaders() });
    await enterTestGame();
    await userEvent.click(screen.getByRole("link", { name: "Decks" }));
    expect(screen.queryByRole("link", { name: "Cards" })).toBeNull();
    expect(screen.queryByRole("combobox", { name: "Format" })).toBeNull();
    await userEvent.click(await screen.findByRole("button", { name: "Browse cards" }));
    expect((await screen.findAllByRole("heading", { name: "Browse cards" })).length).toBeGreaterThan(0);
    expect(screen.getByRole("searchbox", { name: "Search cards" })).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Back to decks" }));
    expect(screen.getByRole("button", { name: "New deck" })).toBeVisible();
  });

  it("gives a new deck an unused name", async () => {
    const ui = renderApp({ client: new Leaders() });
    await enterTestGame();
    await userEvent.click(screen.getByRole("link", { name: "Decks" }));
    await userEvent.click(await screen.findByRole("button", { name: "New deck" }));
    await userEvent.click(screen.getByRole("button", { name: "Save deck" }));
    await userEvent.click(screen.getByRole("button", { name: "Back to decks" }));
    await userEvent.click(screen.getByRole("button", { name: "New deck" }));
    expect(screen.getByLabelText(/^Deck name/)).toHaveValue("New deck (2)");
    expect(Object.values(ui.services.profile.getState().decks).flat()).toHaveLength(1);
  });

  it("searches templates and opens a copy after clearing an empty result", async () => {
    renderApp();
    await enterTestGame();
    await userEvent.click(screen.getByRole("link", { name: "Decks" }));
    await userEvent.type(await screen.findByRole("searchbox", { name: "Find decks" }), "unknown deck");
    expect(screen.queryByRole("button", { name: /^View / })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Clear search" }));
    await userEvent.click(screen.getAllByRole("button", { name: /^View / })[0]!);
    await userEvent.click(screen.getByRole("button", { name: "Edit a copy" }));
    expect(screen.getByRole("heading", { name: "Deck builder" })).toBeVisible();
  });

  it("changes card size, inspects a card, recovers from no results and checks the cost curve", async () => {
    await openNewDeck();
    const zoom = screen.getByRole("button", { name: "Large cards" });
    await userEvent.click(zoom);
    expect(zoom).toHaveAttribute("aria-pressed", "true");
    await userEvent.hover(screen.getByRole("button", { name: /^Choose Blue Captain/ }));
    await userEvent.click(screen.getByRole("button", { name: "Enlarge card" }));
    expect(screen.getByRole("dialog")).toHaveTextContent("Blue Captain");
    await userEvent.keyboard("{Escape}");
    await userEvent.type(screen.getByRole("searchbox"), "zzz");
    await userEvent.click(await screen.findByRole("button", { name: "Show all cards" }));
    await userEvent.click(screen.getByRole("button", { name: /^Choose Red Captain/ }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red Two/ }));
    await userEvent.click(screen.getByRole("button", { name: "Cost curve" }));
    expect(screen.getByLabelText("Cost 3, 1 cards")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Cards (1)" }));
    expect(screen.getByRole("button", { name: /^Remove Red Two/ })).toBeVisible();
  });
});

it("imports a pasted list, updates totals and exports the same cards", async () => {
  await openNewDeck();
  await userEvent.click(screen.getByRole("button", { name: "Import text" }));
  const text = "1xLEAD-R\n2xR-1";
  fireEvent.change(screen.getByLabelText("Paste deck list"), { target: { value: text } });
  await userEvent.click(screen.getByRole("button", { name: "Import deck" }));
  expect(screen.getByLabelText("2 of 4 cards")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Export text" }));
  expect(screen.getByLabelText("Deck list")).toHaveValue(text);
  await userEvent.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
});
