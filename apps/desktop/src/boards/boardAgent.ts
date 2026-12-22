import * as v from "valibot";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ConnectedProject } from "../state/connectedProject";
import { isRunning } from "../state/rail";
import { copy } from "./copy";
import { keptValue, storageSchema } from "../state/storage";

const schema = storageSchema("roundup:board-agents", v.record(v.string(), v.string()));

type Kept = v.InferOutput<typeof schema>;

const kept = keptValue("roundup:board-agents", schema);

const all = (): Kept => kept.read() ?? {};

export const boardAgentOf = (home: string): string | null => all()[home] ?? null;

export const keepBoardAgent = (home: string, agent: string): void => kept.write({ ...all(), [home]: agent });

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
