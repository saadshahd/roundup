import { expect, it } from "vitest";
import { copy as appCopy, refusalWords } from "../app/copy";
import { copy as railCopy } from "../rail/copy";
import { refusalCopy } from "../app/refusalCopy";

const FOLDER_WORDS = /worktree|dirty|\bahead\b|unlanded|\bbranch|prune|\bgit\b|missing|mismatched|detached|unregistered/i;

const strings = <V>(source: Readonly<Record<string, V>>): [string, string][] =>
  Object.entries(source).filter(([, value]) => String(value) === value).map(([key, value]) => [key, String(value)]);

const ADOPT = /^(adopt|gitSlow)/;

it("af8717g_no_app_copy_names_a_folder_or_its_state", () => {
  const named = [...strings(appCopy), ...strings(railCopy), ...strings(refusalWords)].filter(([key]) => !ADOPT.test(key) && !key.startsWith('worktree'));

  expect(named.filter(([, text]) => FOLDER_WORDS.test(text))).toEqual([["copyBranch", "Branch"]]);

  for (const code of ["worktree_missing", "worktree_failed", "no_worktree"]) {
    const found = refusalCopy(`${code}: x`);

    expect(found.text).toBe(refusalWords.folder);
    expect(found.action).toBe("retry");
  }

  for (const gone of ["removeWorktreeLoss", "keepBranch", "discardWork", "worktreeUnavailable", "removeStill", "needsChoice"]) {
    expect(appCopy).not.toHaveProperty(gone);
    expect(railCopy).not.toHaveProperty(gone);
  }
});

it("af8717g_adopt_worktree_keeps_its_label", () => {
  expect(railCopy.adoptWord).toBe("Adopt Worktree");
});
