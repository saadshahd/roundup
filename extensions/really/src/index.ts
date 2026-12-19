import { model, type Model } from "@saadshahd/really";
import { answerStop, type Answer, type Frame } from "./stop.ts";

const vendorKeys = new Map([
  ["typesafe", "TYPESAFE_API_KEY"],
  ["openrouter", "OPENROUTER_API_KEY"],
  ["openai", "OPENAI_API_KEY"],
]);

export interface Settings {
  readonly model?: unknown;
  readonly keyVariable?: unknown;
}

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

export function register(on: (event: "decide", hook: Hook) => void): void {
  on("decide", async ($, frame) =>
    answerStop(open(await $.settings.get()), frame),
  );
}
