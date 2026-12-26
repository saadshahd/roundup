import type { AppSeam } from "../app/seam";
import { homesOf, resolveBareDomainUrl } from "./links";
import type { Printed } from "./links";

export const ANSWER_KEPT_MS = 5000;

const HOST_DOT = /^[^/?#]*\./;

type PathPrinted = Extract<Printed, { kind: "path" }>;

export type PathCheck = {
  kept(printed: PathPrinted, bases: readonly string[]): boolean | undefined;
  ask(printed: PathPrinted, bases: readonly string[]): Promise<boolean>;
};

export const createPathCheck = (pathHome: AppSeam["pathHome"]): PathCheck => {
  const answers = new Map<string, { exists: boolean; at: number }>();
  const asking = new Map<string, Promise<boolean>>();

  const keyOf = (printed: PathPrinted, bases: readonly string[]) => `${printed.line === null ? "" : "line:"}${homesOf(printed.path, bases).join("\n")}`;

  const kept = (printed: PathPrinted, bases: readonly string[]) => {
    const answer = answers.get(keyOf(printed, bases));

    return answer && performance.now() - answer.at < ANSWER_KEPT_MS ? answer.exists : undefined;
  };

  const ask = (printed: PathPrinted, bases: readonly string[]) => {
    const key = keyOf(printed, bases);
    const known = kept(printed, bases);

    if (known !== undefined) return Promise.resolve(known);

    const running = asking.get(key);

    if (running) return running;

    const call = (async () => {
      try {
        const exists = await pathHome(homesOf(printed.path, bases)) !== null || (HOST_DOT.test(printed.path) && await resolveBareDomainUrl(printed.path, printed.line) !== null);
        answers.set(key, { exists, at: performance.now() });

        return exists;
      } catch {
        return true;
      }
    })().finally(() => asking.delete(key));

    asking.set(key, call);

    return call;
  };

  return { kept, ask };
};

const checks = new WeakMap<AppSeam, PathCheck>();

export const pathCheckFor = (app: AppSeam): PathCheck => {
  let check = checks.get(app);

  if (!check) {
    check = createPathCheck(homes => app.pathHome(homes));
    checks.set(app, check);
  }

  return check;
};
