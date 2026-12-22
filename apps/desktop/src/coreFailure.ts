import { copy } from "./app/copy";

/** The Daemon's coded answer when the Terminal host fails, in App words: no host name, code or hint. */
const LABELS = {
  core_missing: copy.coreFailure_core_missing,
  unsupported_generation: copy.coreFailure_unsupported_generation,
  core_closed: copy.coreFailure_core_closed,
  core_silent: copy.coreFailure_core_silent,
  core_error: copy.coreFailure_core_error,
  core_protocol: copy.coreFailure_core_protocol,
  core_io: copy.coreFailure_core_io,
  registry_unsaved: copy.coreFailure_registry_unsaved,
} as const;

export type CoreFailureCode = keyof typeof LABELS;

// SAFETY: LABELS is `as const`, so its keys are exactly CoreFailureCode.
export const coreFailureCodes = Object.keys(LABELS) as CoreFailureCode[];

const isCoreFailureCode = (code: string): code is CoreFailureCode => Object.hasOwn(LABELS, code);

export const coreFailureLabel = (code: string): string => (isCoreFailureCode(code) ? LABELS[code] : LABELS.core_error);

/** The Daemon keeps a core failure's code at the start of its message: `core_closed: ...`, or `machine: core_closed: ...`. */
const SEGMENT = /^([^\s:]+): /;

/** A start or Restart failure the Daemon names: `Mode <name> (<id>) Attempt <n> Terminal <address> core code <code>: <cause>`. */
const NAMED = /^(.+?) core code (\S+): /s;

const SUBJECT = /^Mode (.+?) \(\d+\) Attempt (?:\d+|none) Terminal (\S+)$/s;

const namedText = (message: string): string | null => {
  const named = NAMED.exec(message);

  if (named === null) return null;

  const [whole, subject = "", code = ""] = named;
  const place = SUBJECT.exec(subject);
  const agent = place?.[1] ?? "";
  const address = place?.[2] ?? "none";

  if (isCoreFailureCode(code)) return place === null ? LABELS[code] : copy.coreFailure_named(LABELS[code], agent, address);

  if (place === null) return null;

  return copy.coreFailure_cause(coreFailureText(message.slice(whole.length)), agent, address);
};

export const coreFailureText = (message: string): string => {
  const named = namedText(message);

  if (named !== null) return named;

  const first = SEGMENT.exec(message);
  const head = first?.[1];

  if (first === null || head === undefined) return message;

  if (isCoreFailureCode(head)) return LABELS[head];

  const second = SEGMENT.exec(message.slice(first[0].length))?.[1];

  return second !== undefined && isCoreFailureCode(second) ? LABELS[second] : message;
};
