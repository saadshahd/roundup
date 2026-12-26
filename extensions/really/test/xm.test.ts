import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fake, type Model } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };
import { endpoint, open } from "../src/index.ts";

const make = (): Model => fake("stop", () => ({ asks: 0.9 }));

const settings = { model: "typesafe/jev-latest" };

const HOME = mkdtempSync(join(tmpdir(), "xm-"));

describe("XM7 the model's variable stays as the fallback", () => {
  it("xm7_with_no_secret_the_models_variable_still_answers", () => {
    const env: NodeJS.ProcessEnv = { TYPESAFE_API_KEY: "from-variable", HOME };
    expect(() => open(settings, {}, env, make)).not.toThrow();
  });

  it("xm7_a_secret_is_used_before_the_variable", () => {
    const env: NodeJS.ProcessEnv = { TYPESAFE_API_KEY: "from-variable", HOME };
    expect(endpoint(settings, { apiKey: "from-secret" }, env).apiKey).toBe(
      "from-secret",
    );
  });

  it("xm7_with_neither_the_answer_is_add_key", () => {
    expect(() => open(settings, {}, { HOME }, make)).toThrow("Add key");
  });
});

describe("XM13 the switch and a key leave really acting", () => {
  it("xm13_switch_and_key_leave_really_acting", () => {
    const named = (name: string) =>
      manifest.settings.find((declared) => declared.name === name);

    expect(named("apiKey")).toMatchObject({ type: "secret" });
    expect(() =>
      open(settings, { apiKey: "saved" }, { HOME }, make),
    ).not.toThrow();
  });
});

describe("XM18 a gateway address needs no key", () => {
  it("xm18_with_an_address_and_no_key_really_answers", () => {
    const reached: unknown[] = [];

    open(
      { ...settings, gatewayAddress: "https://gateway.example/v1" },
      {},
      { HOME },
      (_, reach) => {
        reached.push(reach);

        return make();
      },
    );
    expect(reached).toEqual([{ baseURL: "https://gateway.example/v1" }]);
  });
});

describe("XM19 the gateway settings reach the SDK", () => {
  const env: NodeJS.ProcessEnv = { SHELL: "/bin/zsh" };

  it("xm19_the_settings_reach_the_token_helper", () => {
    expect(
      endpoint(
        {
          gatewayAddress: "https://gateway.example/v1",
          tokenCommand: "gateway-login --print-token",
          tokenLifetime: 10,
        },
        { headers: { "X-Team": "team-value" } },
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
    expect(endpoint({}, {}, {})).toEqual({});
  });
});

describe("XM31 whether an answer error can be fixed is typed", () => {
  const caught = (run: () => void): Error | undefined => {
    try {
      run();
    } catch (error) {
      return error instanceof Error ? error : undefined;
    }

    return undefined;
  };

  it("xm31_a_missing_key_or_refused_model_answers_fixable", () => {
    const missing = caught(() => open(settings, {}, { HOME }, make));
    const refused = caught(() => open({ model: "cloudflare/clef" }, {}, { HOME }, make));

    expect(missing).toMatchObject({ fixable: true });
    expect(refused).toMatchObject({ fixable: true });
  });

  it("xm31_a_provider_error_answers_unfixable", () => {
    const failing = caught(() =>
      open(settings, {}, { TYPESAFE_API_KEY: "k", HOME }, () => {
        throw new Error("provider down");
      }),
    );

    expect(failing).not.toMatchObject({ fixable: true });
  });
});
