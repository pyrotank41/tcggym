import { render, screen } from "@testing-library/react";
import { ALL_CARDS, cardName, cardShort, leastDeadwood, parseCard } from "./cards.ts";
import { CardBackFace, PIP_LAYOUTS, PlayingCard } from "./PlayingCard.tsx";

describe("card ids", () => {
  it("parses every id of the deck and nothing else", () => {
    expect(ALL_CARDS).toHaveLength(52);
    expect(new Set(ALL_CARDS).size).toBe(52);
    for (const id of ALL_CARDS) {
      const c = parseCard(id)!;
      expect(c).not.toBeNull();
      expect(c.rankLabel + c.suit).toBe(id);
      expect(c.rank).toBeGreaterThanOrEqual(1);
      expect(c.rank).toBeLessThanOrEqual(13);
      expect(c.value).toBe(Math.min(c.rank, 10));
      expect(c.red).toBe(c.suit === "H" || c.suit === "D");
    }
    for (const bad of ["", "1S", "11H", "0D", "AX", "10", "S", "as", "JS ", " QD", "KH1", "10CC"]) expect(parseCard(bad)).toBeNull();
  });

  it("names cards in words and short form", () => {
    expect(parseCard("10H")).toMatchObject({ rank: 10, suit: "H", value: 10 });
    expect(parseCard("AS")).toMatchObject({ rank: 1, value: 1 });
    expect(parseCard("KC")).toMatchObject({ rank: 13, value: 10 });
    expect(cardName("7H")).toBe("7 of hearts");
    expect(cardName("QS")).toBe("Queen of spades");
    expect(cardName("AD")).toBe("Ace of diamonds");
    expect(cardName("JC")).toBe("Jack of clubs");
    expect(cardShort("10D")).toBe("10♦");
  });

  it("finds the least deadwood (aces low, one meld per card)", () => {
    expect(leastDeadwood([])).toBe(0);
    expect(leastDeadwood(["5H", "6H", "7H", "8H", "9S", "9D", "9C", "2S", "3S", "4S"])).toBe(0);
    expect(leastDeadwood(["QH", "KH", "AH"])).toBe(21);
    expect(leastDeadwood(["AH", "2H", "3H"])).toBe(0);
    // 7H could make the set or the run; the best use leaves only the king.
    expect(leastDeadwood(["5H", "6H", "7H", "7S", "7D", "KC"])).toBe(10 + 5 + 6);
    expect(leastDeadwood(["5H", "6H", "7H", "7S", "7D", "7C", "KC"])).toBe(10);
    expect(leastDeadwood(["2S", "9S", "5H", "6H", "7H", "8H", "3D", "9D", "AC", "9C"])).toBe(6);
  });
});

describe("PlayingCard", () => {
  it("draws all 52 faces with an accessible name, corner indices and the right body", () => {
    for (const id of ALL_CARDS) {
      const { container, unmount } = render(<PlayingCard id={id} width={80} />);
      const c = parseCard(id)!;
      const svg = screen.getByRole("img", { name: cardName(id) });
      expect(svg).toHaveAttribute("data-card", id);
      const indexText = [...container.querySelectorAll("text")].filter((t) => t.textContent === c.rankLabel);
      expect(indexText.length).toBeGreaterThanOrEqual(2);
      const pips = container.querySelectorAll("[data-pip]").length;
      if (c.rank === 1) expect(pips).toBe(1);
      else if (c.rank <= 10) expect(pips).toBe(c.rank);
      else {
        expect(pips).toBe(0);
        expect(container.querySelector(`[data-court="${c.rankLabel}"]`)).not.toBeNull();
      }
      const ink = container.querySelector("svg > g")!.getAttribute("fill");
      expect(ink).toBe(c.red ? "#bc2757" : "#20232a");
      unmount();
    }
  });

  it("keeps pips of number cards apart and inside the card", () => {
    for (const [rank, spots] of Object.entries(PIP_LAYOUTS)) {
      expect(spots).toHaveLength(Number(rank));
      for (const [x, y] of spots) {
        expect(x).toBeGreaterThan(55);
        expect(x).toBeLessThan(195);
        expect(y).toBeGreaterThan(50);
        expect(y).toBeLessThan(300);
      }
    }
  });

  it("can be decorative inside a labelled control", () => {
    const { container } = render(<button type="button" aria-label="Discard 7 of hearts"><PlayingCard id="7H" decorative /></button>);
    expect(container.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
    expect(screen.getByRole("button", { name: "Discard 7 of hearts" })).toBeInTheDocument();
  });

  it("draws a back that tells nothing about the card", () => {
    const { container } = render(<CardBackFace />);
    expect(screen.getByRole("img", { name: "Face-down card" })).toHaveAttribute("data-card-back");
    expect(container.querySelector("[data-card]")).toBeNull();
    expect(container.textContent).toBe("");
  });
});
