import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FakeClient, FAKE_PACK, type Choice, type PackInfo, type View } from "@tcggym/engine-client";
import { describe, expect, it, vi } from "vitest";
import { CardBack, CardFace } from "./CardFace.tsx";
import { PromptPanel } from "./PromptPanel.tsx";
import { Table } from "./Table.tsx";
import { MovesList, choiceForKey } from "./MovesList.tsx";
import { renderWith } from "../test/helpers.tsx";
import { sortChoices } from "../lib/choices.ts";

const pack: PackInfo = FAKE_PACK;

async function firstView(seed = "7") {
  const c = new FakeClient();
  const s = await c.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, seed });
  return { c, s, view: s.observation.view };
}

describe("card faces", () => {
  it("draw name, cost, power and text from card data only", () => {
    renderWith(<CardFace info={pack.cards[1]} pack={pack} size="lg" />);
    expect(screen.getByText("Stone Warden")).toBeInTheDocument();
    expect(screen.getByTitle("Cost")).toHaveTextContent("2");
    expect(screen.getByTitle("Power")).toHaveTextContent("3");
    expect(screen.getByText("Heavy and slow.")).toBeInTheDocument();
  });
  it("show temporary power changes and the tired state", () => {
    renderWith(<CardFace info={pack.cards[1]} pack={pack} view={{ handle: 1, id: "F-002", rested: true, mods: [{ stat: "power", amount: 3 }] }} />);
    expect(screen.getByTitle("Power 6 (base 3)")).toBeInTheDocument();
    expect(screen.getByText("rested")).toBeInTheDocument();
  });
  it("give each card its own emblem, deterministically", () => {
    const { container, unmount } = renderWith(<CardFace info={pack.cards[0]} pack={pack} />);
    const a = container.querySelector("svg")!.outerHTML;
    unmount();
    const again = renderWith(<CardFace info={pack.cards[0]} pack={pack} />);
    expect(again.container.querySelector("svg")!.outerHTML).toBe(a);
    again.unmount();
    const other = renderWith(<CardFace info={pack.cards[1]} pack={pack} />);
    expect(other.container.querySelector("svg")!.outerHTML).not.toBe(a);
  });
  it("a card back says nothing about the card", () => {
    const { container } = renderWith(<CardBack />);
    expect(container.textContent).toBe("");
    expect(screen.getByRole("img", { name: "Face-down card" })).toBeInTheDocument();
  });
  it("use art from the player's folder only when the pack asks for it", async () => {
    const client = new FakeClient();
    const spy = vi.spyOn(client, "cardArt").mockResolvedValue("data:image/png;base64,AAAA");
    const { createServices } = await import("../app/context.tsx");
    const { testPlatform } = await import("../test/helpers.tsx");
    const services = createServices(client, testPlatform(), { programDelayMs: 0 });
    services.settings.getState().set({ artFolder: "/my/art" });
    // A pack that keeps our own faces never asks for art, even with a folder set.
    const own = renderWith(<CardFace info={pack.cards[0]} pack={pack} />, services);
    await Promise.resolve();
    expect(spy).not.toHaveBeenCalled();
    expect(own.container.querySelector("img")).toBeNull();
    own.unmount();
    // A pack with a local art folder uses the engine's answer for that card.
    const local = renderWith(<CardFace info={pack.cards[0]} pack={{ ...pack, art: "local-folder" }} />, services);
    await vi.waitFor(() => expect(local.container.querySelector("img")).toHaveAttribute("src", "data:image/png;base64,AAAA"));
    expect(spy).toHaveBeenCalledWith("fake-pack", "/my/art", "F-001");
  });
});

describe("the table renders from the observation only", () => {
  it("shows opponent cards as backs and counts, never their identities", async () => {
    const { c, s, view } = await firstView();
    const { container } = renderWith(<Table view={view} pack={pack} />);
    const secret = c.secrets(s.game_id);
    const known = new Set(view.players.flatMap((p) => p.zones.flatMap((z) => (z.cards ?? []).map((x) => x.id))));
    const html = container.innerHTML;
    for (const id of [...secret.hand, ...secret.deck]) {
      if (known.has(id)) continue;
      const name = pack.cards.find((x) => x.id === id)!.name;
      expect(html).not.toContain(name);
      expect(html).not.toContain(id);
    }
    expect(screen.getByRole("group", { name: /Opponent hand: 5 cards, face down/ })).toBeInTheDocument();
    expect(screen.getAllByRole("img", { name: "Face-down card in hand" })).toHaveLength(5);
  });

  it("only cards the legal choices allow are buttons", async () => {
    const { view } = await firstView();
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const hand = screen.getByRole("region", { name: "Your hand" });
    const mana = view.players[0]!.counters.find((c) => c.name === "mana")!.value;
    const cards = view.players[0]!.zones.find((z) => z.name === "hand")!.cards!;
    for (const card of cards) {
      const info = pack.cards.find((x) => x.id === card.id)!;
      const legal = view.legal_choices.some((c) => c.type === "play" && c.card === card.handle);
      const label = new RegExp(`^${info.name}, cost`);
      const buttons = within(hand).queryAllByRole("button", { name: label });
      expect(buttons.length > 0, `${info.name} playable=${legal} mana=${mana}`).toBe(legal);
    }
  });

  it("plays a card with a click and with drag and drop, sending exactly the legal choice", async () => {
    const { view } = await firstView();
    const play = view.legal_choices.find((c) => c.type === "play") as Extract<Choice, { type: "play" }>;
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const handCard = view.players[0]!.zones.find((z) => z.name === "hand")!.cards!.find((c) => c.handle === play.card)!;
    const name = pack.cards.find((x) => x.id === handCard.id)!.name;
    const btn = within(screen.getByRole("region", { name: "Your hand" })).getAllByRole("button", { name: new RegExp(`^${name}, cost`) })[0]!;
    await userEvent.click(btn);
    expect(onChoose).toHaveBeenCalledWith(play);
    onChoose.mockClear();
    const { fireEvent } = await import("@testing-library/react");
    const data = { setData: vi.fn(), effectAllowed: "" };
    fireEvent.dragStart(btn, { dataTransfer: data });
    fireEvent.drop(screen.getByRole("region", { name: "Your side" }), { dataTransfer: data });
    expect(onChoose).toHaveBeenCalledWith(play);
  });

  it("is read-only without a handler", async () => {
    const { view } = await firstView();
    renderWith(<Table view={view} pack={pack} />);
    expect(within(screen.getByRole("region", { name: "Your hand" })).queryAllByRole("button")).toHaveLength(0);
  });

  it("attacks by selecting a creature and then a target, or by dropping it on the target", async () => {
    const { c, s } = await firstView();
    // Play creatures until one can attack: run the fake forward by plain choices.
    let snap = s;
    for (let i = 0; i < 60 && !snap.observation.view.legal_choices.some((x) => x.type === "attack"); i++) {
      const l = snap.observation.view.legal_choices;
      if (snap.status === "waiting-for-opponent") snap = await c.programMove(snap.game_id);
      else snap = await c.choose(snap.game_id, l.find((x) => x.type === "play") ?? l.find((x) => x.type === "end-phase") ?? l[0]!);
    }
    const view = snap.observation.view;
    const atk = view.legal_choices.find((x) => x.type === "attack" && x.target.kind === "player") as Extract<Choice, { type: "attack" }>;
    expect(atk).toBeTruthy();
    const onChoose = vi.fn();
    renderWith(<Table view={view} pack={pack} onChoose={onChoose} />);
    const own = view.players[0]!.zones.find((z) => z.name === "field")!.cards!.find((x) => x.handle === atk.attacker)!;
    const name = pack.cards.find((x) => x.id === own.id)!.name;
    const field = screen.getByRole("group", { name: "Your field" });
    await userEvent.click(within(field).getAllByRole("button", { name: new RegExp(`^${name}, cost.*Attack with`) })[0]!);
    expect(onChoose).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Attack the opponent" }));
    expect(onChoose).toHaveBeenCalledWith(atk);
    // The same attack by dragging the creature onto the opponent's side.
    onChoose.mockClear();
    const { fireEvent } = await import("@testing-library/react");
    const data = { setData: vi.fn(), effectAllowed: "" };
    const again = within(field).getAllByRole("button", { name: new RegExp(`^${name}, cost.*Attack with|Cancel attack`) })[0]!;
    fireEvent.dragStart(again, { dataTransfer: data });
    fireEvent.drop(screen.getByRole("region", { name: "Opponent's side" }), { dataTransfer: data });
    expect(onChoose).toHaveBeenCalledWith(atk);
  });
});

describe("the open question", () => {
  const baseView = async (): Promise<View> => (await firstView()).view;

  it("lists Pass first and sends the engine's own choices", async () => {
    const v = await baseView();
    const view: View = {
      ...v,
      prompt: { purpose: "respond", options: [{ kind: "card", card: 5, seat: 0, zone: "hand", id: "F-004" }, { kind: "pass" }] },
      legal_choices: [{ type: "select", card: 5 }, { type: "pass" }],
    };
    const onChoose = vi.fn();
    renderWith(<PromptPanel view={view} pack={pack} pending={[]} onChoose={onChoose} />);
    const buttons = within(screen.getByRole("region", { name: "Question" })).getAllByRole("button");
    expect(buttons[0]).toHaveTextContent("Pass");
    expect(buttons[1]).toHaveAccessibleName("Play Mirror Veil");
    await userEvent.click(buttons[1]!);
    expect(onChoose).toHaveBeenCalledWith({ type: "select", card: 5 });
    await userEvent.click(buttons[0]!);
    expect(onChoose).toHaveBeenLastCalledWith({ type: "pass" });
  });

  it("disables answers that are not in the legal list and says what is attacking", async () => {
    const v = await baseView();
    const mine = v.players[0]!.zones.find((z) => z.name === "hand")!.cards![0]!;
    const view: View = { ...v, prompt: { purpose: "pay-cost", options: [{ kind: "yes" }, { kind: "no" }] }, legal_choices: [{ type: "answer", yes: false }] };
    renderWith(<PromptPanel view={view} pack={pack} pending={[{ kind: "battle", player: 1, source: mine.handle, target: { kind: "player", seat: 0 }, action: 1 }]} onChoose={() => undefined} />);
    expect(screen.getByRole("button", { name: "Yes" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "No" })).toBeEnabled();
    expect(screen.getByText(/is attacking you\./)).toBeInTheDocument();
  });

  it("shows nothing when there is no question", async () => {
    const v = await baseView();
    const { container } = renderWith(<PromptPanel view={v} pack={pack} pending={[]} />);
    expect(container).toBeEmptyDOMElement();
  });
});

describe("keyboard route to the legal choices", () => {
  it("numbers the options with Pass first and the end of the phase last", async () => {
    const { view } = await firstView();
    const sorted = sortChoices([{ type: "end-phase" }, { type: "play", action: 0, card: 1 }, { type: "pass" }, { type: "answer", yes: false }, { type: "answer", yes: true }]);
    expect(sorted.map((c) => c.type)).toEqual(["pass", "answer", "answer", "play", "end-phase"]);
    expect(sorted[1]).toEqual({ type: "answer", yes: true });
    expect(choiceForKey(view, "0")).toBeNull();
    expect(choiceForKey(view, "x")).toBeNull();
    expect(choiceForKey(view, "1")).toEqual(sortChoices(view.legal_choices)[0]);
    const onChoose = vi.fn();
    renderWith(<MovesList view={view} pack={pack} onChoose={onChoose} />);
    const items = within(screen.getByRole("region", { name: "Your options" })).getAllByRole("button");
    expect(items.at(-1)).toHaveTextContent(/End the main phase/);
    await userEvent.click(items.at(-1)!);
    expect(onChoose).toHaveBeenCalledWith({ type: "end-phase" });
  });
});

describe("number keys beyond 9", () => {
  it("have no key: only the first nine entries answer to 1-9, and the list says so", async () => {
    const { view } = await firstView();
    const many: View = { ...view, legal_choices: Array.from({ length: 12 }, () => ({ type: "end-phase" }) as Choice) };
    expect(choiceForKey(many, "9")).not.toBeNull();
    expect(choiceForKey(many, "0")).toBeNull();
    expect(choiceForKey(many, "10")).toBeNull();
    renderWith(<MovesList view={many} pack={pack} onChoose={() => undefined} />);
    expect(screen.getByText(/Only the first 9 options have a number key/)).toBeInTheDocument();
  });
});
