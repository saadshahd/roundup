import { copy } from "./copy";

export type MachineAction = "add" | "remove" | "update" | "list";

const sentences = new Map<string, (name: string) => string>(Object.entries(copy.machineFailures));

export const kindOf = (message: string): string => /^([a-z][a-z_]*): /.exec(message)?.[1] ?? "";

export const machineFailure = (error: Error, action: MachineAction, name = ""): string => {
  const sentence = sentences.get(kindOf(error.message));

  if (sentence !== undefined) return sentence(name === "" ? copy.thatMachine : name);

  return copy.machineActionFailed[action](name);
};

export const installFailure = (error: Error, host: string): string => {
  const kind = kindOf(error.message);

  if (kind === "not_on_path") return copy.coreNotOnPath(host);

  const cause = kind === "install_failed" ? error.message.slice(kind.length + 2).trim() : "";

  return copy.installCoreFailed(host, cause.includes("{") ? "" : cause);
};

const coreGoneKinds: ReadonlySet<string> = new Set(["core_missing", "core_too_old"]);

export const coreGone = (error: Error): boolean => coreGoneKinds.has(kindOf(error.message));

export const coreMissing = (error: Error): boolean => kindOf(error.message) === "hc_missing";
