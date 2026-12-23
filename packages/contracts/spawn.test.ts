import type { RpcMethods } from "./generated/methods";

const a36_spawn_pairs = [
  { cwd: "/project", prompt: null, parent: null },
  { cwd: "/project", prompt: null, parent: null, model: "model-id", effort: "effort-id" },
] satisfies RpcMethods["agent.spawn"]["params"][];

const u378_spawn_pairs = [
  { cwd: "/project", prompt: null, parent: null, model: null, effort: null },
  { cwd: "/project", prompt: null, parent: null, model: "model-id", effort: null },
] satisfies RpcMethods["agent.spawn"]["params"][];

void a36_spawn_pairs;

void u378_spawn_pairs;
