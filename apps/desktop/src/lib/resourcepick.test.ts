import { expect, it } from "vitest";
import { purposeTitle, resourcePickTitle } from "./choices.ts";

it("names which DON!! a resource-pick question is about, whose they are and how many are left", () => {
  expect(resourcePickTitle({ kind: "rest", owner: 0, left: 1 }, 0)).toBe("Which DON!! is rested?");
  expect(resourcePickTitle({ kind: "rest", owner: 0, left: 3 }, 0)).toBe("Which DON!! is rested? (3 more)");
  expect(resourcePickTitle({ kind: "rest", owner: 1, left: 1 }, 0)).toBe("Which of your opponent's DON!! is rested?");
  expect(resourcePickTitle({ kind: "ready", owner: 0, left: 2 }, 0)).toBe("Which DON!! is set active? (2 more)");
  expect(resourcePickTitle({ kind: "give", owner: 0, left: 1 }, 0)).toBe("Which DON!! is given?");
  expect(resourcePickTitle({ kind: "return", owner: 0, left: 2 }, 0)).toBe("Which DON!! returns to the DON!! deck? (2 more)");
  expect(resourcePickTitle(undefined, 0)).toBe(purposeTitle("resource-pick"));
  expect(purposeTitle("resource-pick")).not.toBe(purposeTitle("something-else"));
});
