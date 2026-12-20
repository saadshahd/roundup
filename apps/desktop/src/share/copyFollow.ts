import type { ShareCopy } from "@contracts/share/ShareCopy";
import type { ProjectCalls } from "../app/seam";
import { plainFailure } from "../app/refusalCopy";

const RETRY_MS = 2000;

export const followCopy = (
  app: Pick<ProjectCalls, "rpc">,
  link: string,
  on: { copy: (copied: ShareCopy) => void; cause: (cause: string) => void },
): (() => void) => {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;

  const read = async () => {
    try {
      const copied = await app.rpc("share.copy", { link });

      if (!stopped) on.copy(copied);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      if (stopped) return;

      on.cause(plainFailure(error));
      timer = setTimeout(() => void read(), RETRY_MS);
    }
  };

  void read();

  return () => { stopped = true; clearTimeout(timer); };
};
