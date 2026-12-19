import { appendFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import { makeModel, type Model } from "@saadshahd/really";

export interface Call {
  readonly point: string;
  readonly input?: string;
}

export const CALLS = "calls.jsonl";

export const noted = (model: Model, dir: string, call: Call): Model =>
  makeModel(model.id, async (decision, input) => {
    const answer = await model(decision, input);

    try {
      mkdirSync(dir, { recursive: true });
      appendFileSync(
        join(dir, CALLS),
        `${JSON.stringify({
          at: new Date().toISOString(),
          ...call,
          decision: decision.name,
          model: answer.model,
          latencyMs: answer.latencyMs,
          costUsd: answer.costUsd,
        })}\n`,
      );
    } catch {}

    return answer;
  });
