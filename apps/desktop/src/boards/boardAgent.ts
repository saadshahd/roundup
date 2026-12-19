import { createSignal } from "solid-js";
import * as v from "valibot";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ConnectedProject } from "../state/connectedProject";
import { isRunning } from "../state/rail";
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
  (connected: ConnectedProject, home: string) =>
  async (): Promise<RailNode> => {
    const node = await connected.app.rpc("agent.spawn", {
      cwd: connected.project.path,
      prompt: null,
      parent: home,
      name: copy.boardAgentName,
      appNamed: true,
    });

    keepBoardAgent(home, node.id);

    return node;
  };

export const boardAgentDeliverer = (connected: ConnectedProject, home: string) => {
  const start = boardAgentStarter(connected, home);

  const ownAgent = () => {
    const id = boardAgentOf(home);
    const node = connected.rail.nodes.find(candidate => candidate.id === id);

    return node && isRunning(node, connected.rail.exitOf(node)) ? node : null;
  };

  return async (text: string) => {
    try {
      const node = ownAgent() ?? (await start());

      await connected.app.rpc("agent.prompt", { id: node.id, text });

      return { id: node.id, name: node.name };
    } catch {
      return null;
    }
  };
};
