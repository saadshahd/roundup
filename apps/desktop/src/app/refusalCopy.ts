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

/** G16: the one function from a Daemon refusal to App copy; a code or field list never shows, every code about an Agent's folder reads as one line, and an unknown code reads as the generic line. */
export const refusalCopy = (message: string): RefusalCopy => {
  const found = CODE.exec(message);
  const rule = RULES.get(found?.[1] ?? "");

  if (found === null || rule === undefined) return GENERIC;
  const rest = found[2] ?? "";

  return { text: rule.text, action: rule.action, details: rule.keepsDetails === true && rest !== "" ? rest : null };
};

/** G16: the headline of `error`: plain words for a coded refusal, the message otherwise; the Daemon's cause stays in `failureDetails`. */
export const plainFailure = (error: Error): string => CODED.test(error.message) ? refusalCopy(error.message).text : error.message;

/** G16: the Daemon's cause for a coded refusal that keeps one, for a surface that draws it as a closed Details disclosure. */
export const failureDetails = (error: Error): string | null => CODED.test(error.message) ? refusalCopy(error.message).details : null;

const FILE_WORDS = new Map([["file_missing", refusalWords.fileMissing], ["unsafe_path", refusalWords.fileUnsafe]]);

/** U10197a: the plain reason a file read was refused, or null for any other refusal. */
export const fileReadWhy = (message: string): string | null => FILE_WORDS.get(/^[a-z]+(_[a-z]+)+/.exec(message)?.[0] ?? "") ?? null;
