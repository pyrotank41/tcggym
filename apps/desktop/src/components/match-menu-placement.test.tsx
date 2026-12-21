import { screen } from "@testing-library/react";
import { FAKE_PACK, FakeClient } from "@tcggym/engine-client";
import { expect, it } from "vitest";
import { renderWith } from "../test/helpers.tsx";
import { SHARED_PLAYMAT } from "../lib/shared-playmat.ts";
import { Table } from "./Table.tsx";

it("keeps match actions inside the turn summary", async () => {
  const client = new FakeClient();
  const snapshot = await client.startGame({ pack_id: "fake-pack", decks: ["ash", "moss"], human_seat: 0, seed: "7" });
  renderWith(<Table sharedPlaymat view={snapshot.observation.view} pack={{ ...FAKE_PACK, game: "onepiece", layout: SHARED_PLAYMAT }}
    slots={{ session: <button aria-label="Match menu">Actions</button> }} />);
  const menu = screen.getByRole("button", { name: "Match menu" });
  expect(menu.closest(".turn-summary")).not.toBeNull();
  expect(menu.closest(".match-turn-heading")?.querySelector(".turn-summary")).not.toBeNull();
});
