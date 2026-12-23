import { fake, makeModel } from "@saadshahd/really";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LIMIT_MS, type Frame } from "../src/frame.ts";
import { answerStop } from "../src/stop.ts";

const frame: Frame = {
  id: "d1",
  point: "stopJudge",
  state: JSON.stringify({ closing: "Keep the cache?" }),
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
      options: ["1. Keep the cache?"],
    },
  ],
};

afterEach(() => {
  vi.useRealTimers();
});

describe("ED13 an answer arrives inside the limit, or the Extension answers an error", () => {
  it("ed13_a_slow_model_answers_a_timeout_error_within_5_s", async () => {
    vi.useFakeTimers();
    let calls = 0;

    const never = makeModel("fake/never", () => {
      calls += 1;

      return new Promise(() => {});
    });

    const answered = answerStop(never, frame);
    const settled = expect(answered).rejects.toThrow("no answer in 5 seconds");
    await vi.advanceTimersByTimeAsync(LIMIT_MS);
    await settled;
    expect(LIMIT_MS).toBeLessThanOrEqual(5000);
    expect(calls).toBe(1);
  });

  it("ed13_a_model_error_answers_an_error", async () => {
    let calls = 0;

    const failing = makeModel("fake/down", async () => {
      calls += 1;
      throw new Error("provider down");
    });

    await expect(answerStop(failing, frame)).rejects.toThrow("provider down");
    const unanswered = fake("blank", () => ({}));
    await expect(answerStop(unanswered, frame)).rejects.toThrow();
    expect(calls).toBe(1);
  });
});
