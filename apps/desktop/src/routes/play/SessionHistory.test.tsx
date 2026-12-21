import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { FAKE_PACK, FakeClient, type SessionView } from "@tcggym/engine-client";
import { createServices } from "../../app/context.tsx";
import { renderWith, testPlatform } from "../../test/helpers.tsx";
import { SessionHistory } from "./SessionHistory.tsx";

it("shows public leaders for the right game and channel, with the viewer on the left", async () => {
  const pack = { ...FAKE_PACK, roles: { ...FAKE_PACK.roles, primary_unit: "leader" } };
  const [a, b] = pack.cards;
  const setup = { manifest: { format: "standard" }, rewind: true };
  const view = { id: "session", game_count: 2, games: [
    { code: "second", winner: 0, beta: false, reason: "conceded", setup },
    { code: "first", winner: 1, beta: false, reason: "damage-out", setup },
  ] } as unknown as SessionView;
  const client = new FakeClient();
  Object.assign(client, {
    opponents: vi.fn(async () => ({ opponents: [{ app: true, program_id: "sample-app", key: "opponent" }] })),
    headToHead: vi.fn(async () => ({ sessions: [{ games: [
      { code: "second", beta: false, own_leader: a!.id, opponent_leader: b!.id },
      { code: "second", beta: true, own_leader: "Other channel" },
      { code: "first", beta: false, turns: 5, own_leader: b!.id, opponent_leader: a!.id },
    ] }] })),
  });
  const watch = vi.fn();
  renderWith(<SessionHistory pack={pack} view={view} gameId={20} seat={1} peer="Sample App" programId="sample-app"
    disabled={false} watch={watch} />, createServices(client, testPlatform()));
  await screen.findByText("You won on turn 5");
  const [loss, win] = screen.getAllByRole("article");
  expect(loss).toHaveTextContent("Game 2Loss");
  expect(loss).toHaveTextContent(a!.name + " vs " + b!.name);
  expect(loss).toHaveTextContent("You resigned");
  expect(win).toHaveTextContent("Game 1Win");
  expect(screen.queryByText("Other channel")).toBeNull();
  expect(screen.getByText(/Rewind allowed/)).toBeVisible();
  await userEvent.click(within(win!).getByRole("button", { name: "Watch replay" }));
  expect(watch).toHaveBeenCalledWith(view.games[1]);
});
