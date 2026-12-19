import { describe, expect, it } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };

const setting = (name: string) =>
  manifest.settings.find((declared) => declared.name === name);

describe("ED16 the manifest declares every setting the Extension reads, each point off", () => {
  it("ed16_each_point_the_extension_answers_has_a_shadow_toggle_off_by_default", () => {
    for (const name of ["stopJudgeShadow", "permissionAdviceShadow"])
      expect(setting(name)).toMatchObject({ type: "bool", default: false });
    expect(setting("stopJudge")).toMatchObject({
      type: "bool",
      default: false,
    });
  });

  it("ed16_permission_advice_has_no_on_toggle", () => {
    expect(setting("permissionAdvice")).toBeUndefined();
  });

  it("ed16_the_model_and_key_variable_have_defaults", () => {
    expect(setting("model")).toMatchObject({
      type: "text",
      default: "typesafe/jev-latest",
    });
    expect(setting("keyVariable")).toMatchObject({
      type: "text",
      default: "TYPESAFE_API_KEY",
    });
  });
});
