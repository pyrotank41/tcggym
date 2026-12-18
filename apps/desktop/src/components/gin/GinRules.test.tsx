import { render, screen } from "@testing-library/react";
import { GinRules } from "./GinRules.tsx";

it("shows our rule choices and the pack's rules text, with none of the card-game support wording", () => {
  const { container } = render(<GinRules markdown={"# Gin Rummy\n\n## Cards\n\n- Aces are **low**.\n"} />);
  const choices = screen.getByRole("region", { name: "Our rule choices" });
  for (const text of ["10 or less deadwood", "ties go to the defender", "first to 100", "No big gin", "two cards"]) {
    expect(choices.textContent?.toLowerCase()).toContain(text.toLowerCase());
  }
  expect(screen.getByRole("heading", { name: "Cards" })).toBeInTheDocument();
  expect(screen.getByText("low").tagName).toBe("STRONG");
  expect(container.textContent).not.toMatch(/verified|building block|turn limit|copies|phases/i);
});

it("says so when the pack ships no rules text", () => {
  render(<GinRules />);
  expect(screen.getByText(/not available/)).toBeInTheDocument();
  expect(screen.getByRole("region", { name: "Our rule choices" })).toBeInTheDocument();
});
