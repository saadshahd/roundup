import { expect, it } from "vitest";
import { failureDetails, refusalCopy } from "./refusalCopy";

it("fc12364a_every_folder_refusal_path_passes_its_details", () => {
  for (const code of ["worktree_failed", "remote_unreachable"]) {
    expect(failureDetails(new Error(`${code}: the cause`))).toBe("the cause");
    expect(refusalCopy(`${code}: the cause`).details).toBe("the cause");
  }

  for (const code of ["worktree_missing", "no_worktree", "worktree_gone"]) expect(failureDetails(new Error(`${code}: x`))).toBeNull();
});
