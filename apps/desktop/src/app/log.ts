import { writeAppLog } from "./tauri";

const WARN_LEVEL = 4;

const ERROR_LEVEL = 5;

let previous = "";

const send = (level: number, message: string): void => {
  const line = `${level}:${message}`;

  if (line === previous) return;

  previous = line;
  writeAppLog(level, message).catch(() => console.warn(message));
};

/** Where the App log lines go; a webview without the plugin logs to its console. */
export const appLog = {
  write: (message: string): void => send(WARN_LEVEL, message),
};

const causeText = (cause: unknown): string => {
  if (cause instanceof Error) return cause.message;

  if (cause instanceof Object && "message" in cause) {
    return "code" in cause ? `${String(cause.code)} ${String(cause.message)}` : String(cause.message);
  }

  return String(cause);
};

const describe = (what: string, cause: unknown): string => `${what}: ${causeText(cause)}`;

/** U8886a: a failure the code handles, written at warn with its raw cause; U8886d: a run of identical lines writes once. */
export const logFailure = (what: string, cause: unknown): void => {
  appLog.write(describe(what, cause));
};

export const logFailureAs = <T>(what: string, fallback: T) => (cause: unknown): T => {
  logFailure(what, cause);

  return fallback;
};

/** U8886b: a state the code treats as a bug (a broken invariant, a refused contract) is the only line at error. */
export const logBug = (what: string, cause: unknown = ""): void => {
  send(ERROR_LEVEL, cause === "" ? what : describe(what, cause));
};
