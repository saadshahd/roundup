import { model, type Model } from "@saadshahd/really";
import type { Answer, Frame } from "./frame.ts";
import { answerPermission } from "./permission.ts";
import { answerStop } from "./stop.ts";

/** The variable `@saadshahd/really` reads each vendor's key from. */
const vendorKeys = new Map([
  ["typesafe", "TYPESAFE_API_KEY"],
  ["openrouter", "OPENROUTER_API_KEY"],
  ["openai", "OPENAI_API_KEY"],
]);

export interface Settings {
  readonly model?: unknown;
  readonly keyVariable?: unknown;
}

/**
 * ED12: the model the settings name, its key read from the variable they name. The value stays
 * in this process's environment: no setting, answer or log line holds it.
 */
export const open = (
  settings: Settings,
  env: NodeJS.ProcessEnv = process.env,
  make: (id: string) => Model = model,
): Model => {
  const id = String(settings.model);
  const keyVariable = String(settings.keyVariable);
  const vendorKey = vendorKeys.get(id.split("/")[0] ?? "");

  if (vendorKey === undefined)
    throw new Error(
      `model ${id}: use a typesafe/, openrouter/ or openai/ model`,
    );

  const key = env[keyVariable];

  if (key === undefined || key === "")
    throw new Error(`set ${keyVariable} to the key of ${id}`);

  env[vendorKey] = key;

  return make(id);
};

export type Dollar = {
  readonly settings: { readonly get: () => Promise<Settings> };
};

export type Hook = (dollar: Dollar, frame: Frame) => Promise<Answer[]>;

/** The decision points this Extension answers, each by the function that answers its frame. */
const answers = new Map([
  ["stopJudge", answerStop],
  ["permissionAdvice", answerPermission],
]);

export function register(on: (event: "decide", hook: Hook) => void): void {
  on("decide", async ($, frame) => {
    const answer = answers.get(frame.point);

    if (answer === undefined)
      throw new Error(
        `this Extension answers ${[...answers.keys()].join(" and ")}, not ${frame.point}`,
      );

    return answer(open(await $.settings.get()), frame);
  });
}
