import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { Choice, View } from "@tcggym/engine-client";
import { GinTable } from "./GinTable.tsx";
import {
  cards, cv, discardView, drawView, handleOf, hand3Scored, knockDiscardView, knockerWaitingView, layOffView, layingOff, matchOverView, upcardView,
  waitingView, ginPack,
} from "./fixtures.ts";
import { isGinPack } from "./ginView.ts";
import { useGinSummary } from "./summaryStore.ts";

let scopeN = 0;
function setup(view: View, opts: { act?: boolean; names?: string[]; busy?: boolean; matchEnd?: React.ReactNode; keepSummary?: boolean } = {}) {
  const sent: Choice[] = [];
  const scope = `t${++scopeN}`;
  // Most tests look at the table itself: the summary of the previous hand is closed first.
  if (!opts.keepSummary && view.round) useGinSummary.getState().dismiss(`${scope}:${view.viewer}`, view.round.hand);
  const utils = render(<GinTable view={view} names={opts.names} busy={opts.busy} scope={scope} matchEnd={opts.matchEnd}
    onChoose={opts.act === false ? undefined : (c) => sent.push(c)} />);
  return { ...utils, sent, user: userEvent.setup() };
}
const opponent = () => screen.getByRole("region", { name: /Player 2's hand|Player 1's hand/ });
const hand = () => screen.getByRole("region", { name: "Your hand" });
const faces = (root: ParentNode) => [...root.querySelectorAll("[data-card]")].map((e) => e.getAttribute("data-card"));

it("is chosen by the pack's rules family", () => {
  expect(isGinPack(ginPack)).toBe(true);
  expect(isGinPack({ ...ginPack, family: undefined })).toBe(false);
  expect(isGinPack(null)).toBe(false);
});

describe("draw step", () => {
  it("draws from the stock or takes the top discard, and nothing else is clickable", async () => {
    const { sent, user } = setup(drawView);
    expect(screen.getByRole("status")).toHaveTextContent("Draw from the stock, or take the 8♥.");
    await user.click(screen.getByRole("button", { name: "Draw from the stock (29 cards)" }));
    await user.click(screen.getByRole("button", { name: "Take, 8 of hearts" }));
    expect(sent).toEqual([{ type: "mode", index: 0 }, { type: "mode", index: 1 }]);
    expect(within(hand()).queryAllByRole("button")).toHaveLength(0);
    expect(screen.queryByRole("button", { name: /knock/i })).toBeNull();
  });

  it("groups the hand by melds and shows the deadwood count", () => {
    setup(drawView);
    const groups = hand().querySelectorAll(".gin-group");
    expect([...groups].map((g) => g.getAttribute("data-kind"))).toEqual(["run", "set", "deadwood"]);
    expect(faces(groups[0]!)).toEqual(["5H", "6H", "7H"]);
    expect(faces(groups[2]!)).toEqual(["AC", "2S", "3D", "KD"]);
    expect(groups[2]).toHaveTextContent("Deadwood 16");
    expect(within(hand()).getAllByRole("img")).toHaveLength(10);
  });

  it("offers only the stock after both players declined the upcard", () => {
    setup({ ...drawView, legal_choices: [{ type: "mode", index: 0 }] });
    expect(screen.getByRole("status")).toHaveTextContent("Draw from the stock.");
    expect(screen.queryByRole("button", { name: /Take/ })).toBeNull();
    expect(screen.getByRole("img", { name: "8 of hearts" })).toBeInTheDocument();
  });

  it("shows the opponent's hand as backs only, with its count", () => {
    setup(drawView);
    expect(faces(opponent())).toEqual([]);
    expect(within(opponent()).getByRole("img", { name: "10 face-down cards" })).toBeInTheDocument();
    expect(opponent().querySelectorAll("[data-card-back]")).toHaveLength(10);
  });

  it("does nothing while waiting, in a replay or while busy", async () => {
    setup(waitingView);
    expect(screen.getByRole("status")).toHaveTextContent("Player 2 is drawing.");
    expect(screen.queryAllByRole("button").filter((b) => !b.classList.contains("gin-link"))).toHaveLength(0);
    document.body.innerHTML = "";
    setup(drawView, { act: false });
    expect(screen.queryAllByRole("button").filter((b) => !b.classList.contains("gin-link"))).toHaveLength(0);
    document.body.innerHTML = "";
    const busy = setup(drawView, { busy: true });
    expect(screen.queryByRole("button", { name: /Draw from the stock/ })).toBeNull();
    await busy.user.click(screen.getByRole("img", { name: "Stock, 29 cards" }));
    expect(busy.sent).toEqual([]);
  });
});

describe("discard step", () => {
  it("discards a hand card; the card just taken is marked and cannot be picked", async () => {
    const { sent, user } = setup(discardView);
    const buttons = within(hand()).getAllByRole("button").filter((b) => b.getAttribute("aria-disabled") !== "true");
    expect(buttons).toHaveLength(10);
    expect(screen.getByRole("button", { name: /8 of hearts, just taken/ })).toHaveTextContent("Just taken");
    await user.click(screen.getByRole("button", { name: /^Discard King of diamonds/ }));
    expect(sent).toEqual([{ type: "select", card: handleOf("KD") }]);
  });

  it("says why the card just taken cannot be discarded", async () => {
    const { sent, user } = setup(discardView);
    await user.click(screen.getByRole("button", { name: /8 of hearts, just taken/ }));
    expect(screen.getByRole("status")).toHaveTextContent("You can't discard the card you just took.");
    expect(sent).toEqual([]);
  });

  it("shows the deadwood before the discard and the best it can be after, matching the Knock button", () => {
    setup(discardView);
    const seat = document.querySelector(".gin-seat-me")!;
    expect(seat).toHaveTextContent("Deadwood 16 before discard");
    expect(seat).toHaveTextContent("best 6 after");
    expect(screen.getByRole("button", { name: /Knock/ })).toHaveTextContent("6 deadwood");
  });

  it("every clickable hand card is a legal choice", () => {
    setup(discardView);
    const legal = new Set(discardView.legal_choices.flatMap((c) => (c.type === "select" ? [c.card] : [])));
    const ids = within(hand()).getAllByRole("button").filter((b) => b.getAttribute("aria-disabled") !== "true").map((b) => b.querySelector("[data-card]")!.getAttribute("data-card")!);
    expect(ids.map((id) => handleOf(id)).every((h) => legal.has(h))).toBe(true);
  });

  it("offers a knock, labelled with the deadwood it would leave", async () => {
    const { sent, user } = setup(discardView);
    const knock = screen.getByRole("button", { name: /Knock/ });
    expect(knock).toHaveTextContent("6 deadwood");
    await user.click(knock);
    expect(sent).toEqual([{ type: "answer", yes: true }]);
  });

  it("calls the knock Gin when a discard leaves no deadwood", () => {
    const ids = "2S 3S 4S 5H 6H 7H 8H 9S 9D 9C KD";
    const view: View = {
      ...discardView,
      players: [{ ...discardView.players[0]!, zones: [{ name: "hand", count: 11, cards: cards(ids) }] }, discardView.players[1]!],
      legal_choices: [...cards(ids).map((c): Choice => ({ type: "select", card: c.handle })), { type: "answer", yes: true }],
      melds: { melds: [{ kind: "run", cards: cards("2S 3S 4S") }, { kind: "run", cards: cards("5H 6H 7H 8H") }, { kind: "set", cards: cards("9S 9D 9C") }],
        deadwood: cards("KD"), deadwood_points: 10 },
    };
    setup(view);
    expect(screen.getByRole("button", { name: "Gin" })).toBeInTheDocument();
  });
});

describe("knock discard step", () => {
  it("highlights only the legal knock discards and can cancel", async () => {
    const { sent, user } = setup(knockDiscardView);
    const buttons = within(hand()).getAllByRole("button");
    expect(buttons).toHaveLength(1);
    expect(buttons[0]).toHaveAccessibleName("Knock with King of diamonds, deadwood after: 6");
    expect(hand().querySelectorAll('[data-state="dim"]')).toHaveLength(10);
    await user.click(buttons[0]!);
    await user.click(screen.getByRole("button", { name: "Cancel knock" }));
    expect(sent).toEqual([{ type: "select", card: handleOf("KD") }, { type: "answer", yes: false }]);
  });
});

describe("lay-off step", () => {
  it("shows the knocker's melds and lays off the cards that fit, then Done", async () => {
    const { sent, user } = setup(layOffView);
    const reveal = screen.getByRole("region", { name: "Player 2's melds" });
    expect(reveal).toHaveTextContent("Player 2 knocked · deadwood 2");
    expect(within(reveal).getByRole("img", { name: "Queen of spades" })).toBeInTheDocument();
    const names = within(hand()).getAllByRole("button").map((b) => b.getAttribute("aria-label"));
    expect(names).toEqual(expect.arrayContaining(["Lay off 7 of clubs", "Lay off Jack of diamonds"]));
    expect(names).toHaveLength(2);
    await user.click(screen.getByRole("button", { name: "Lay off 7 of clubs" }));
    await user.click(screen.getByRole("button", { name: "Done" }));
    expect(sent).toEqual([{ type: "select", card: handleOf("7C") }, { type: "end-phase" }]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows a face-down card for the knock discard when the defender is not shown it", () => {
    setup({ ...layOffView, round: { ...layingOff, knock_card: null } });
    const reveal = screen.getByRole("region", { name: "Player 2's melds" });
    expect(within(reveal).getByRole("img", { name: "Knock discard (face down)" })).toBeInTheDocument();
    expect(faces(reveal)).not.toContain("QS");
  });

  it("says no more cards to lay off once one has been laid off", () => {
    const none = { ...layOffView, legal_choices: [{ type: "end-phase" } as Choice] };
    const { unmount } = setup(none);
    expect(screen.getByRole("status")).toHaveTextContent("No cards to lay off. Press Done.");
    unmount();
    const round = { ...layingOff, seats: [layingOff.seats[0]!, { ...layingOff.seats[1]!, melds: layingOff.seats[1]!.melds.map((m, i) => (i === 0 ? { ...m, laid_off: cards("7C") } : m)) }] };
    setup({ ...none, round });
    expect(screen.getByRole("status")).toHaveTextContent("No more cards to lay off. Press Done.");
  });

  it("marks cards already laid off", () => {
    const round = { ...layingOff, seats: [layingOff.seats[0]!, { ...layingOff.seats[1]!, melds: layingOff.seats[1]!.melds.map((m, i) => (i === 0 ? { ...m, laid_off: cards("7C") } : m)) }] };
    setup({ ...layOffView, round });
    expect(screen.getByRole("img", { name: "7 of clubs, laid off" })).toBeInTheDocument();
  });
});

describe("hidden information", () => {
  it("the knocker sees nothing of the defender's cards while they lay off", () => {
    setup(knockerWaitingView, { act: true });
    const allowed = new Set([
      ...knockerWaitingView.players[1]!.zones[0]!.cards!.map((c) => c.id),
      ...knockerWaitingView.table!.find((z) => z.name === "discard")!.cards!.map((c) => c.id),
      ...layingOff.seats[1]!.melds.flatMap((m) => m.cards.map((c) => c.id)),
      ...layingOff.seats[1]!.deadwood.map((c) => c.id),
      layingOff.knock_card!.id,
    ]);
    const shown = faces(document.body);
    expect(shown.length).toBeGreaterThan(0);
    for (const id of shown) expect(allowed.has(id!)).toBe(true);
    for (const id of ["2S", "3S", "4S", "5H", "6H", "7H", "7C", "JD", "QH", "KD"]) expect(shown).not.toContain(id);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(within(hand()).queryAllByRole("button")).toHaveLength(0);
    expect(screen.getByRole("status")).toHaveTextContent("Player 1 is laying off.");
  });

  it("the defender's cards appear only once the hand is scored", () => {
    setup({ ...knockerWaitingView, phase: "offer-upcard", round: hand3Scored }, { keepSummary: true });
    const summary = screen.getByRole("dialog");
    expect(faces(summary)).toEqual(expect.arrayContaining(["QH", "KD", "2S", "7C", "JD"]));
  });

  it("an unrevealed seat in a summary shows no cards", () => {
    const round = { ...hand3Scored, seats: [{ ...hand3Scored.seats[0]!, revealed: false, melds: [], deadwood: [] }, hand3Scored.seats[1]!] };
    setup({ ...upcardView, round }, { keepSummary: true });
    expect(within(screen.getByRole("dialog")).getByText("Cards not shown.")).toBeInTheDocument();
  });
});

describe("hand summary", () => {
  it("shows the last hand until dismissed, then can bring it back", async () => {
    const { user } = setup(upcardView, { keepSummary: true });
    const dialog = screen.getByRole("dialog", { name: "Player 2 wins the hand" });
    expect(dialog).toHaveTextContent("Hand 3");
    expect(dialog).toHaveTextContent("+18");
    expect(within(dialog).getByRole("row", { name: /Deadwood difference/ })).toHaveTextContent("+18");
    expect(within(dialog).getByRole("img", { name: "7 of clubs, laid off" })).toBeInTheDocument();
    expect(within(dialog).getByRole("img", { name: "Jack of diamonds, laid off" })).toBeInTheDocument();
    expect(within(dialog).getByText("Knocked")).toBeInTheDocument();
    expect(dialog).toHaveTextContent("Match");
    await user.click(within(dialog).getByRole("button", { name: "Continue" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show hand 3 summary" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("names an undercut and a gin", () => {
    const undercut = { ...hand3Scored, winner: 0, points: 29, lines: [{ seat: 0, label: "deadwood difference", points: 4 }, { seat: 0, label: "undercut bonus", points: 25 }] };
    setup({ ...upcardView, round: undercut }, { keepSummary: true, names: ["You", "Built-in program"] });
    const d = screen.getByRole("dialog", { name: "You undercut" });
    expect(within(d).getAllByText("Undercut").length).toBeGreaterThan(0);
    expect(within(d).getByRole("row", { name: /Undercut bonus/ })).toHaveTextContent("+25");
  });

  it("notes that ties go to the defender when an undercut has equal deadwood", () => {
    const seats = [{ ...hand3Scored.seats[0]!, deadwood_points: 2 }, hand3Scored.seats[1]!];
    const tie = { ...hand3Scored, seats, winner: 0, points: 25, lines: [{ seat: 0, label: "undercut bonus", points: 25 }] };
    setup({ ...upcardView, round: tie }, { keepSummary: true });
    expect(within(screen.getByRole("dialog")).getByText("Equal deadwood: ties go to the defender.")).toBeInTheDocument();
  });

  it("gives no tie note for an undercut with fewer deadwood or a plain knock", () => {
    const undercut = { ...hand3Scored, winner: 0, points: 29, lines: [{ seat: 0, label: "undercut bonus", points: 25 }] };
    setup({ ...upcardView, round: undercut }, { keepSummary: true });
    expect(screen.queryByText(/Equal deadwood/)).toBeNull();
    document.body.innerHTML = "";
    setup(upcardView, { keepSummary: true });
    expect(screen.queryByText(/Equal deadwood/)).toBeNull();
  });

  it("shows your own hand in a void hand and hides only the other seat", () => {
    const own = hand3Scored.seats[0]!;
    const voided = { ...hand3Scored, status: "void" as const, knocker: null, knock_card: null, winner: null, points: 0, lines: [],
      seats: [{ ...own, revealed: true }, { ...hand3Scored.seats[1]!, melds: [], deadwood: [], deadwood_points: 0, revealed: false }] };
    setup({ ...upcardView, round: voided }, { keepSummary: true });
    const d = screen.getByRole("dialog", { name: "Void hand" });
    expect(faces(d)).toEqual(expect.arrayContaining(["2S", "3S", "4S", "QH", "KD"]));
    expect(faces(d)).not.toContain("2H");
    expect(within(d).getAllByText("Cards not shown.")).toHaveLength(1);
  });

  it("explains a void hand", () => {
    const voided = { ...hand3Scored, status: "void" as const, knocker: null, knock_card: null, winner: null, points: 0, lines: [],
      seats: hand3Scored.seats.map((s) => ({ ...s, melds: [], deadwood: [], deadwood_points: 0, revealed: false })) };
    setup({ ...upcardView, round: voided }, { keepSummary: true });
    const d = screen.getByRole("dialog", { name: "Void hand" });
    expect(d).toHaveTextContent("No points");
    expect(faces(d)).toEqual([]);
  });

  it("is not shown while the defender lays off", () => {
    setup(layOffView, { keepSummary: true });
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("conceded match", () => {
  const conceded = { winner: 1, reason: { kind: "conceded" as const }, turn: 30, decks: [] };
  function over(opts: { names?: string[]; outcome?: typeof conceded } = {}) {
    const sent: Choice[] = [];
    const scope = `c${++scopeN}`;
    useGinSummary.getState().dismiss(`${scope}:0`, 3);
    const utils = render(<GinTable view={layOffView} names={opts.names} scope={scope} outcome={opts.outcome ?? conceded}
      matchEnd={<><button type="button">Rematch</button><button type="button">Watch replay</button></>} />);
    return { ...utils, sent, user: userEvent.setup() };
  }

  it("shows the winner, the scores, who conceded and the end-of-match buttons", async () => {
    const { user } = over({ names: ["You", "Built-in program"] });
    const d = screen.getByRole("dialog", { name: "Built-in program wins the match" });
    expect(d).toHaveTextContent("You conceded.");
    expect(within(d).getByRole("row", { name: /^You/ })).toHaveTextContent(/31\s*2/);
    expect(within(d).getByRole("row", { name: /Built-in program/ })).toHaveTextContent(/18\s*1/);
    expect(within(d).getByRole("button", { name: "Rematch" })).toBeInTheDocument();
    expect(within(d).getByRole("button", { name: "Watch replay" })).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("You conceded.");
    expect(screen.getByRole("region", { name: "Match score" })).toHaveTextContent("Match over");
    await user.click(within(d).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show final score" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("uses the seat names of pass-and-play", () => {
    over({ outcome: { ...conceded, winner: 0 } });
    expect(screen.getByRole("dialog", { name: "Player 1 wins the match" })).toHaveTextContent("Player 2 conceded.");
  });

  it("does not let anyone act once the match is over", () => {
    over();
    expect(within(hand()).queryAllByRole("button")).toHaveLength(0);
  });
});

describe("replay summary", () => {
  const replay = (view: View) => render(<GinTable view={view} mode="replay" scope={`r${++scopeN}`} />);

  it("shows the hand summary only at the step where the hand ended", async () => {
    const { unmount } = replay(upcardView);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    unmount();
    // The same hand 3 summary is still in the view a few steps into hand 4.
    replay({ ...drawView, round: hand3Scored });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: "Show hand 3 summary" })).toBeInTheDocument();
  });

  it("closes the summary and brings it back from the score panel", async () => {
    replay(upcardView);
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show hand 3 summary" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("shows the final summary on the last step", () => {
    replay(matchOverView);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});

describe("how to play", () => {
  it("opens the rules over the table without leaving the game", async () => {
    const scope = `h${++scopeN}`;
    useGinSummary.getState().dismiss(`${scope}:0`, 2);
    const sent: Choice[] = [];
    render(<GinTable view={drawView} scope={scope} onChoose={(c) => sent.push(c)} rulesMarkdown={"# Gin Rummy\n\nPlay to **100**.\n\n- one"} />);
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "How to play" }));
    const d = screen.getByRole("dialog", { name: "How to play" });
    expect(within(d).getByText("100").tagName).toBe("STRONG");
    expect(within(d).getByText(/Knock/)).toBeInTheDocument();
    await user.click(within(d).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: "Draw from the stock (29 cards)" })).toBeEnabled();
  });
});

describe("match end", () => {
  it("shows the final hand with the tally and the match-end actions", () => {
    setup(matchOverView, { keepSummary: true, names: ["You", "Built-in program"], matchEnd: <button type="button">Rematch</button> });
    const d = screen.getByRole("dialog", { name: "You go gin" });
    const tally = within(d).getByRole("region", { name: "Final score" });
    expect(tally).toHaveTextContent("You win the match");
    expect(within(tally).getByRole("row", { name: /^You/ })).toHaveTextContent(/112\s*5\s*125\s*100\s*337/);
    expect(within(tally).getByRole("row", { name: /Built-in program/ })).toHaveTextContent("139");
    expect(within(d).getByRole("button", { name: "Rematch" })).toBeInTheDocument();
    expect(within(d).getByText("Gin")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("You win the match.");
  });

  it("marks a shutout", () => {
    const tally = { ...matchOverView.tally!, shutout: true };
    setup({ ...matchOverView, tally }, { keepSummary: true });
    expect(within(screen.getByRole("dialog")).getByText("Shutout")).toBeInTheDocument();
  });
});

describe("upcard offer", () => {
  it("takes or passes the upcard", async () => {
    const { sent, user } = setup(upcardView);
    expect(screen.getByRole("status")).toHaveTextContent("Take the upcard (3♠), or pass.");
    await user.click(screen.getByRole("button", { name: "Take upcard" }));
    await user.click(screen.getByRole("button", { name: "Pass" }));
    await user.click(screen.getByRole("button", { name: "Take the upcard, 3 of spades" }));
    expect(sent).toEqual([{ type: "mode", index: 1 }, { type: "pass" }, { type: "mode", index: 1 }]);
  });

  it("shows the dealer and the hand number once known", () => {
    setup(upcardView);
    const score = screen.getByRole("region", { name: "Match score" });
    expect(score).toHaveTextContent("Hand 4");
    expect(score).toHaveTextContent("First to 100");
    expect(within(score).getAllByRole("listitem")[1]).toHaveTextContent(/Player 2Dealer36/);
    expect(cv("3S").id).toBe("3S");
  });
});

it("takes the dealer, the hand number and the target from the view's deal facts", () => {
  const view: View = { ...drawView, round: null, deal: { hand: 3, dealer: 1, target_score: 150, knock_limit: 10 } };
  const { container } = setup(view);
  expect(screen.getByText("Hand 3")).toBeInTheDocument();
  expect(screen.getByText("First to 150")).toBeInTheDocument();
  const chips = [...container.querySelectorAll('[data-chip="dealer"]')];
  expect(chips.length).toBeGreaterThan(0);
  expect(container.querySelector(".gin-seat-them [data-chip=\"dealer\"]") !== null).toBe(view.viewer === 0);
});

describe("meldOrder", () => {
  it("puts cards laid off below a run's low end in rank order, and keeps sets as laid", async () => {
    const { meldOrder } = await import("./GinSummary.tsx");
    const card = (id: string, handle: number) => ({ handle, id }) as unknown as import("@tcggym/engine-client").CardView;
    const run = meldOrder("run", [card("5S", 1), card("6S", 2), card("7S", 3)], [card("4S", 4), card("3S", 5), card("8S", 6)]);
    expect(run.map((x) => `${x.card.id}${x.laidOff ? "*" : ""}`)).toEqual(["3S*", "4S*", "5S", "6S", "7S", "8S*"]);
    const set = meldOrder("set", [card("9S", 1), card("9H", 2), card("9D", 3)], [card("9C", 4)]);
    expect(set.map((x) => x.card.id)).toEqual(["9S", "9H", "9D", "9C"]);
  });
});
