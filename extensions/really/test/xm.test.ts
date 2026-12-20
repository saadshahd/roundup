import { fake, type Model } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };
import { open } from "../src/index.ts";

const make = (): Model => fake("stop", () => ({ asks: 0.9 }));

const settings = { model: "typesafe/jev-latest", keyVariable: "MY_KEY" };

describe("XM7 the variable stays as the fallback", () => {
  it("xm7_with_no_secret_the_named_variable_still_answers", () => {
    const env: NodeJS.ProcessEnv = { MY_KEY: "from-variable" };
    open(settings, env, make);
    expect(env.TYPESAFE_API_KEY).toBe("from-variable");
  });

  it("xm7_a_secret_is_used_before_the_variable", () => {
    const env: NodeJS.ProcessEnv = {
      MY_KEY: "from-variable",
      ROUNDUP_SECRET_APIKEY: "from-secret",
    };

    open(settings, env, make);
    expect(env.TYPESAFE_API_KEY).toBe("from-secret");
  });

  it("xm7_with_neither_the_row_shows_needs_a_key", () => {
    expect(() => open(settings, {}, make)).toThrow("Needs a key");
  });
});

describe("XM13 the switch and a key leave really answering in shadow", () => {
  it("xm13_switch_and_key_leave_really_answering_in_shadow", () => {
    const named = (name: string) =>
      manifest.settings.find((declared) => declared.name === name);

    expect(named("stopJudgeShadow")).toMatchObject({ default: true });
    expect(named("permissionAdviceShadow")).toMatchObject({ default: true });
    expect(named("stopJudge")).toMatchObject({ default: false });
    expect(named("apiKey")).toMatchObject({ type: "secret" });
    const env: NodeJS.ProcessEnv = { ROUNDUP_SECRET_APIKEY: "saved" };
    open({ model: "typesafe/jev-latest", keyVariable: "TYPESAFE_API_KEY" }, env, make);
    expect(env.TYPESAFE_API_KEY).toBe("saved");
  });
});
