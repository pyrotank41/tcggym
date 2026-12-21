import previous from "../../../../tests/fixtures/onepiece/formats/standard-2026-10-12.json";
import current from "../../../../tests/fixtures/onepiece/formats/standard-2026-11-27.json";
import upcoming from "../../../../tests/fixtures/onepiece/formats/standard-2027-04-01.json";
import extra from "../../../../tests/fixtures/onepiece/formats/extra-2026-11-27.json";
import { FAKE_PACK, type DeckRulesInfo } from "@tcggym/engine-client";
import { expect, it } from "vitest";
import { renderHook } from "@testing-library/react";
import { sessionFormatIds, formatChoices, formatNotes, formatRules, isBetaFormat, playedFormat, useFormat } from "./formats.ts";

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

it("lists beta test formats (newest of each family in effect) after the official ones, never as the default, with their notes", () => {
  const dated = (id: string, day: string, extra: object = {}) => ({ id, version: day, effective_on: day, banned: [], ...extra });
  const event = (day: string) => dated("event-double-" + day, day, { name: "Test Double (beta)", beta: true, notes: ["PROVISIONAL: an invented reading."],
    resource_variants: [{ card: "TX-DOUBLE", kind: "don", copies: 1 }] });
  // A beta file whose id looks like an official family never joins it.
  const sneaky = dated("standard-2026-12-01", "2026-12-01", { name: "Sneaky (beta)", beta: true });
  const pack = { ...FAKE_PACK, formats: [event("2026-12-30"), dated("standard-2026-11-27", "2026-11-27", { name: "Standard" }), event("2026-11-27"), event("2026-12-10"), sneaky] };
  const choices = formatChoices(pack, "2026-12-18");
  expect(choices).toEqual([
    { id: "standard-2026-11-27", label: "Standard · Current" },
    { id: "event-double-2026-12-10", label: "Test Double (beta)" },
    { id: "standard-2026-12-01", label: "Sneaky (beta)" },
  ]);
  expect(isBetaFormat(pack, "event-double-2026-12-10")).toBe(true);
  expect(isBetaFormat(pack, "standard-2026-11-27")).toBe(false);
  expect(formatNotes(pack, "event-double-2026-12-10")).toEqual(["PROVISIONAL: an invented reading."]);
  expect(formatNotes(pack, "standard-2026-11-27")).toEqual([]);
  // Without the beta rules there are no beta formats at all.
  expect(formatChoices({ ...pack, formats: pack.formats.filter(f => !("beta" in f)) }, "2026-12-18").map(c => c.id)).toEqual(["standard-2026-11-27"]);
  // The default (and the one ranked uses) stays the current Standard; a beta format is only an explicit choice.
  const { result } = renderHook(() => useFormat(pack));
  expect(result.current.format).toBe(result.current.current);
  expect(isBetaFormat(pack, result.current.current)).toBe(false);
});

it("keeps the Preview format working when the beta rules also mark it beta", () => {
  const preview = { id: "preview-2026-11-27", version: "x", name: "Preview", effective_on: "2026-11-27", banned: [], allow_preview: true, beta: true };
  const standard = { id: "standard-2026-11-27", version: "x", effective_on: "2026-11-27", banned: [] };
  expect(formatChoices({ ...FAKE_PACK, formats: [standard, preview] }, "2026-12-18")).toEqual([
    { id: "standard-2026-11-27", label: "Current" },
    { id: "preview-2026-11-27", label: "Preview · Standard with preview cards" },
  ]);
});

it("knows the format of a hub game and of an online room, so the board shows its spots from the start", () => {
  expect(playedFormat({ hub: { mode: "program", format: "double-test" } as never })).toBe("double-test");
  expect(playedFormat({ online: { revision: 0, format: "double-test" } })).toBe("double-test");
  expect(playedFormat({ online: { revision: 0, format: null } })).toBeUndefined();
  expect(playedFormat({})).toBeUndefined();
});

it("offers only the effective regulations and enabled events for new sessions", () => {
  const dated = [extra, upcoming, previous, current].map(({ id, name, version, effective_on, banned }) =>
    ({ id, name, version, effective_on, banned }));
  const event = { ...dated[3]!, id: "event-2026-11-27", beta: true, name: "Event" };
  const formats = [{ id: "cr-1.2.1", version: "1.2.1", banned: [] }, ...dated, event];
  const pack = { ...FAKE_PACK, formats };
  expect(sessionFormatIds(pack, "2027-03-31")).toEqual([current.id, extra.id, event.id]);
  expect(sessionFormatIds(pack, "2027-04-01")).toEqual([upcoming.id, extra.id, event.id]);
  expect(sessionFormatIds({ ...pack, formats: [dated[1]!] }, "2027-03-31")).toEqual([]);
  expect(sessionFormatIds({ ...pack, formats: [] })).toBeUndefined();
});
