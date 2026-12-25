import { expect, it } from "vitest";
import type { FileComparison } from "@contracts/agent/FileComparison";
import { copy } from "./copy";
import { compareParams, noticeFor, revisionOf } from "./fileState";

const withheld = (why: "nested" | "permission" | "oversize"): FileComparison => ({
  base: "b", oldPath: "a", newPath: "a", status: "modified",
  old: { kind: "text", revision: "o", text: "x" }, new: { kind: "withheld", why },
});

it.each(["nested", "permission", "oversize"] as const)("cho1b_a_withheld_%s_side_says_why_in_plain_words", why => {
  const value = withheld(why);

  expect(noticeFor({ value, hidden: null, loading: false, slow: false, failed: false, coarse: false, path: "a" })).toBe(copy.withheld[why]);
  expect(revisionOf(value)).toContain(why);
});

it("cho1a_a_group_read_sends_the_checkout_base_commit_and_old_path", () => {
  const group = { repo: "/r", branch: "b", checkout: "/r/w", base_commit: "abc" };

  expect(compareParams("a", "new.ts", "tree", group, "old.ts")).toEqual({ id: "a", path: "new.ts", group, from: "old.ts" });
  expect(compareParams("a", "new.ts", "tree", group)).toEqual({ id: "a", path: "new.ts", group });
});
