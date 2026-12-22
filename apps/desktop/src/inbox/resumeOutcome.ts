import { failureOf } from "../app/failureOf";
import { isNotFound } from "../rail/railCommands";
import type { useConnectedProject } from "../state/connectedProject";

type App = ReturnType<typeof useConnectedProject>["app"];

export const resumeOutcome = async (app: App, id: string): Promise<{ message: string | null; gone: boolean }> => {
  let gone = false;

  const message = await failureOf(async () => {
    try {
      await app.rpc("agent.resume", { id });
    } catch (thrown) {
      if (!(thrown instanceof Error) || !isNotFound(thrown)) throw thrown;

      gone = true;
    }
  });

  return { message, gone };
};
