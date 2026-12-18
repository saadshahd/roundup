import { createSignal } from "solid-js";
import * as v from "valibot";
import type { ConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";
import { storageOpened, storageSchema, storedValue } from "../state/storage";

const schema = storageSchema("roundup:board-agents", v.record(v.string(), v.string()));

type Kept = v.InferOutput<typeof schema>;

const storage = storedValue("roundup:board-agents", schema);

const [written, setWritten] = createSignal<Kept | null>(() => {
  storageOpened();

  return null;
});

let pending = 0;

const all = (): Kept => {
  storageOpened();

  return written() ?? storage.read() ?? {};
};

export const boardAgentOf = (home: string): string | null => all()[home] ?? null;

export const keepBoardAgent = (home: string, agent: string): void => {
  const next = { ...all(), [home]: agent };

  setWritten(next);
  pending += 1;
  void storage.write(next).then((failure) => {
    pending -= 1;

    if (pending === 0 && failure === null) setWritten(null);
  });
};

export const boardAgentStarter =
  (
    connected: ConnectedProject,
    home: string,
    started: (id: string) => void,
    say: (text: string) => void,
  ) =>
  async (text: string): Promise<boolean> => {
    try {
      const node = await connected.app.rpc("agent.spawn", {
        cwd: connected.project.path,
        prompt: text,
        parent: home,
        name: copy.boardAgentName,
        appNamed: true,
      });

      keepBoardAgent(home, node.id);
      started(node.id);

      return true;
    } catch {
      say(copy.editFailed);

      return false;
    }
  };
