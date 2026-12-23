import { fake, type Json } from "@saadshahd/really";
import { describe, expect, it } from "vitest";
import type { Frame } from "../src/frame.ts";
import { answerStop } from "../src/stop.ts";

const closing = "Keep it? Or drop it? Let me know.";

const frame = (options: string[]): Frame => ({
  id: "d1",
  point: "stopJudge",
  state: JSON.stringify({
    hookEvent: "Stop",
    tool: "Bash",
    backgroundWork: true,
    closing,
  }),
  questions: [
    {
      kind: "yesNo",
      id: "asks",
      ask: "Does the last message ask the user something?",
    },
    {
      kind: "choice",
      id: "question",
      ask: "Which question sentence asks the user?",
      options,
    },
  ],
});

const scoring = (p: number, seen: Json[] = []) =>
  fake("stop", (input) => {
    seen.push(input);

    return { asks: p };
  });

describe("ED11 the Extension answers the stop question with a gated decision", () => {
  it("ed11_a_confident_ask_answers_yes_with_confidence", async () => {
    const answers = await answerStop(
      scoring(0.93),
      frame(["1. Keep the cache?", "2. Or drop it?"]),
    );

    expect(answers).toEqual([
      { kind: "yesNo", id: "asks", yes: 0.93, confidence: 0.93 },
      {
        kind: "choice",
        id: "question",
        probabilities: { "1. Keep the cache?": 0.5, "2. Or drop it?": 0.5 },
        confidence: 0,
      },
    ]);
  });

  it("ed11_a_confident_report_answers_no_with_confidence", async () => {
    const [yesNo] = await answerStop(
      scoring(0.04),
      frame(["1. Why did it fail?"]),
    );

    expect(yesNo).toEqual({
      kind: "yesNo",
      id: "asks",
      yes: 0.04,
      confidence: 0.04,
    });
  });

  it("ed11b_a_middle_band_gate_answers_decided_with_its_confidence", async () => {
    const [yesNo] = await answerStop(
      scoring(0.25),
      frame(["1. Keep the cache?"]),
    );

    expect(yesNo).toEqual({
      kind: "yesNo",
      id: "asks",
      yes: 0.25,
      confidence: 0.25,
    });
  });

  it("ed11_the_model_gets_the_closing_paragraph", async () => {
    const seen: Json[] = [];
    await answerStop(
      scoring(0.9, seen),
      frame(["1. Keep it?", "2. Or drop it?"]),
    );
    expect(seen).toEqual([{ text: closing }]);
  });

  it("ed11_a_stop_with_no_question_sentence_is_answered", async () => {
    const { questions, ...rest } = frame([]);

    const answers = await answerStop(scoring(0.91), {
      ...rest,
      questions: questions.slice(0, 1),
    });

    expect(answers).toEqual([
      { kind: "yesNo", id: "asks", yes: 0.91, confidence: 0.91 },
    ]);
  });
});
