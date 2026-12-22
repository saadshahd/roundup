import { mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { decide, decision, fake, probability } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import { callsFolder, open } from "../src/index.ts";

const asks = decision({
  name: "asks@1",
  questions: { asks: probability("Does it ask?") },
});

const make = () =>
  fake("stop", () => ({ asks: 0.9 }), { latencyMs: 120, costUsd: 0.0001 });

const env = (home: string): NodeJS.ProcessEnv => ({
  TYPESAFE_API_KEY: "k",
  HOME: home,
});

describe("ED18 each answer is kept in a fixed folder really owns", () => {
  it("ed18_an_answer_joins_the_fixed_folder_with_its_latency_and_cost", async () => {
    const home = mkdtempSync(join(tmpdir(), "ed18-"));
    const model = open({ model: "typesafe/jev-latest" }, {}, env(home), make);

    await decide(model, asks, { text: "Keep it?" });
    const dir = join(home, ".really", "roundup", "recordings");
    const [recording] = readdirSync(dir);
    const line = readFileSync(join(dir, recording ?? ""), "utf8");
    expect(line).toContain('"latencyMs":120');
    expect(line).toContain('"costUsd":0.0001');
    expect(line).not.toContain('"k"');
  });

  it("ed18_an_unwritable_folder_still_answers_live", async () => {
    const blocked = join(mkdtempSync(join(tmpdir(), "ed18-")), "blocked");
    writeFileSync(blocked, "");
    const model = open({ model: "typesafe/jev-latest" }, {}, env(blocked), make);

    await expect(
      decide(model, asks, { text: "Keep it?" }),
    ).resolves.toBeDefined();
  });

  it("ed18_calls_are_kept_outside_roundup", () => {
    expect(callsFolder({ HOME: "/home/u" })).toBe("/home/u/.really/roundup");
  });
});
