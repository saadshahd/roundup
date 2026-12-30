import { expect, it } from "vitest";
import type { FileComparison } from "@contracts/agent/FileComparison";
import { compareParams, revisionOf, unshownWhy } from "./fileState";

const unshown = (why: "nested" | "permission" | "oversize"): FileComparison => ({
  base: "b", oldPath: "a", newPath: "a", status: "modified",
  old: { kind: "text", revision: "o", text: "x" }, new: { kind: "unshown", why },
});

it.each([["nested", /repository of its own/, false], ["permission", /no permission/, true], ["oversize", /too large/i, false]] as const)("cho1b_a_unshown_%s_side_says_why_in_plain_words", (why, words, retry) => {
  const value = unshown(why);

  expect(unshownWhy(value)?.words).toMatch(words);
  expect(unshownWhy(value)?.retry).toBe(retry);
  expect(revisionOf(value)).toContain(why);
});

it("cho1a_a_group_read_sends_the_checkout_base_commit_and_old_path", () => {
  const group = { repo: "/r", branch: "b", checkout: "/r/w", base_commit: "abc" };

  expect(compareParams("a", "new.ts", "tree", group, "old.ts")).toEqual({ id: "a", path: "new.ts", group, from: "old.ts" });
  expect(compareParams("a", "new.ts", "tree", group)).toEqual({ id: "a", path: "new.ts", group });
});
