import { FAKE_PACK, type View } from "@tcggym/engine-client";
import { describe, expect, it } from "vitest";
import { costText, describeChoice, optionChoice, purposeTitle, sortChoices } from "../lib/choices.ts";

// the interface words for the new cost parts and questions (cost picks, top or bottom, choose one).
describe("new cost parts and questions", () => {
  it("states each new cost part in words", () => {
    expect(costText({ counter: "trash", amount: 1, kind: "move-self" })).toBe("put this card into your trash");
    expect(costText({ counter: "deck", amount: 2, kind: "mill" })).toBe("trash 2 cards from the top of your deck");
    expect(costText({ counter: "hand", amount: 1, kind: "life", filter: "top or bottom" })).toBe("move 1 card from the top or bottom of your damage zone to your hand");
    expect(costText({ counter: "top", amount: 1, kind: "turn-buffer", filter: "face-up" })).toBe("turn the top 1 damage-buffer card face up");
    expect(costText({ counter: "bottom", amount: 1, kind: "turn-buffer", filter: "face-down" })).toBe("turn the bottom 1 damage-buffer card face down");
    expect(costText({ counter: "top-or-bottom", amount: 1, kind: "turn-buffer", filter: "face-down" })).toBe("turn the top or the bottom damage-buffer card face down");
    expect(costText({ counter: "", amount: 2, kind: "return-active" })).toBe("return 2 untired resources to the resource deck");
    expect(costText({ counter: "rest", amount: 1, kind: "choose", filter: "a character" })).toBe("rest 1 of your cards (a character)");
    expect(costText({ counter: "move:deck", amount: 3, kind: "choose" })).toBe("put 3 of your cards into your deck");
    expect(costText({ counter: "give:1", amount: 1, kind: "choose" })).toBe("give 1 active resource card to 1 of your cards");
    expect(costText({ counter: "bonus:power:-5000", amount: 1, kind: "choose" })).toBe("give 1 of your cards -5000 power");
    expect(costText({ counter: "remove", amount: 1, kind: "choose" })).toBe("destroy 1 of your cards");
  });

  it("names the new questions and their answers", () => {
    expect(purposeTitle("cost-pick")).toBe("Choose a card to pay the cost");
    expect(purposeTitle("choose-one")).toBe("Choose one of the effect's options");
    expect(purposeTitle("top-or-bottom")).toContain("top or the bottom");
    const view = { prompt: { purpose: "top-or-bottom", options: [{ kind: "yes" }, { kind: "no" }] }, players: [], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "answer", yes: true }, view, FAKE_PACK)).toBe("Use the top card");
    expect(describeChoice({ type: "answer", yes: false }, view, FAKE_PACK)).toBe("Use the bottom card");
    expect(describeChoice({ type: "mode", index: 1 }, view, FAKE_PACK)).toBe("Option 2");
    expect(optionChoice({ kind: "mode", index: 0 })).toEqual({ type: "mode", index: 0 });
    expect(sortChoices([{ type: "mode", index: 1 }, { type: "mode", index: 0 }])).toEqual([{ type: "mode", index: 1 }, { type: "mode", index: 0 }]);
  });
});

// the interface words for the new questions (how many, arranging on top, top or bottom for cards looked at).
describe("new action questions", () => {
  it("names them and their answers", () => {
    expect(purposeTitle("how-many")).toContain("How many");
    expect(purposeTitle("top-order")).toContain("from the top down");
    expect(purposeTitle("place-top-or-bottom")).toContain("on top of your deck, or at the bottom");
    const many = { prompt: { purpose: "how-many", options: [{ kind: "mode", index: 0 }, { kind: "mode", index: 1 }] }, players: [], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "mode", index: 0 }, many, FAKE_PACK)).toBe("None");
    expect(describeChoice({ type: "mode", index: 2 }, many, FAKE_PACK)).toBe("2");
    const end = { prompt: { purpose: "place-top-or-bottom", options: [{ kind: "yes" }, { kind: "no" }] }, players: [], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "answer", yes: true }, end, FAKE_PACK)).toBe("Keep them on top of your deck");
    expect(describeChoice({ type: "answer", yes: false }, end, FAKE_PACK)).toBe("Put them at the bottom of your deck");
  });
});

// the order question of the effects kept for the end of the turn (rule 6-6-1-2).
describe("effects kept for the end of the turn", () => {
  it("names the question and each kept effect by its card", () => {
    expect(purposeTitle("delayed-order")).toContain("end of this turn");
    const kept = [
      { card: "nope-1", effect: 0, action: 0, source: 5, turn: 3 },
      { card: "nope-2", effect: 0, action: 1, source: null, hidden: true, turn: 3 },
    ];
    const v = { prompt: { purpose: "delayed-order", options: [{ kind: "mode", index: 0 }, { kind: "mode", index: 1 }] }, players: [{ seat: 0, zones: [], delayed: kept }], phase: "end", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "mode", index: 1 }, v, FAKE_PACK)).toContain("end-of-turn effect");
    expect(describeChoice({ type: "mode", index: 5 }, v, FAKE_PACK)).toBe("End-of-turn effect 6");
  });
});

// the replacement question (rule 8-1-3-4).
describe("replacement effects", () => {
  it("names the question and its answers", () => {
    expect(purposeTitle("replace-instead")).toContain("instead");
    const v = { prompt: { purpose: "replace-instead", options: [{ kind: "card", card: 3 }, { kind: "no" }] }, players: [{ seat: 0, zones: [] }], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "select", card: 3 }, v, FAKE_PACK)).toContain("instead");
    expect(describeChoice({ type: "answer", yes: false }, v, FAKE_PACK)).toBe("Skip this replacement");
  });
});

// the yes-or-no replacement question (rule 8-1-3-4).
describe("replacement effects asked yes or no", () => {
  it("names the question and its answers", () => {
    expect(purposeTitle("replace-may")).toContain("instead");
    const v = { prompt: { purpose: "replace-may", options: [{ kind: "yes" }, { kind: "no" }] }, players: [{ seat: 0, zones: [] }], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "answer", yes: true }, v, FAKE_PACK)).toContain("instead");
    expect(describeChoice({ type: "answer", yes: false }, v, FAKE_PACK)).toBe("Skip this replacement");
  });
});

describe("ordering ending processes and replacements", () => {
  it("distinguishes resolution from expiry", () => {
    const view = { prompt: { purpose: "end-phase-order", options: [
      { kind: "mode", index: 0, card_id: "Clock", effect: 0, process: "resolve" },
      { kind: "mode", index: 1, card_id: "Clock", effect: 0, process: "expire" },
    ] }, players: [] } as unknown as View;
    expect(describeChoice({ type: "mode", index: 0 }, view, FAKE_PACK)).toBe("Resolve effect 1 of Clock next");
    expect(describeChoice({ type: "mode", index: 1 }, view, FAKE_PACK)).toBe("Let effect 1 of Clock expire next");
  });

  it("distinguishes replacements from two copies of the same card", () => {
    const view = { prompt: { purpose: "replacement-order", options: [
      { kind: "mode", index: 0, card_id: "Guard", source: 5, effect: 0 },
      { kind: "mode", index: 1, card_id: "Guard", source: 7, effect: 0 },
    ] }, players: [{ seat: 0, zones: [{ name: "board", cards: [{ handle: 5, id: "Guard" }, { handle: 7, id: "Guard" }] }] }] } as unknown as View;
    expect(describeChoice({ type: "mode", index: 0 }, view, FAKE_PACK)).toContain("position 1");
    expect(describeChoice({ type: "mode", index: 1 }, view, FAKE_PACK)).toContain("position 2");
  });
});

// looking at a Life card.
describe("looking at a Life card", () => {
  it("names the questions and their answers", () => {
    expect(purposeTitle("look-life")).toContain("Life");
    const v = { prompt: { purpose: "look-life", options: [{ kind: "mode", index: 0 }, { kind: "mode", index: 2 }] }, players: [{ seat: 0, zones: [] }], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "mode", index: 2 }, v, FAKE_PACK)).toBe("Your opponent's Life");
    const w = { prompt: { purpose: "life-place", options: [{ kind: "card", card: 3 }, { kind: "no" }] }, players: [{ seat: 0, zones: [] }], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "answer", yes: false }, w, FAKE_PACK)).toBe("Put it at the bottom");
  });
});

// "you may" in the middle of an effect.
describe("an optional part of an effect", () => {
  it("names the question and its answers", () => {
    expect(purposeTitle("may")).toContain("you may");
    const v = { prompt: { purpose: "may", options: [{ kind: "yes" }, { kind: "no" }] }, players: [{ seat: 0, zones: [] }], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "answer", yes: true }, v, FAKE_PACK)).toBe("Yes, do it");
    expect(describeChoice({ type: "answer", yes: false }, v, FAKE_PACK)).toBe("No, skip it");
  });
});

// the owner chooses which DON!! cards go back to the DON!! deck.
describe("returning a chosen DON!! card", () => {
  it("names the question and tells a rested card, an active card and a given card apart", () => {
    expect(purposeTitle("return-resource")).toContain("which one");
    const don = (handle: number, rested: boolean) => ({ handle, id: "X-DON", rested, mods: [] });
    const v = {
      prompt: { purpose: "return-resource", options: [{ kind: "card", card: 1 }, { kind: "card", card: 2 }, { kind: "card", card: 9 }] },
      players: [{ seat: 0, zones: [{ name: "cost", cards: [don(1, true), don(2, false)] }, { name: "char", cards: [{ handle: 5, id: "X-C", rested: false, mods: [], attached: [don(9, false)] }] }] }],
      phase: "main",
      viewer: 0,
    } as unknown as View;
    expect(describeChoice({ type: "select", card: 1 }, v, FAKE_PACK)).toContain("rested");
    expect(describeChoice({ type: "select", card: 2 }, v, FAKE_PACK)).toContain("active");
    expect(describeChoice({ type: "select", card: 9 }, v, FAKE_PACK)).toContain("given to");
  });
  it("words the cost part", () => {
    expect(costText({ counter: "", amount: 1, kind: "return-chosen", filter: "" })).toContain("your choice");
    expect(costText({ counter: "", amount: 2, kind: "return-chosen", filter: "or more" })).toContain("2 or more");
  });
});

// choosing a number ("choose a cost").
describe("choosing a number", () => {
  it("names the question and shows each number", () => {
    expect(purposeTitle("choose-number")).toContain("number");
    const v = { prompt: { purpose: "choose-number", options: [{ kind: "mode", index: 0 }, { kind: "mode", index: 7 }] }, players: [{ seat: 0, zones: [] }], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "mode", index: 7 }, v, FAKE_PACK)).toBe("7");
  });
});

// looking at cards that stay where they are.
describe("looking at the top of a deck", () => {
  it("names the question", () => {
    expect(purposeTitle("peek")).toContain("look");
    const v = { prompt: { purpose: "peek", options: [{ kind: "card", card: 3, seat: 1, zone: "deck", id: null }] }, players: [{ seat: 0, zones: [] }], phase: "main", viewer: 0 } as unknown as View;
    expect(describeChoice({ type: "select", card: 3 }, v, FAKE_PACK)).toContain("Done looking");
  });
});
