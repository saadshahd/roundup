import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { decide, decision, fake, probability } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import { noted } from "../src/calls.ts";

const asks = decision({
  name: "asks@1",
  questions: { asks: probability("Does it ask?") },
});

const live = fake("stop", () => ({ asks: 0.9 }), {
  latencyMs: 120,
  costUsd: 0.0001,
});

const unwritable = () => {
  const file = join(mkdtempSync(join(tmpdir(), "ed20-")), "blocked");
  writeFileSync(file, "");

  return join(file, "roundup");
};

describe("ED20 a call row that cannot be written leaves the answer standing", () => {
  it("ed20_an_unwritable_calls_folder_still_answers_the_model_answer", async () => {
    const answer = await decide(
      noted(live, unwritable(), { point: "stopJudge" }),
      asks,
      { text: "Keep it?" },
    );

    expect(JSON.stringify(answer)).toContain("0.9");
  });

  it("ed20_an_unwritable_calls_folder_answers_no_error", async () => {
    await expect(
      noted(live, unwritable(), { point: "stopJudge" })(asks, {
        text: "Keep it?",
      }),
    ).resolves.toMatchObject({ model: "fake/stop", latencyMs: 120 });
  });
});
