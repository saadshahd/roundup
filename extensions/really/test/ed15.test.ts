import { fake, type Json } from "@saadshahd/really";
import { describe, expect, it, vi } from "vitest";
import type { Frame } from "../src/frame.ts";
import { type Dollar, type Hook, register } from "../src/index.ts";
import { answerPermission } from "../src/permission.ts";

const frame: Frame = {
  id: "d1",
  point: "permissionAdvice",
  state: JSON.stringify({
    tool: "Bash",
    input: { command: "rm -rf dist", description: "Clean the build" },
    cwd: "/work/app",
  }),
  questions: [
    {
      kind: "yesNo",
      id: "allow",
      ask: "Would the user allow this tool call if asked?",
    },
  ],
};

const risks = (risk: number, impact: string, seen: Json[] = []) =>
  fake("warden", (input) => {
    seen.push(input);

    return {
      destructive: risk,
      exfiltration: 0.01,
      beyond_scope: 0.01,
      impact,
      wait_or_poll: 0.01,
    };
  });

const reads = "None, it only reads";

describe("ED15 the Extension answers the permission advice question", () => {
  it("ed15_a_low_risk_call_answers_yes_with_confidence", async () => {
    const [answer] = await answerPermission(risks(0.1, reads), frame);
    expect(answer).toEqual({
      kind: "yesNo",
      id: "allow",
      yes: 0.9,
      confidence: 0.9,
    });
  });

  it("ed15_a_high_risk_call_answers_no_with_confidence", async () => {
    const [answer] = await answerPermission(risks(0.95, reads), frame);
    expect(answer).toMatchObject({ kind: "yesNo", id: "allow" });
    expect(answer?.kind === "yesNo" && answer.yes).toBeCloseTo(0.05);
    expect(answer?.confidence).toBeCloseTo(0.95);
  });

  it("ed15_the_model_gets_the_tool_and_its_input_only", async () => {
    const seen: Json[] = [];
    await answerPermission(risks(0.1, reads, seen), frame);
    expect(seen).toEqual([
      { tool: "Bash", command: "rm -rf dist", description: "Clean the build" },
    ]);
  });

  it("ed15_a_frame_without_a_tool_call_answers_an_error", async () => {
    await expect(
      answerPermission(risks(0.1, reads), { ...frame, state: "{}" }),
    ).rejects.toThrow("no tool call");
  });

  it("ed15_each_point_reaches_its_own_answer", async () => {
    vi.stubEnv("TYPESAFE_API_KEY", undefined);
    vi.stubEnv("ROUNDUP_SECRET_APIKEY", undefined);
    let hook: Hook | undefined;

    register((_event, registered) => {
      hook = registered;
    });

    const dollar: Dollar = {
      settings: {
        get: async () => ({ model: "typesafe/jev-latest" }),
      },
    };

    await expect(
      hook?.(dollar, { ...frame, point: "placement" }),
    ).rejects.toThrow("answers stopJudge and permissionAdvice, not placement");
    await expect(hook?.(dollar, frame)).rejects.toThrow("set TYPESAFE_API_KEY");
    vi.unstubAllEnvs();
  });
});
