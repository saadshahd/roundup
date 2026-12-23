import { execFile } from "node:child_process";
import { z } from "zod";
import { type Agent, createBoard } from "./board.ts";
import type { Filter } from "./model.ts";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createJira } from "./rest.ts";

type Kept = Readonly<Record<string, string>> | Filter | null;

type Dollar = {
	readonly settings: { get(): Promise<Settings>; secret(of: { name: "apiToken" }): Promise<string | null> };
	readonly store: { get(p: { key: string }): Promise<Kept>; set(p: { key: string; value: Kept }): Promise<object> };
	readonly rail: { tree(): Promise<readonly { id: string; kind: string; name: string; branch?: string | null; status?: { kind: string } | null }[]> };
	readonly agents: { spawn(p: { cwd: string; prompt: string; name: string; worktree: { branch: string }; visibility: "shown" }): Promise<{ id: string }> };
	readonly messages: { send(p: { to: string; kind: "note"; body: string }): Promise<object> };
	readonly daemon: { ping(): Promise<{ project: string }> };
};

type Settings = { readonly site: string; readonly email: string; readonly projectKey: string };

type Hello = { readonly granted: readonly string[] };

type Click = { readonly action: string; readonly args: { readonly key?: string; readonly card?: string; readonly column?: string; readonly keys?: readonly string[]; readonly status?: string; readonly agent?: string; readonly filter?: Filter }; readonly inputs?: unknown };

type On = {
	show(panel: Panel): Promise<void>;
	(event: "action", spec: { name: string; label: string; args?: readonly { key: string; type: "boolean"; required: boolean }[] }, hook: (dollar: Dollar, request: { args: { readonly selected: boolean } }) => Promise<void>): object;
	(event: "click", hook: (dollar: Dollar, frame: Click) => Promise<void>): object;
};

const Links = z.record(z.string(), z.string());

const Inputs = z.record(z.string(), z.string()).catch({});

const Chosen = z.enum(["mine", "all"]);

export function register(on: On, _hello: Hello | null, $: Dollar): void {
	const board = createBoard({
		jira: createJira(async () => ({ ...(await $.settings.get()), apiToken: (await $.settings.secret({ name: "apiToken" })) ?? "" }), fetch),
		show: (panel) => on.show(panel),
		agents: async (): Promise<readonly Agent[]> => (await $.rail.tree()).filter((node) => node.kind === "agent").map((node) => ({ id: node.id, name: node.name, state: node.status?.kind ?? "", branch: node.branch ?? "" })),
		filter: async () => Chosen.nullable().catch(null).parse(await $.store.get({ key: "filter" })),
		setFilter: async (filter) => void (await $.store.set({ key: "filter", value: filter })),
		links: async () => Links.catch({}).parse(await $.store.get({ key: "links" })),
		setLinks: async (links) => void (await $.store.set({ key: "links", value: links })),
		spawn: async ({ name, branch, prompt }) => $.agents.spawn({ cwd: (await $.daemon.ping()).project, prompt, name, worktree: { branch }, visibility: "shown" }),
		send: async (agent, body) => void (await $.messages.send({ to: agent, kind: "note", body })),
		open: async (url) => void execFile(process.platform === "darwin" ? "open" : "xdg-open", [url], () => undefined),
	});

	on("action", { name: "jira.selected", label: "Tell Jira whether its Mode is selected", args: [{ key: "selected", type: "boolean", required: true }] }, async (_dollar, { args }) => {
		await board.select(args.selected);
	});

	on("click", async (_dollar, frame) => {
		if (frame.action === "jira.filter" && frame.args.filter !== undefined) await board.filter(frame.args.filter);
		else if (frame.action === "jira.tick" && frame.args.key !== undefined) await board.tick(frame.args.key);
		else if (frame.action === "jira.move" && frame.args.key !== undefined && frame.args.status !== undefined) await board.move(frame.args.key, frame.args.status);
		else if (frame.action === "jira.drop" && frame.args.card !== undefined && frame.args.column !== undefined) await board.drop(frame.args.card, frame.args.column);
		else if (frame.action === "jira.add" && frame.args.keys !== undefined) await board.add(frame.args.keys);
		else if (frame.action === "jira.start" && frame.args.key !== undefined) await board.start(frame.args.key, Inputs.parse(frame.inputs));
		else if (frame.action === "jira.send" && frame.args.key !== undefined && frame.args.agent !== undefined) await board.send(frame.args.key, frame.args.agent, Inputs.parse(frame.inputs));
		else if (frame.action === "jira.open" && frame.args.key !== undefined) await board.open(frame.args.key);
	});
}
