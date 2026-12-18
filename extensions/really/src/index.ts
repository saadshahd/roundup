import { homedir } from "node:os";
import { join } from "node:path";
import { model, replay, type Model } from "@saadshahd/really";
import type { Answer, Frame } from "./frame.ts";
import { answerPermission } from "./permission.ts";
import { answerStop } from "./stop.ts";

const vendorKeys = new Map([
  ["typesafe", "TYPESAFE_API_KEY"],
  ["openrouter", "OPENROUTER_API_KEY"],
  ["openai", "OPENAI_API_KEY"],
]);

export interface Settings {
  readonly model?: unknown;
  readonly keyVariable?: unknown;
  readonly recordings?: unknown;
}

const folder = (path: string, home: string) =>
  path.startsWith("~/") ? join(home, path.slice(2)) : path;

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
  const recordings = String(settings.recordings ?? "").trim();

  return recordings === ""
    ? make(id)
    : replay(make(id), folder(recordings, env.HOME ?? homedir()), "record");
};

export type Dollar = {
  readonly settings: { readonly get: () => Promise<Settings> };
};

export type Hook = (dollar: Dollar, frame: Frame) => Promise<Answer[]>;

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
