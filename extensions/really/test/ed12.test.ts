import { fake, type Model } from "@saadshahd/really";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it, vi } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };
import { type Dollar, type Hook, open, register } from "../src/index.ts";
import type { Frame } from "../src/frame.ts";

const KEY = "key-value-never-shown";

const made: string[] = [];

const home = (): string => mkdtempSync(join(tmpdir(), "ed12-"));

const make = (id: string): Model => {
  made.push(id);

  return fake("stop", () => ({ asks: 0.9 }));
};

const frame: Frame = {
  id: "d1",
  point: "stopJudge",
  state: JSON.stringify({ closing: "Keep the cache?" }),
  questions: [
    {
      kind: "yesNo",
      id: "asks",
      ask: "Does the last message ask the user something?",
    },
  ],
};

describe("ED12 the key comes from the model's own variable and its absence is an error", () => {
  it("ed12_the_key_is_read_from_the_models_own_variable", () => {
    const env: NodeJS.ProcessEnv = { OPENROUTER_API_KEY: KEY, HOME: home() };
    open({ model: "openrouter/some-model" }, {}, env, make);
    expect(env.OPENROUTER_API_KEY).toBe(KEY);
    expect(() =>
      open(
        { model: "typesafe/jev-latest" },
        {},
        { OPENROUTER_API_KEY: KEY, HOME: home() },
        make,
      ),
    ).toThrow("set TYPESAFE_API_KEY");
  });

  it("ed12_no_key_answers_an_error", async () => {
    vi.stubEnv("TYPESAFE_API_KEY", undefined);
    let hook: Hook | undefined;

    register((_event, registered) => {
      hook = registered;
    });

    const dollar: Dollar = {
      settings: {
        get: async () => ({ model: "typesafe/jev-latest" }),
        secret: async () => undefined,
      },
    };

    await expect(hook?.(dollar, frame)).rejects.toThrow("set TYPESAFE_API_KEY");
    vi.unstubAllEnvs();
  });

  it("ed12_no_setting_or_log_line_holds_the_key", async () => {
    const env: NodeJS.ProcessEnv = { TYPESAFE_API_KEY: KEY };

    const failure = (() => {
      try {
        open({ model: "cloudflare/clef" }, {}, env, make);

        return "";
      } catch (error) {
        return String(error);
      }
    })();

    expect(failure).toContain("cloudflare/clef");
    expect(failure).not.toContain(KEY);
    expect(JSON.stringify(manifest)).not.toContain(KEY);
    expect(made.join()).not.toContain(KEY);
  });
});
