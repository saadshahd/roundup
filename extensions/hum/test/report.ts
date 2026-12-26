import type { createRuns } from "../src/run.ts";

type Runs = Pick<ReturnType<typeof createRuns>, "reported">;

export const report = (runs: Runs, agent: string, event = "done") => runs.reported({ agent, event });
