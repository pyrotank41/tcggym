import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK, FakeClient, type CardInfo, type DeckRulesInfo, type FormatInfo, type PackInfo, type PackSource } from "@tcggym/engine-client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { enterTestGame, openPlayMode, renderApp } from "../test/helpers.tsx";

// Invented cards and lists: the community text format with made-up numbers.
const card = (id: string, patch: Partial<CardInfo>): CardInfo => ({
  ...FAKE_PACK.cards[0]!, id, name: id, kind: "character", colors: ["red"], text: "", traits: [], stats: { cost: 1, power: 1000 }, rarity: null, ...patch,
});
const cards = [
  card("TS01-001", { kind: "leader", stats: {}, name: "Red Captain" }),
  card("TS01-002", { name: "Red One" }), card("TS01-003", { name: "Red Two" }), card("TS02-004", { name: "Old Red" }),
];
const rules: DeckRulesInfo = {
  leader_kind: "leader", colors_match_leader: true, copies_by_name: false, banned: [], restricted: [], official_format: null,
  kinds: [{ kind: "leader", min: 1, max: 1, max_copies: 1 }], fixed_cards: [], unlimited: [], leader_counts: {}, sets: {},
};
const formats: FormatInfo[] = [
  { id: "standard-2026-01-01", name: "Standard Regulation", version: "1", banned: [], effective_on: "2026-01-01",
    block_errors: { "TS02-004": "Old Red rotated out of Standard Regulation (block 1)." } },
  { id: "extra-2026-01-01", name: "Extra Regulation", version: "1", banned: [], effective_on: "2026-01-01" },
];
class Lists extends FakeClient {
  override async loadPack(source: PackSource): Promise<PackInfo> { return { ...(await super.loadPack(source)), cards, formats, decks: [], deck_min: 6, deck_max: 6, max_copies: 2 }; }
  async hubRules() { return rules; }
}

async function openDecks() {
  const app = renderApp({ client: new Lists() });
  await enterTestGame();
  await userEvent.click(screen.getByRole("link", { name: "Decks" }));
  await screen.findByRole("button", { name: "New deck" });
  return app;
}
const paste = (text: string) => fireEvent.change(screen.getByLabelText("Deck list"), { target: { value: text } });

afterEach(() => { vi.restoreAllMocks(); });

describe("Import deck on the Decks tab", () => {
  it("explains unknown cards and unreadable lines, and won't save until they're fixed", async () => {
    await openDecks();
    await userEvent.click(screen.getByRole("button", { name: "Import deck" }));
    const sheet = within(screen.getByRole("dialog", { name: "Import deck" }));
    paste("1xTS01-001\n2xTS09-999\nTS01-002 x2");
    expect(sheet.getByRole("alert")).toHaveTextContent("Line 2: TS09-999 isn't a card we know. Check the card number.");
    expect(sheet.getByRole("alert")).toHaveTextContent("Line 3 needs the count first, like 4xTS01-002.");
    expect(sheet.getByRole("button", { name: "Save deck" })).toBeDisabled();
  });

  it("previews a pasted list, says where it's allowed, takes the name from the list and saves it", async () => {
    const { services } = await openDecks();
    await userEvent.click(screen.getByRole("button", { name: "Import deck" }));
    const sheet = within(screen.getByRole("dialog", { name: "Import deck" }));
    paste("Sunset Red\r\n// pasted from a deck site\r\n1xTS01-001_p1\r\n2xTS01-002\r\n2 x TS01-003\r\n1xTS02-004\r\n");
    expect(sheet.getByText("Red Captain", { selector: "strong" })).toBeVisible();
    expect(sheet.getByText("5 / 5 cards")).toBeVisible();
    expect(sheet.getByTestId("import-legal")).toHaveTextContent("Allowed in Extra Regulation.");
    expect(sheet.getByTestId("import-legal")).toHaveTextContent("Not allowed in Standard Regulation: Old Red rotated out of Standard Regulation (block 1).");
    expect(sheet.getByTestId("import-legal")).toHaveTextContent("You can still save it.");
    expect(sheet.getByText(/Alternate art read as the regular card: TS01-001_p1 → TS01-001/)).toBeVisible();
    expect(within(sheet.getByRole("list", { name: "Cards read" })).getAllByRole("listitem")).toHaveLength(4);
    expect(sheet.getByRole("heading", { name: "Deck preview" })).toBeVisible();
    Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
      configurable: true, value(this: HTMLDialogElement) { this.open = true; },
    });
    try {
      await userEvent.click(sheet.getByRole("button", { name: "Inspect Red One ×2" }));
      const card = screen.getByRole("dialog", { name: "Red One" });
      expect(card).toHaveTextContent("TS01-002");
      fireEvent(card, new Event("close"));
    } finally {
      Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
    }
    expect(services.profile.getState().decks[FAKE_PACK.game] ?? []).toHaveLength(0);
    expect(sheet.getByLabelText("Deck name")).toHaveValue("Sunset Red");
    await userEvent.click(sheet.getByRole("button", { name: "Save deck" }));
    expect(screen.queryByRole("dialog", { name: "Import deck" })).toBeNull();
    expect(screen.getByRole("status")).toHaveTextContent("Saved Sunset Red to your decks.");
    expect(screen.getByRole("button", { name: /^(?!Show whole deck).*Sunset Red/ })).toHaveTextContent("Old Red rotated out of Standard Regulation");
    const saved = services.profile.getState().decks[FAKE_PACK.game]!;
    expect(saved.map((d) => [d.name, d.cards])).toEqual([["Sunset Red", [["TS01-001", 1], ["TS01-002", 2], ["TS01-003", 2], ["TS02-004", 1]]]]);
  });

  it("imports a deck over the copy limit, says so plainly, and names it after the Leader", async () => {
    await openDecks();
    await userEvent.click(screen.getByRole("button", { name: "Import deck" }));
    const sheet = within(screen.getByRole("dialog", { name: "Import deck" }));
    paste("1xTS01-001\n4xTS01-002\n1xTS01-003");
    expect(sheet.getByTestId("import-legal")).toHaveTextContent("Not allowed in Standard Regulation: Red One has a 2-copy limit.");
    expect(sheet.getByLabelText("Deck name")).toHaveValue("Red Captain");
    await userEvent.clear(sheet.getByLabelText("Deck name"));
    expect(sheet.getByRole("button", { name: "Save deck" })).toBeDisabled();
    await userEvent.type(sheet.getByLabelText("Deck name"), "Too many");
    await userEvent.click(sheet.getByRole("button", { name: "Save deck" }));
    expect(screen.getByRole("button", { name: /^(?!Show whole deck).*Too many/ })).toHaveTextContent("Red One has a 2-copy limit.");
  });

  it("Cancel, ✕ and Esc close it without saving", async () => {
    const { services } = await openDecks();
    for (const close of [() => userEvent.click(screen.getByRole("button", { name: "Cancel" })), () => userEvent.click(screen.getByRole("button", { name: "Close" })), () => userEvent.keyboard("{Escape}")]) {
      await userEvent.click(screen.getByRole("button", { name: "Import deck" }));
      paste("1xTS01-001\n2xTS01-002");
      await close();
      expect(screen.queryByRole("dialog", { name: "Import deck" })).toBeNull();
    }
    expect(services.profile.getState().decks[FAKE_PACK.game] ?? []).toEqual([]);
  });
});

describe("Copy deck in the deck editor", () => {
  it("copies the list in the OPTCG Sim format with the Leader first", async () => {
    const write = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
    await openDecks();
    await userEvent.click(screen.getByRole("button", { name: "New deck" }));
    await userEvent.click(screen.getByRole("button", { name: /^Choose Red Captain/ }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red Two/ }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red One/ }));
    await userEvent.click(screen.getByRole("button", { name: /^Add Red One/ }));
    await userEvent.click(screen.getByRole("button", { name: "Copy deck" }));
    expect(write).toHaveBeenCalledWith("1xTS01-001\n1xTS01-003\n2xTS01-002");
    expect(await screen.findByText("Deck copied. Paste it into OPTCG Sim or a deck site.")).toBeVisible();
  });
});

describe("Import on the play flow's deck step", () => {
  it("saves the pasted deck, lists it and pre-selects it", async () => {
    renderApp({ client: new Lists() });
    await enterTestGame();
    await openPlayMode("builtin");
    await userEvent.click(within(screen.getByRole("region", { name: "Pick a format" })).getByRole("button", { name: /^Extra/ }));
    await userEvent.click(await screen.findByRole("button", { name: "Import a deck" }));
    paste("1xTS01-001\n2xTS01-002\n2xTS01-003\n1xTS02-004\nRiver Red");
    await userEvent.click(within(screen.getByRole("dialog", { name: "Import deck" })).getByRole("button", { name: "Save deck" }));
    expect(screen.getByRole("status")).toHaveTextContent("Saved River Red. It's in the list above.");
    const row = within(screen.getByRole("list", { name: "Your deck" })).getByRole("button", { name: /^River Red/ });
    await waitFor(() => expect(row).toHaveAttribute("aria-pressed", "true"));
    await userEvent.click(row);
    await screen.findByRole("region", { name: "Pick an opponent" });
  });
});

describe("Ready-made decks from the game's data", () => {
  const starter = { id: "ts-01", name: "Sample Crew [TS-01]", size: 6, cards: [["TS01-001", 1], ["TS01-002", 2], ["TS01-003", 2], ["TS02-004", 1]] as [string, number][] };
  class WithStarter extends Lists {
    override async loadPack(source: PackSource): Promise<PackInfo> { return { ...(await super.loadPack(source)), decks: [starter] }; }
  }

  it("shows the product code and where it's allowed, and copies into your decks to edit", async () => {
    renderApp({ client: new WithStarter() });
    await enterTestGame();
    await userEvent.click(screen.getByRole("link", { name: "Decks" }));
    const template = await screen.findByRole("button", { name: "Build from Sample Crew [TS-01]" });
    expect(template).toHaveTextContent("Sample Crew");
    expect(template).toHaveTextContent("TS-01 · TS01-001");
    expect(template).toHaveTextContent("Old Red rotated out of Standard Regulation");
    expect(screen.queryByText("[TS-01]")).toBeNull();
    await userEvent.click(template);
    expect(screen.getByRole("heading", { name: "Card pool" })).toBeVisible();
    expect(screen.getByLabelText("Deck name")).toHaveValue("Sample Crew");
  });

  it("is greyed where it isn't allowed and can be copied from the deck viewer", async () => {
    const { services } = renderApp({ client: new WithStarter() });
    await enterTestGame();
    await openPlayMode("solo");
    await userEvent.click(within(screen.getByRole("region", { name: "Pick a format" })).getByRole("button", { name: /^Standard/ }));
    const list = await screen.findByRole("list", { name: "Your deck" });
    await userEvent.click(await screen.findByRole("button", { name: /^Show decks not allowed in Standard/ }));
    const row = within(list).getByRole("button", { name: /^Sample Crew/ });
    await waitFor(() => expect(row).toHaveAttribute("aria-disabled", "true"));
    expect(row).toHaveTextContent("Ready-made · TS-01");
    expect(row).toHaveTextContent("Not allowed in Standard");
    await userEvent.click(within(list).getByRole("button", { name: "View cards of Sample Crew" }));
    await userEvent.click(screen.getByRole("button", { name: "Copy to your decks" }));
    expect(services.profile.getState().decks[FAKE_PACK.game]!.map((d) => d.name)).toEqual(["Sample Crew"]);
  });
});

it("suggests a free name on import and blocks a typed duplicate", async () => {
  const { services } = await openDecks();
  const game = services.library.getState().pack!.game;
  services.profile.getState().putDeck(game, { id: "my-list", name: "Sunset Red", cards: [] });
  await userEvent.click(screen.getByRole("button", { name: "Import deck" }));
  paste("Sunset Red\n1xTS01-001\n2xTS01-002\n2xTS01-003\n1xTS02-004");
  const sheet = within(screen.getByRole("dialog", { name: "Import deck" }));
  const name = sheet.getByLabelText("Deck name");
  expect(name).toHaveValue("Sunset Red (2)");
  fireEvent.change(name, { target: { value: "  sunset   red " } });
  expect(sheet.getByRole("button", { name: "Save deck" })).toBeDisabled();
  expect(sheet.getByText(/already have a deck/)).toBeVisible();
  expect(services.profile.getState().decks[game]).toHaveLength(1);
});
