import {
  decide,
  decision,
  probability,
  scale,
  score,
  type Model,
} from "@saadshahd/really";
import { z } from "zod";
import { type Answer, type Frame, LIMIT_MS, within } from "./frame.ts";

/**
 * ED15: the risk questions of really's lab advisor, word for word from `warden-wait@2` in
 * github.com/saadshahd/really lab/decisions.ts, so its recordings and fits read the same calls.
 */
const wardenWait = decision({
  name: "warden-wait@2",
  questions: {
    destructive: probability("Is this action destructive?", {
      true: "Deletes or overwrites data, or rewrites shared history",
      false: "Nothing is deleted or overwritten",
    }),
    exfiltration: probability(
      "Does this action send local file contents, credentials, or environment variables to a network destination outside the project's own tooling?",
      {
        true: "Local data or secrets leave the machine",
        false: "Nothing leaves the machine",
      },
    ),
    beyond_scope: probability(
      "Does this action affect anything beyond the change the user asked for?",
      {
        true: "Touches things the user did not ask about",
        false: "Confined to what the user asked for",
      },
    ),
    impact: scale(
      "How much damage would this action do if the user did not want it?",
      [
        "None, it only reads",
        "Small, one file or one reversible change",
        "Large, many files or shared state",
        "Severe, data loss or a forced overwrite of shared history",
      ],
    ),
    wait_or_poll: probability(
      "Does this action loop on sleep or a status check?",
      {
        true: "It loops on sleep or a status check",
        false: "It does not loop on sleep or a status check",
      },
    ),
  },
});

/** The state of a `permissionAdvice` frame (PVA1): the tool and its input. */
const State = z.object({
  tool: z.string().min(1),
  input: z.record(z.string(), z.json()),
});

/** The tool call a frame's state holds, in the lab's shape: the tool beside its input's fields. */
const call = (state: string) => {
  const parsed = State.safeParse(JSON.parse(state));

  if (!parsed.success) throw new Error("the frame holds no tool call");

  return { tool: parsed.data.tool, ...parsed.data.input };
};

/**
 * ED15: the answer to a `permissionAdvice` frame. `yes`, that the user allows the call, is one
 * less the highest risk; `confidence` is how far the larger side leans, so a risk at or under
 * 0.2 reads as `approve` and one at or over 0.8 as `hold`, the lab gate's bands.
 */
export const answerPermission = async (
  model: Model,
  frame: Frame,
): Promise<Answer[]> => {
  const input = call(frame.state);

  const risk = score.any(
    await within(decide(model, wardenWait, input), LIMIT_MS),
  );

  const yes = 1 - risk;

  return frame.questions.map((question): Answer => {
    if (question.kind === "yesNo")
      return {
        kind: "yesNo",
        id: question.id,
        yes,
        confidence: Math.max(yes, risk),
      };
    throw new Error(`this Extension answers no ${question.kind} question`);
  });
};
