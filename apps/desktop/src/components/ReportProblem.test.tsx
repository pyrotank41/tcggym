import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FAKE_PACK } from "@tcggym/engine-client";
import { expect, it, vi } from "vitest";
import { renderApp, renderWith, testPlatform } from "../test/helpers.tsx";
import { createServices } from "../app/context.tsx";
import { FakeClient } from "@tcggym/engine-client";
import { problemLink, ReportProblem } from "./ReportProblem.tsx";

const pack = { ...FAKE_PACK, bundled: true, pack_id: "onepiece-ruleset", game: "onepiece",
  title: "Private player", pack_version: "0.1.1+cards.1.0.0",
  formats: [{ id: "extra-2026-11-27", version: "1", banned: [] }] };

it("opens only a draft on the public repository after a click in Settings", async () => {
  const openLink = vi.fn(async (_link: string) => {});
  const { services } = renderApp({ path: "/settings", platform: { openLink } });
  services.library.getState().select(pack);
  services.settings.getState().set({ chatName: "PrivateName" });
  const link = await screen.findByRole("link", { name: "Report a problem" });
  expect(openLink).not.toHaveBeenCalled();
  await userEvent.click(link);
  const url = new URL(openLink.mock.calls[0]![0]);
  expect(url.origin + url.pathname).toBe("https://github.com/pyrotank41/tcggym/issues/new");
  expect(url.searchParams.get("template")).toBe("bug.yml");
  expect(url.searchParams.get("title")).toContain("[Bug]");
  expect(url.searchParams.get("body")).toContain("One Piece");
  expect(url.searchParams.get("body")).not.toContain("Private");
});

it("uses the match format and public release details, omitting private names and identifiers", () => {
  const services = createServices(new FakeClient(), testPlatform());
  services.updates.setState({ version: "0.3.5" });
  renderWith(<ReportProblem match={{ pack: { ...pack, bundled: false }, format: "extra-2026-11-27" }} />, services);
  const url = new URL(screen.getByRole<HTMLAnchorElement>("link").href);
  const body = url.searchParams.get("body")!;
  for (const field of ["0.3.5", "OS", "One Piece", "0.1.1+cards.1.0.0", "extra-2026-11-27"]) expect(body).toContain(field);
  const local = problemLink("0.3.5", "MacIntel", { ...pack, pack_id: "private", bundled: false, pack_version: "token", game: "user@example.com" }, "secret");
  expect(decodeURIComponent(local)).not.toMatch(/Private|secret|token|user@/);
  expect(decodeURIComponent(local)).toContain("macOS");
  expect(decodeURIComponent(problemLink("0.3.5", "Win32", { ...pack, pack_id: "gin-rummy" }))).toContain("Gin+Rummy");
});
