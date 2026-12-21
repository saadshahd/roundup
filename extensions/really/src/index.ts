import { accessSync, constants, mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { model, replay, type Endpoint, type Model } from "@saadshahd/really";
import type { Answer, Frame } from "./frame.ts";
import { noted } from "./calls.ts";
import { answerPermission, inputHash } from "./permission.ts";
import { answerStop } from "./stop.ts";

const vendorKeys = new Map([
  ["typesafe", "TYPESAFE_API_KEY"],
  ["openrouter", "OPENROUTER_API_KEY"],
  ["openai", "OPENAI_API_KEY"],
]);

export interface Settings {
  readonly model?: unknown;
  readonly gatewayAddress?: string;
  readonly tokenCommand?: string;
  readonly tokenLifetime?: number;
  readonly tokenHeader?: string;
}

export const callsFolder = (env: NodeJS.ProcessEnv): string =>
  join(env.HOME ?? homedir(), ".really", "roundup");

export const recordingsFolder = (env: NodeJS.ProcessEnv): string =>
  join(callsFolder(env), "recordings");

const writable = (dir: string): boolean => {
  try {
    mkdirSync(dir, { recursive: true });
    accessSync(dir, constants.W_OK);

    return true;
  } catch {
    return false;
  }
};

export const endpoint = (
  settings: Settings,
  env: NodeJS.ProcessEnv,
): Endpoint => {
  const baseURL = settings.gatewayAddress?.trim() || undefined;
  const command = settings.tokenCommand?.trim() ?? "";
  const header = settings.tokenHeader?.trim() || "Authorization";

  const headers: Record<string, string> = JSON.parse(
    env.ROUNDUP_SECRET_HEADERS || "{}",
  );

  const tokenHelper = {
    command: env.SHELL || "/bin/sh",
    args: ["-lc", command],
    lifetimeMs: (settings.tokenLifetime ?? 5) * 60_000,
    header,
    prefix: header.toLowerCase() === "authorization" ? "Bearer " : "",
  };

  return {
    baseURL,
    headers: Object.keys(headers).length === 0 ? undefined : headers,
    tokenHelper: command === "" ? undefined : tokenHelper,
  };
};

export const open = (
  settings: Settings,
  env: NodeJS.ProcessEnv = process.env,
  make: (id: string, endpoint: Endpoint) => Model = model,
): Model => {
  const id = String(settings.model);
  const vendorKey = vendorKeys.get(id.split("/")[0] ?? "");

  if (vendorKey === undefined)
    throw new Error(
      `model ${id}: use a ${[...vendorKeys.keys()].join("/, ")}/ model`,
    );

  const key = env.ROUNDUP_SECRET_APIKEY || env[vendorKey];
  const reach = endpoint(settings, env);

  if (key === undefined || key === "") {
    if (reach.baseURL === undefined)
      throw new Error(
        `Needs a key: save one in Settings, or set ${vendorKey} to the key of ${id}`,
      );
  } else env[vendorKey] = key;

  const live = make(id, reach);
  const dir = recordingsFolder(env);

  return writable(dir) ? replay(live, dir, "record") : live;
};

export type Dollar = {
  readonly settings: { readonly get: () => Promise<Settings> };
};

export type Hook = (dollar: Dollar, frame: Frame) => Promise<Answer[]>;

const answers = new Map([
  ["stopJudge", { answer: answerStop, input: () => undefined }],
  ["permissionAdvice", { answer: answerPermission, input: inputHash }],
]);

export function register(on: (event: "decide", hook: Hook) => void): void {
  on("decide", async ($, frame) => {
    const point = answers.get(frame.point);

    if (point === undefined)
      throw new Error(
        `this Extension answers ${[...answers.keys()].join(" and ")}, not ${frame.point}`,
      );

    const settings = await $.settings.get();

    const make = (id: string, reach: Endpoint) =>
      noted(model(id, reach), callsFolder(process.env), {
        point: frame.point,
        input: point.input(frame),
      });

    return point.answer(open(settings, process.env, make), frame);
  });
}
