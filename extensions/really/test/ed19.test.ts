import { mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { decide, decision, fake, probability, replay } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import { CALLS, noted } from "../src/calls.ts";
import type { Frame } from "../src/frame.ts";
import { inputHash } from "../src/permission.ts";

const frame: Frame = {
  id: "d1",
  point: "permissionAdvice",
  state: JSON.stringify({
    tool: "Bash",
    input: { command: "rm -rf dist", description: "Clean the build" },
    cwd: "/work/app",
  }),
  questions: [],
};

const asks = decision({
  name: "asks@1",
  questions: { asks: probability("Does it ask?") },
});

const live = fake("stop", () => ({ asks: 0.9 }), {
  latencyMs: 120,
  costUsd: 0.0001,
});

describe("ED19 each live call leaves one row that joins its decide.log line", () => {
  it("ed19_the_input_hash_matches_the_daemons", () => {
    expect(inputHash(frame)).toBe("2c639718e39c6275");
  });

  it("ed19_a_live_call_leaves_a_row_with_its_point_hash_decision_latency_and_cost", async () => {
    const dir = mkdtempSync(join(tmpdir(), "ed19-"));

    await decide(
      noted(live, dir, {
        point: "permissionAdvice",
        input: "2c639718e39c6275",
      }),
      asks,
      { text: "Keep it?" },
    );

    const row = JSON.parse(readFileSync(join(dir, CALLS), "utf8"));

    expect(row).toMatchObject({
      point: "permissionAdvice",
      input: "2c639718e39c6275",
      decision: "asks@1",
      model: "fake/stop",
      latencyMs: 120,
      costUsd: 0.0001,
    });
  });

  it("ed19_a_replayed_answer_leaves_no_row", async () => {
    const dir = mkdtempSync(join(tmpdir(), "ed19-"));

    const model = replay(
      noted(live, dir, { point: "stopJudge" }),
      dir,
      "record",
    );

    await decide(model, asks, { text: "Keep it?" });
    await decide(model, asks, { text: "Keep it?" });

    const rows = readFileSync(join(dir, CALLS), "utf8").trim().split("\n");

    expect(rows).toHaveLength(1);
    expect(readdirSync(dir).sort()).toEqual([CALLS, "fake__stop.jsonl"]);
  });
});
