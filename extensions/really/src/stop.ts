import { decision, gate, probability, type Model } from "@saadshahd/really";

/** ED11: roundup's stop question, word for word from crates/agents/src/stop_judge.rs. */
const stopAsks = decision({
  name: "stop-asks@1",
  questions: {
    asks: probability("Does the last message ask the user something?", {
      true: "It asks the user something, offers choices or waits on the user",
      false: "It reports a result or says it is done",
    }),
  },
});

const bands = { asks: 0.8, unsure: 0.2, reports: 0 } as const;

/** ED13: well inside the Daemon's 20 s bound (A7180b). */
export const LIMIT_MS = 5000;

export type Question =
  | { readonly kind: "yesNo"; readonly id: string; readonly ask: string }
  | {
      readonly kind: "choice";
      readonly id: string;
      readonly ask: string;
      readonly options: readonly string[];
    }
  | { readonly kind: "score"; readonly id: string; readonly ask: string };

export interface Frame {
  readonly id: string;
  readonly point: string;
  readonly state: string;
  readonly questions: readonly Question[];
}

export type Answer =
  | {
      readonly kind: "yesNo";
      readonly id: string;
      readonly yes: number;
      readonly confidence: number;
    }
  | {
      readonly kind: "choice";
      readonly id: string;
      readonly probabilities: Record<string, number>;
      readonly confidence: number;
    };

const numbered = /^\d+\. /;

/** The question sentences a frame's choice offers, without their numbers. */
const sentences = (frame: Frame): string[] =>
  frame.questions.flatMap((question) =>
    question.kind === "choice"
      ? question.options.map((option) => option.replace(numbered, ""))
      : [],
  );

const within = <T>(work: Promise<T>, ms: number): Promise<T> =>
  new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error(`no answer in ${ms / 1000} seconds`)),
      ms,
    );

    work.finally(() => clearTimeout(timer)).then(resolve, reject);
  });

const even = (options: readonly string[]): Record<string, number> =>
  Object.fromEntries(options.map((option) => [option, 1 / options.length]));

/**
 * ED11: the answers to a `stopJudge` frame, from one gated decision on the frame's question
 * sentences only. The yes/no answer's `confidence` is the probability that the message asks;
 * the choice answer spreads evenly with confidence 0, so the Daemon labels its first sentence.
 */
export const answerStop = async (
  model: Model,
  frame: Frame,
): Promise<Answer[]> => {
  if (frame.point !== "stopJudge")
    throw new Error(`this Extension answers stopJudge, not ${frame.point}`);
  const asked = sentences(frame);

  if (asked.length === 0)
    throw new Error("the frame holds no question sentence");

  const gated = await within(
    gate(model, { text: asked.join("\n") }, stopAsks, bands),
    LIMIT_MS,
  );

  const p = gated.why.score;

  if (gated.outcome === "unsure")
    throw new Error(`confidence ${p} is between 0.2 and 0.8`);

  return frame.questions.map((question): Answer => {
    if (question.kind === "yesNo")
      return { kind: "yesNo", id: question.id, yes: p, confidence: p };

    if (question.kind === "choice")
      return {
        kind: "choice",
        id: question.id,
        probabilities: even(question.options),
        confidence: 0,
      };
    throw new Error(`this Extension answers no ${question.kind} question`);
  });
};
