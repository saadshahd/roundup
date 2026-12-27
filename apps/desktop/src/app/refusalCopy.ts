import { refusalWords } from "./copy";

export type RefusalAction = "retry" | "retry-when-remote-answers" | "remove";

export type RefusalCopy = { text: string; action: RefusalAction; details: string | null };

const CODE = /^(worktree_missing|worktree_gone|worktree_failed|no_worktree|remote_unreachable)\b[:\s]*(.*)$/s;

const CODED = /^[a-z]+(_[a-z]+)+(:|\s|$)/;

const GENERIC: RefusalCopy = { text: refusalWords.generic, action: "retry", details: null };

type Rule = { text: string; action: RefusalAction; keepsDetails?: true };

const folder: Rule = { text: refusalWords.folder, action: "retry" };

const RULES = new Map<string, Rule>(Object.entries({
  worktree_missing: folder,
  worktree_gone: { text: refusalWords.gone, action: "remove" },
  worktree_failed: { ...folder, keepsDetails: true },
  no_worktree: folder,
  remote_unreachable: { text: refusalWords.unreachable, action: "retry-when-remote-answers", keepsDetails: true },
} satisfies Record<string, Rule>));

export const refusalCopy = (message: string): RefusalCopy => {
  const found = CODE.exec(message);
  const rule = RULES.get(found?.[1] ?? "");

  if (found === null || rule === undefined) return GENERIC;
  const rest = found[2] ?? "";

  return { text: rule.text, action: rule.action, details: rule.keepsDetails === true && rest !== "" ? rest : null };
};

export const plainFailure = (error: Error): string => CODED.test(error.message) ? refusalCopy(error.message).text : error.message;

export const failureDetails = (error: Error): string | null => CODED.test(error.message) ? refusalCopy(error.message).details : null;

export type FileWhy = { words: string; retry: boolean; settled: boolean };

const FILE_WORDS = new Map<string, FileWhy>([
  ["file_missing", { words: refusalWords.fileMissing, retry: true, settled: true }],
  ["unsafe_path", { words: refusalWords.fileUnsafe, retry: true, settled: true }],
  ["too_large", { words: refusalWords.fileTooLarge, retry: false, settled: true }],
  ["no_permission", { words: refusalWords.fileNoPermission, retry: true, settled: true }],
  ["nested_repository", { words: refusalWords.fileNested, retry: false, settled: true }],
]);

const SLOW = /Git deadline exceeded|git ran past its/;

export const fileReadWhy = (message: string, folder: string): FileWhy | null => {
  const code = /^[a-z]+(_[a-z]+)+/.exec(message)?.[0] ?? "";

  if (code === "worktree_missing") return { words: folder, retry: true, settled: true };

  if (code === "worktree_failed" && SLOW.test(message)) return { words: refusalWords.gitSlow, retry: true, settled: false };

  return FILE_WORDS.get(code) ?? null;
};

export const readMayRepeat = (error: Error): boolean => fileReadWhy(error.message, "")?.settled !== true;
