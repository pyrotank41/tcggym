import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Observation, PackInfo } from "@tcggym/engine-client";
import { TurnOrderNotice } from "./TurnOrderNotice.tsx";

function opening(viewer: number, active: number, chooser: number, cards = 5, turns = [0, 0]) {
  const prompt = cards ? (active === viewer ? "mulligan" : null) : (chooser === viewer ? "first-player" : null);
  return {
    first_seat: chooser, turns_taken: turns,
    view: { viewer, active, players: [0, 1].map(seat => ({ seat, zones: [{ name: "hand", count: cards }] })),
      prompt: prompt ? { purpose: prompt } : null },
  } as unknown as Observation;
}
const pack = { game: "onepiece", roles: { hand: "hand" } } as PackInfo;

describe("Turn order during the opening deal", () => {
  it.each([0, 1])("shows the choice to seat %i even when the chooser elects to go second", viewer => {
    const { rerender } = render(<TurnOrderNotice observation={opening(viewer, viewer, 1 - viewer)} pack={pack} />);
    expect(screen.getByRole("status")).toHaveTextContent("You go first");
    rerender(<TurnOrderNotice observation={opening(viewer, 1 - viewer, viewer)} pack={pack} />);
    expect(screen.getByRole("status")).toHaveTextContent("You go second");
    rerender(<TurnOrderNotice observation={opening(viewer, 1 - viewer, 1 - viewer)} pack={pack} />);
    expect(screen.getByRole("status")).toHaveTextContent("You go second");
  });

  it.each([0, 1])("says nothing to seat %i before the choice is made", viewer => {
    render(<TurnOrderNotice observation={opening(viewer, 0, 0, 0)} pack={pack} />);
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("hides after opening setup and outside this game", () => {
    const { rerender } = render(<TurnOrderNotice observation={opening(0, 0, 1, 5, [1, 0])} pack={pack} />);
    expect(screen.queryByRole("status")).toBeNull();
    rerender(<TurnOrderNotice observation={opening(0, 0, 1)} pack={{ ...pack, game: "gin" }} />);
    expect(screen.queryByRole("status")).toBeNull();
  });
});
