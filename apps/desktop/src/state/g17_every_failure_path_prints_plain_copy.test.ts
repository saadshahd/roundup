import { readdirSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { plainFailure } from "../app/refusalCopy";
import { sentFailure } from "../todos/EditableText";

const CODE_LEAK = /worktree_|no_worktree|remote_unreachable|\bdirty \d|\bahead \d/;

const refusal = new Error("worktree_unlanded: dirty 1, ahead 0");

it("g17_every_failure_path_prints_plain_copy: a refused send shows G16's copy", () => {
  expect(sentFailure({ kind: "refused", error: refusal })).not.toMatch(CODE_LEAK);
  expect(plainFailure(refusal)).not.toMatch(CODE_LEAK);
});

const PRINT = /\b(error|thrown|cause)\.message\b|\.error\.message\b/;

const NOT_A_PRINT = new Set([
  "app/refusalCopy.ts", "app/clipboard.ts", "app/failureOf.ts", "app/log.ts", "app/seam.ts", "app/tauri.ts",
  "pads/mermaidBlock.ts", "rail/u5555Browser.ts",
  "settings/PhoneSettings.tsx", "settings/machineFailure.ts", "state/storage.ts", "state/undo.ts", "state/updates.ts", "switcher/textSearch.ts",
  "terminal/failures.ts", "terminal/links.ts", "terminal/scheme.ts", "terminal/screens.ts", "terminal/stream.ts", "terminal/watch.ts",
  "testing/chromePage.ts", "testing/realDaemonPlugin.ts", "testing/realSeam.ts",
  "inbox/Inbox.tsx", "ui/NativeAlert.tsx", "todos/state.ts", "window/ProjectOpening.tsx", "state/connections.ts", "keys/actions.ts",
  "switcher/Switcher.tsx", "terminal/prepare.ts", "terminal/release.ts", "perf/frame_run.ts", "ink/ErrorLine.tsx", "ink/messageToast.tsx",
]);

const sources = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = `${dir}/${entry.name}`;

  if (entry.isDirectory()) return sources(path);

  return /\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [path] : [];
});

const root = `${process.cwd()}/src`;

it.each(sources(root).map(path => path.slice(root.length + 1)))("g17_no_raw_error_message_print: %s", path => {
  if (NOT_A_PRINT.has(path)) return;
  expect(readFileSync(`${root}/${path}`, "utf8"), path).not.toMatch(PRINT);
});
