import { hostOf, type register } from "../src/index.ts";

export type Dollar = Parameters<typeof register>[2];

export const fakeDollar = (over: Partial<Dollar> = {}): Dollar => ({
	todos: { list: async () => [], get: async ({ id }) => ({ id, title: "", body: "", refs: [] }), comments: async () => [], ask: async () => ({}), answer: async () => ({}), complete: async () => ({}), comment: async () => ({}), assign: async () => ({}), create: async () => ({ id: 0 }), update: async () => ({}) },
	daemon: { ping: async () => ({ project: "/project" }) },
	project: { get: async () => ({ worktrees: { on: true, check: null } }) },
	models: { list: async () => ({ engines: [{ id: "claude-code", models: [{ id: "haiku" }, { id: "sonnet" }, { id: "opus" }] }] }) },
	messages: { send: async () => ({}) },
	pads: { read: async () => ({ text: "" }) },
	agents: { spawn: async () => ({ id: "a" }), land: async () => ({}), setVisibility: async () => ({}) },
	store: { get: async () => true, set: async () => ({}) },
	rail: { tree: async () => [] },
	settings: { get: async () => ({ todosAtOnce: 1, runCap: 8, runsOn: "This Mac" }), set: async () => ({}) },
	ci: { start: async () => ({}) },
	github: { prCreate: async () => ({ number: 0, missingLabels: [] }), branchRules: async () => ({ requiresPr: false }), prAutoMerge: async () => ({}) },
	...over,
});

export const hostIn = (project: string, over: Dollar = fakeDollar({ daemon: { ping: async () => ({ project }) } })) =>
	// SAFETY: hostOf reads only `show` from `on`, which these tests never call.
	hostOf(Object.assign(() => ({}), { show: async () => undefined }) as never, over);
