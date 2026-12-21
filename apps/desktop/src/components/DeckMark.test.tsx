import { FAKE_PACK, FakeClient, type RoomDeck } from "@tcggym/engine-client";
import { render, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { createServices, ServicesProvider } from "../app/context.tsx";
import { testPlatform } from "../test/helpers.tsx";
import { DeckMark } from "./LeaderMark.tsx";

it("shows the chosen leader and replaces it for a submitted list, even without a saved name", async () => {
  const pack = { ...FAKE_PACK, art: "pictures", roles: { ...FAKE_PACK.roles, primary_unit: "field" } };
  const client = new FakeClient();
  const art = vi.spyOn(client, "cardArt").mockResolvedValueOnce("first.png").mockResolvedValueOnce("next.png");
  const services = createServices(client, testPlatform());
  const mark = (deck: RoomDeck) => <ServicesProvider services={services}><DeckMark pack={pack} deck={deck} /></ServicesProvider>;
  const ui = render(mark("ash"));
  await waitFor(() => expect(ui.container.querySelector("img")).toHaveAttribute("src", "first.png"));
  ui.rerender(mark({ cards: [["F-005", 1], ["F-002", 1]] }));
  await waitFor(() => expect(ui.container.querySelector("img")).toHaveAttribute("src", "next.png"));
  expect(art).toHaveBeenLastCalledWith(pack.pack_id, expect.any(String), "F-002");
  ui.rerender(mark("missing"));
  expect(ui.container.querySelector(".friend-sleeve")).toBeTruthy();
});
