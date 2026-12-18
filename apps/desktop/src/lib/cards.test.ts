import { FAKE_PACK, type AttachInfo, type CardInfo, type CardView } from "@tcggym/engine-client";
import { expect, it } from "vitest";
import { attachBonus, effectiveStat, variantBonuses } from "./cards.ts";

const base = FAKE_PACK.cards[0]!;
const unit: CardInfo = { ...base, id: "TU-1", name: "Test Unit", kind: "character", stats: { cost: 2, power: 3000 }, text: "Invented test card." };
const plain: CardInfo = { ...base, id: "TU-DON", name: "Test DON", kind: "don", stats: {}, text: "A resource card." };
const double: CardInfo = { ...plain, id: "TU-DOUBLE", name: "Test Double", text: "Invented test variant.", attach_bonus: 2000, supplied_by: "double-test" };
const pack = { ...FAKE_PACK, cards: [unit, plain, double] };
const attach: AttachInfo = { pool: "cost-area", stat: "power", bonus: 1000, max_per_unit: 10 };
const view = (attached: string[]): CardView => ({ handle: 1, id: "TU-1", rested: false, mods: [], attached: attached.map((id, i) => ({ handle: 10 + i, id, rested: true, mods: [] })) });

it("adds each attached card's own bonus to the power fallback: a variant's, else the attach action's", () => {
  expect(variantBonuses(pack)).toEqual(new Map([["TU-DOUBLE", 2000]]));
  expect(attachBonus(attach, { id: "TU-DON" }, pack)).toBe(1000);
  expect(attachBonus(attach, { id: "TU-DOUBLE" }, pack)).toBe(2000);
  expect(effectiveStat(unit, view(["TU-DON", "TU-DOUBLE"]), "power", attach, pack)).toBe(6000);
  expect(effectiveStat(unit, view(["TU-DON", "TU-DON"]), "power", attach, pack)).toBe(5000);
  // Without the pack, every attached card counts the attach action's bonus (as before).
  expect(effectiveStat(unit, view(["TU-DON", "TU-DOUBLE"]), "power", attach)).toBe(5000);
  // The engine's own figure wins whenever the view carries it.
  expect(effectiveStat(unit, { ...view(["TU-DOUBLE"]), effective: [{ stat: "power", amount: 4000 }] }, "power", attach, pack)).toBe(4000);
});
