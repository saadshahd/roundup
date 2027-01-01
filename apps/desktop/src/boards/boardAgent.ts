import * as v from "valibot";
import { RpcError } from "../app/seam";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ConnectedProject } from "../state/connectedProject";
import { isRunning } from "../state/rail";
import { copy } from "./copy";
import { keptValue, storageSchema } from "../state/storage";

const INVALID_PARAMS = -32602;

const schema = storageSchema("roundup:board-agents", v.record(v.string(), v.string()));

type Kept = v.InferOutput<typeof schema>;

const kept = keptValue("roundup:board-agents", schema);

const all = (): Kept => kept.read() ?? {};

export const boardAgentOf = (home: string): string | null => all()[home] ?? null;

export const keepBoardAgent = (home: string, agent: string): void => kept.write({ ...all(), [home]: agent });

const refusedAsTooLong = (error: Error) => error instanceof RpcError && error.code === INVALID_PARAMS;

export const boardAgentStarter =
  (connected: ConnectedProject, home: string) =>
  async (prompt: string | null): Promise<RailNode> => {
    const node = await connected.app.rpc("agent.spawn", {
      cwd: connected.project.path,
      prompt,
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

  const prompted = async (node: RailNode, text: string) => {
    await connected.app.rpc("agent.prompt", { id: node.id, text });

    return node;
  };

  // A new Agent takes the text as its first prompt: nothing is typed into a Terminal still starting.
  const startWith = (text: string) =>
    start(text).catch(async (error: Error) => {
      if (!refusedAsTooLong(error)) throw error;

      return prompted(await start(null), text);
    });

  return async (text: string) => {
    try {
      const own = ownAgent();
      const node = own ? await prompted(own, text) : await startWith(text);

      return { id: node.id, name: node.name };
    } catch {
      return null;
    }
  };
};
