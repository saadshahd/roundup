import { fake, type Model } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };
import { type Dollar, type Hook, open, register } from "../src/index.ts";
import type { Frame } from "../src/frame.ts";

const KEY = "key-value-never-shown";

const made: string[] = [];

const make = (id: string): Model => {
  made.push(id);

  return fake("stop", () => ({ asks: 0.9 }));
};

const frame: Frame = {
  id: "d1",
  point: "stopJudge",
  state: "{}",
  questions: [
    {
      kind: "yesNo",
      id: "asks",
      ask: "Does the last message ask the user something?",
    },
  ],
};

describe("ED12 the key comes from the named variable and its absence is an error", () => {
  it("ed12_the_key_is_read_from_the_named_variable_only", () => {
    const env: NodeJS.ProcessEnv = { MY_KEY: KEY };
    open({ model: "typesafe/jev-latest", keyVariable: "MY_KEY" }, env, make);
    expect(env.TYPESAFE_API_KEY).toBe(KEY);
    expect(() =>
      open(
        { model: "typesafe/jev-latest", keyVariable: "OTHER_KEY" },
        { TYPESAFE_API_KEY: KEY },
        make,
      ),
    ).toThrow("set OTHER_KEY");
  });

  it("ed12_no_key_answers_an_error", async () => {
    let hook: Hook | undefined;

    register((_event, registered) => {
      hook = registered;
    });

    const dollar: Dollar = {
      settings: {
        get: async () => ({
          model: "typesafe/jev-latest",
          keyVariable: "ROUNDUP_ED12_UNSET",
        }),
      },
    };

    await expect(hook?.(dollar, frame)).rejects.toThrow(
      "set ROUNDUP_ED12_UNSET",
    );
  });

  it("ed12_no_setting_or_log_line_holds_the_key", async () => {
    const env: NodeJS.ProcessEnv = { MY_KEY: KEY };

    const failure = (() => {
      try {
        open({ model: "cloudflare/clef", keyVariable: "MY_KEY" }, env, make);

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
