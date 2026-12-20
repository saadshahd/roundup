import { fake, type Model } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };
import { endpoint, open } from "../src/index.ts";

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

describe("XM18 a gateway address needs no key", () => {
  it("xm18_with_an_address_and_no_key_really_answers", () => {
    const reached: unknown[] = [];

    open(
      { ...settings, gatewayAddress: "https://gateway.example/v1" },
      {},
      (_, reach) => {
        reached.push(reach);

        return make();
      },
    );
    expect(reached).toEqual([{ baseURL: "https://gateway.example/v1" }]);
  });
});

describe("XM19 the gateway settings reach the SDK", () => {
  const env: NodeJS.ProcessEnv = {
    SHELL: "/bin/zsh",
    ROUNDUP_SECRET_HEADERS: JSON.stringify({ "X-Team": "team-value" }),
  };

  it("xm19_the_settings_reach_the_token_helper", () => {
    expect(
      endpoint(
        {
          gatewayAddress: "https://gateway.example/v1",
          tokenCommand: "gateway-login --print-token",
          tokenLifetime: 10,
        },
        env,
      ),
    ).toEqual({
      baseURL: "https://gateway.example/v1",
      headers: { "X-Team": "team-value" },
      tokenHelper: {
        command: "/bin/zsh",
        args: ["-lc", "gateway-login --print-token"],
        lifetimeMs: 600_000,
        header: "Authorization",
        prefix: "Bearer ",
      },
    });
  });

  it("xm19_another_token_header_gets_the_raw_token", () => {
    const helper = endpoint(
      { tokenCommand: "gateway-login", tokenHeader: "X-Gateway-Token" },
      {},
    ).tokenHelper;

    expect(helper).toMatchObject({
      command: "/bin/sh",
      header: "X-Gateway-Token",
      prefix: "",
      lifetimeMs: 300_000,
    });
  });

  it("xm19_with_no_command_no_helper_runs", () => {
    expect(endpoint({}, {})).toEqual({});
  });
});
