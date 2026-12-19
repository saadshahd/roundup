import { mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { decide, decision, fake, probability } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };
import { callsFolder, open } from "../src/index.ts";

const asks = decision({
  name: "asks@1",
  questions: { asks: probability("Does it ask?") },
});

const make = () =>
  fake("stop", () => ({ asks: 0.9 }), { latencyMs: 120, costUsd: 0.0001 });

const env = (home: string): NodeJS.ProcessEnv => ({ MY_KEY: "k", HOME: home });

describe("ED18 each answer is kept in a folder really owns", () => {
  it("ed18_an_answer_joins_the_named_folder_with_its_latency_and_cost", async () => {
    const home = mkdtempSync(join(tmpdir(), "ed18-"));

    const model = open(
      {
        model: "typesafe/jev-latest",
        keyVariable: "MY_KEY",
        recordings: "~/.really/roundup",
      },
      env(home),
      make,
    );

    await decide(model, asks, { text: "Keep it?" });
    const dir = join(home, ".really", "roundup");
    const [recording] = readdirSync(dir);
    const line = readFileSync(join(dir, recording ?? ""), "utf8");
    expect(line).toContain('"latencyMs":120');
    expect(line).toContain('"costUsd":0.0001');
    expect(line).not.toContain("MY_KEY");
  });

  it("ed18_an_empty_folder_setting_keeps_nothing", async () => {
    const home = mkdtempSync(join(tmpdir(), "ed18-"));

    const model = open(
      { model: "typesafe/jev-latest", keyVariable: "MY_KEY", recordings: "" },
      env(home),
      make,
    );

    await decide(model, asks, { text: "Keep it?" });
    expect(readdirSync(home)).toEqual([]);
  });

  it("ed18_recording_is_off_by_default", () => {
    expect(
      manifest.settings.find((s) => s.name === "recordings"),
    ).toMatchObject({ type: "text", default: "" });
  });

  it("ed18_calls_are_kept_outside_roundup_with_recording_off", () => {
    expect(callsFolder({ HOME: "/home/u" })).toBe("/home/u/.really/roundup");
  });
});
