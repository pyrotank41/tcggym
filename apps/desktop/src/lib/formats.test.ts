import previous from "../../../../tests/fixtures/onepiece/formats/standard-2026-10-12.json";
import current from "../../../../tests/fixtures/onepiece/formats/standard-2026-11-27.json";
import upcoming from "../../../../tests/fixtures/onepiece/formats/standard-2027-04-01.json";
import extra from "../../../../tests/fixtures/onepiece/formats/extra-2026-11-27.json";
import { FAKE_PACK, type DeckRulesInfo } from "@tcggym/engine-client";
import { expect, it } from "vitest";
import { formatChoices, formatRules } from "./formats.ts";

it("changes Current on the effective date, retaining the preceding list", () => {
  const pack = { ...FAKE_PACK, formats: ["2026-11-27", "2026-10-12", "2027-01-01"].map(day =>
    ({ id: "standard-" + day, version: day, effective_on: day, banned: [] })) };
  expect(formatChoices(pack, "2026-12-31")).toEqual([
    { id: "standard-2026-11-27", label: "Current" },
    { id: "standard-2026-10-12", label: "Previous ban list" },
    { id: "standard-2027-01-01", label: "Upcoming from 2027-01-01" },
  ]);
  expect(formatChoices(pack, "2027-01-01")).toEqual([
    { id: "standard-2027-01-01", label: "Current" },
    { id: "standard-2026-11-27", label: "Previous ban list" },
  ]);
});

it("rotates the bundled Standard choices on April 1 while keeping Extra available", () => {
  const formats = [extra, upcoming, previous, current].map(({ id, version, name, effective_on, banned }) =>
    ({ id, version, name, effective_on, banned }));
  const pack = { ...FAKE_PACK, formats };
  expect(formatChoices(pack, "2027-03-31")).toEqual([
    { id: current.id, label: "Standard Regulation · Current" },
    { id: previous.id, label: "Standard Regulation · Previous ban list" },
    { id: upcoming.id, label: "Standard Regulation · Upcoming from 2027-04-01" },
    { id: extra.id, label: "Extra Regulation" },
  ]);
  expect(formatChoices(pack, "2027-04-01").map(c => c.id)).toEqual([upcoming.id, current.id, extra.id]);
  expect(extra.banned).toEqual(current.banned);
  expect(extra.banned_pairs).toEqual(current.banned_pairs);
  expect(extra.restricted).toEqual(current.restricted);
});

it("offers the Preview format only with beta rules, and keeps preview cards out of official formats", () => {
  const formats = [current, extra].map(({ id, version, name, effective_on, banned }) => ({ id, version, name, effective_on, banned }));
  expect(formatChoices({ ...FAKE_PACK, formats }, "2026-12-17").some(c => c.id.startsWith("preview-"))).toBe(false);
  const preview = { id: "preview-2026-11-27", version: "2026-11-27", name: "Preview", effective_on: "2026-11-27", banned: current.banned, allow_preview: true };
  const blocked = { "TC-P01": "TC-P01 is a preview card. It is not released yet, so it is not legal in Standard Regulation. Use the Preview format." };
  const pack = { ...FAKE_PACK, formats: [...formats.map(f => ({ ...f, block_errors: blocked })), preview] };
  const choices = formatChoices(pack, "2026-12-17");
  expect(choices.at(-1)).toEqual({ id: "preview-2026-11-27", label: "Preview · Standard with preview cards" });
  expect(choices[0]!.id).toBe(current.id);
  const rules = { leader_kind: "leader", colors_match_leader: true, copies_by_name: true, banned: [], restricted: [], official_format: null, kinds: [], fixed_cards: [] } as unknown as DeckRulesInfo;
  expect(formatRules(pack, rules, current.id).block_errors?.["TC-P01"]).toMatch(/Use the Preview format/);
  expect(formatRules(pack, rules, extra.id).block_errors?.["TC-P01"]).toMatch(/preview card/);
  expect(formatRules(pack, rules, preview.id).block_errors?.["TC-P01"]).toBeUndefined();
});
